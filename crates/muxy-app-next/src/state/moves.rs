use muxy_app_core::{
    AppState, PaneDrop, PaneId, ProjectId, SessionMove, TabId, TabPlace, WindowBounds,
};
use muxy_client::ClientError;
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{Feature, SessionId};

use super::{Effect, Effects, Epoch, Reply, S, Then};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Moving {
    Tab(TabId),
    Pane(PaneId),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Destination {
    Window(Option<WindowBounds>),
    Place(TabPlace, Option<TabId>),
    Split(PaneDrop),
}

impl Moving {
    pub(crate) fn to(self, place: TabPlace) -> super::tabs::TabCmd {
        super::tabs::TabCmd::Drop(self, Destination::Place(place, None))
    }

    pub(super) fn apply(self, target: Destination, out: &mut Effects) {
        out.push(Effect::edit(move |s| {
            let moves = match target {
                Destination::Window(bounds) => {
                    match self {
                        Self::Pane(id) => s.move_pane_to_window(id, bounds)?,
                        Self::Tab(id) => s.move_tab_to_window(id, bounds)?,
                    };
                    Vec::new()
                }
                Destination::Place(place, group) => {
                    let (tab, moves) = match self {
                        Self::Pane(id) => s.move_pane_to_new_tab(id, place)?,
                        Self::Tab(id) => (id, s.move_tab_to(id, place)?),
                    };
                    if let Some(group) = group.filter(|g| *g != tab)
                        && let Some(p) = s.project(place.project)
                        && !p.group_tabs(tab).contains(&group)
                    {
                        s.move_tab_to_group(tab, group, place.before)?;
                    }
                    moves
                }
                Destination::Split(drop) => {
                    let Self::Pane(id) = self else {
                        return Ok(Then::SaveOnly);
                    };
                    s.move_pane_to(id, drop)?
                }
            };
            Ok(Then::Moved(
                moves,
                match self {
                    Self::Pane(p) => Some(p),
                    Self::Tab(t) => s
                        .tab_windows()
                        .find(|(_, tab, _)| tab.id == t)
                        .and_then(|(_, _, w)| w.active_pane()),
                },
            ))
        }));
    }
}

impl S {
    pub(crate) fn return_tab(&self, win: super::Win) -> Option<super::tabs::TabCmd> {
        let super::Win::Tab(id) = self.surface(win) else {
            return None;
        };
        let (p, t, _) = self.state.tab_window(id)?;
        Some(Moving::Tab(t.id).to(TabPlace::end(p.id)))
    }

    pub(super) fn prepare_moves(
        &self,
        next: &mut AppState,
        moves: &mut Vec<SessionMove>,
    ) -> Result<(), String> {
        if self.pending.keys().any(|&p| {
            self.state.pane_project(p).map(|p| p.id) != next.pane_project(p).map(|p| p.id)
        }) {
            return Err(
                tr!("Wait for the terminal to start before moving it to another project.")
                    .into_owned(),
            );
        }
        let mut seen = std::collections::HashSet::new();
        moves.retain(|m| seen.insert((m.server, m.session)));
        for m in moves.iter() {
            let Some(server) = self.servers.get(&m.server).filter(|s| s.ready()) else {
                return Err(tr!(
                    "Connect to the server before moving its terminals to another project."
                )
                .into_owned());
            };
            if !server.features.contains(&Feature::SESSION_MOVE) {
                return Err(tr!(
                    "This server can’t move terminals between projects. Update it, then try again."
                )
                .into_owned());
            }
            if self
                .state
                .pending_session_move(m.server, m.session)
                .is_some()
                || server.moving.contains_key(&m.session)
            {
                return Err(
                    tr!("Wait for this terminal’s last move to finish, then try again.")
                        .into_owned(),
                );
            }
            if next
                .session_panes(m.server, m.session)
                .any(|p| next.pane_project(p).is_none_or(|p| p.id != m.project))
            {
                return Err(
                    tr!("Another pane shows this terminal too. Move both together.").into_owned(),
                );
            }
        }
        next.record_session_moves(moves);
        Ok(())
    }

    pub(super) fn send_move(&mut self, m: SessionMove, origin: ProjectId, out: &mut Effects) {
        if let Some(server) = self.servers.get_mut(&m.server) {
            server.moving.insert(m.session, (origin, false));
            out.push(
                server
                    .epoch(m.server)
                    .send(Work::MoveSession(m.session, m.project)),
            );
        }
    }

    pub(super) fn moved(
        &mut self,
        epoch: Epoch,
        session: SessionId,
        result: Reply<()>,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        let Some(pending) = self.state.pending_session_move(id, session) else {
            return;
        };
        let Some(server) = self.server(epoch) else {
            return;
        };
        if let Err(error) = &result
            && !matches!(
                error,
                ClientError::Server(_) | ClientError::Invalid(_) | ClientError::UnexpectedReply(_)
            )
        {
            if server.ready()
                && let Some((_, retry)) = server.moving.get_mut(&session)
                && !std::mem::replace(retry, true)
            {
                out.push(epoch.send(Work::MoveSession(session, pending.project)));
            } else {
                self.server_problem(id, tr!("Could not confirm the terminal’s move to its new project; it is sent again on reconnect: %@", error.to_string()).into_owned(), out);
            }
            return;
        }
        let origin = server.moving.remove(&session);
        if let Err(error) = result {
            Self::undo_move(epoch, session, origin, out);
            self.server_problem(
                id,
                tr!(
                    "Could not move the terminal to its new project: %@",
                    error.to_string()
                )
                .into_owned(),
                out,
            );
        } else {
            self.state.settle_session_move(id, session);
            out.push(Effect::save());
        }
    }

    pub(super) fn undo_move(
        epoch: Epoch,
        session: SessionId,
        origin: Option<(ProjectId, bool)>,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        super::transact(out, Then::Changed, move |s| {
            s.settle_session_move(id, session);
            if let Some((origin, _)) = origin {
                for pane in s.session_panes(id, session).collect::<Vec<_>>() {
                    s.move_pane_to_new_tab(pane, TabPlace::end(origin))?;
                }
            }
            Ok(())
        });
    }
}
