use std::path::PathBuf;

use muxy_app_core::session_link::SessionLink;
use muxy_app_core::{AppState, PaneId, ProjectId, ServerId};
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{SessionId, SessionInfo};

use super::messages::{Opening, ProjectCmd};
use super::{Effect, Effects, Epoch, Quitting, Reply, S, Then, Win, adoption, transact};

pub(super) enum Link {
    Waiting(SessionLink),
    Locating(Epoch, SessionLink),
}

impl S {
    pub(super) fn opened(
        &mut self,
        link: Option<SessionLink>,
        folders: Vec<PathBuf>,
        out: &mut Effects,
    ) {
        if self.quitting != Quitting::Idle {
            return;
        }
        out.push(Effect::Raise);
        if let Some(link) = link {
            self.link = Some(Link::Waiting(link));
            self.resume_link(out);
        }
        if !folders.is_empty() {
            self.project_command(Win::Main, ProjectCmd::OpenFolders(folders), out);
        }
    }

    fn link_server(&self, link: SessionLink) -> Option<ServerId> {
        let Some(identity) = link.server else {
            return Some(ServerId::local());
        };
        self.servers
            .keys()
            .copied()
            .find(|&id| self.state.server_identity(id) == Some(identity))
    }

    pub(super) fn resume_link(&mut self, out: &mut Effects) {
        let Some(Link::Waiting(link)) = self.link else {
            return;
        };
        let Some(id) = self.link_server(link) else {
            if self.servers[&ServerId::local()].catalog.identified {
                self.link = None;
                self.fail(
                    tr!("This link is for a server Muxy isn't connected to."),
                    out,
                );
            }
            return;
        };
        let server = &self.servers[&id];
        if !server.ready() || !server.catalog.identified || server.catalog.restore.is_some() {
            self.connect(id, Work::Connect, out);
            return;
        }
        let epoch = server.epoch(id);
        self.link = None;
        if !self.reveal_session(id, link.session, out) {
            self.link = Some(Link::Locating(epoch, link));
            out.push(epoch.send(Work::LocateSession(link.session)));
        }
    }

    pub(super) fn forget_link(&mut self, id: ServerId) {
        if match self.link {
            Some(Link::Waiting(link)) => !id.is_local() && self.link_server(link) == Some(id),
            Some(Link::Locating(owner, _)) => owner.server == id,
            None => false,
        } {
            self.link = None;
        }
    }

    pub(super) fn located(
        &mut self,
        epoch: Epoch,
        session: SessionId,
        result: Reply<Option<SessionInfo>>,
        out: &mut Effects,
    ) {
        let Some(Link::Locating(owner, link)) = self.link else {
            return;
        };
        if owner != epoch || link.session != session {
            return;
        }
        self.link = None;
        let project = match result {
            Ok(Some(info)) if info.id == session => info.project,
            Ok(_) => return self.fail(tr!("Terminal %lld isn't running.", session.get()), out),
            Err(error) => {
                return self.fail(
                    tr!("Could not open the terminal: %@", error.to_string()),
                    out,
                );
            }
        };
        if self.reveal_session(epoch.server, session, out) {
            return;
        }
        if self.state.project_server(project) != Some(epoch.server) {
            return self.fail(
                tr!("The terminal's project isn't in Muxy yet. Try again in a moment."),
                out,
            );
        }
        transact(out, Then::Changed, move |state| {
            if let Some(edge) = link.split
                && let Some(source) = split_source(state, project)
            {
                let pane = state.split_pane(source, edge)?;
                state.reveal_current_project();
                return state.set_pane_session(pane, Some(session));
            }
            adoption::open_tab(state, project, session, Opening::Selected).map(drop)
        });
        out.push(Effect::Raise);
    }

    pub(super) fn reveal_session(
        &mut self,
        id: ServerId,
        session: SessionId,
        out: &mut Effects,
    ) -> bool {
        let Some(pane) = self.state.session_panes(id, session).next() else {
            return false;
        };
        if self.state.pane_tab(pane).is_some() {
            out.push(Effect::Raise);
            transact(out, Then::Enter(pane), move |state| {
                super::floating::reveal(state, pane)
            });
        } else if self.quick_action("show", None, out).is_err() {
            return false;
        }
        true
    }
}

fn split_source(state: &mut AppState, project: ProjectId) -> Option<PaneId> {
    let tab = *state.window().selected_tab.get(&project)?;
    state.select_tab(project, tab).ok()?;
    let pane = state.window().active_pane?;
    (state.pane_tab(pane) == Some(tab)).then_some(pane)
}
