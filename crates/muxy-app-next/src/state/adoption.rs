use std::collections::BTreeSet;

use muxy_app_core::{AppError, AppState, PaneId, ProjectId, ProjectStatus, ServerId};
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ClientKind, ProjectSessions, SessionId, SessionStatus};

use super::messages::{Opening, SessionCmd};
use super::{Effect, Effects, Epoch, Quitting, Reply, S, Then};

impl S {
    pub(super) fn sync_references(&mut self, out: &mut Effects) {
        for (&id, server) in &mut self.servers {
            let references = self.state.session_references(id);
            if id.is_local() {
                let shown: BTreeSet<_> = references.iter().copied().collect();
                if let Some(previous) = &server.shown
                    && self
                        .state
                        .dismiss_sessions(id, previous.difference(&shown).copied())
                {
                    out.push(Effect::save());
                }
                server.shown = Some(shown);
            }
            server
                .progress
                .retain(|session, _| references.contains(session));
            if !server.ready() {
                continue;
            }
            let epoch = server.epoch(id);
            if server.references.as_ref() != Some(&references) {
                out.push(epoch.send(Work::References(references.clone())));
                server.references = Some(references);
            }
            if !id.is_local() && !server.catalog.identified {
                continue;
            }
            let wanted = self.state.session_names(id);
            let given = self.state.given_session_names(id);
            server
                .names_asked
                .retain(|session, _| wanted.contains_key(session) || given.contains_key(session));
            let names = wanted
                .keys()
                .chain(given.keys().filter(|s| !wanted.contains_key(s)));
            for &session in names {
                let name = wanted.get(&session).cloned();
                if server.names_asked.get(&session) != Some(&name) {
                    let replacing = given.get(&session).filter(|_| name.is_none()).cloned();
                    server.names_asked.insert(session, name.clone());
                    out.push(epoch.send(Work::SessionName {
                        session,
                        name,
                        replacing,
                    }));
                }
            }
        }
    }

    pub(super) fn session_command(&mut self, win: super::Win, cmd: SessionCmd, out: &mut Effects) {
        match cmd {
            SessionCmd::Attach(pane, size) => out.extend(self.request_attach(pane, size)),
            SessionCmd::Viewport(pane, frame, dark) => {
                if self.system_dark.replace(dark) != Some(dark) {
                    self.send_colors(dark, out);
                }
                self.viewport(pane, frame, out);
            }
            SessionCmd::Mouse(id, kind, point, mods) => self.mouse(id, kind, point, mods, out),
            SessionCmd::SelectOutput(pane, row) => {
                self.jump(pane, super::scroll::Prompt::Output(row), out);
            }
            SessionCmd::Reclaim(pane) => self.reclaim_size(pane, out),
            SessionCmd::Bytes(pane, bytes) => {
                self.typing(pane, out);
                self.blink = None;
                self.reclaim_size(pane, out);
                self.write(pane, |c, _| Some(Work::Input(c, bytes)), out);
            }
            SessionCmd::Input(pane, input) => {
                if !matches!(&input, muxy_protocol::TerminalInput::Key(k) if k.action == muxy_protocol::KeyAction::Release)
                {
                    self.typing(pane, out);
                }
                self.blink = None;
                self.reclaim_size(pane, out);
                self.write(
                    pane,
                    |c, server| match input {
                        muxy_protocol::TerminalInput::ClearScreen if !server => {
                            Some(Work::ClearScreen(c))
                        }
                        _ => server.then_some(Work::TerminalInput(c, input)),
                    },
                    out,
                );
            }
            SessionCmd::Close(pane) => {
                if let Some(tab) = self.state.pane_tab(pane) {
                    self.begin_close(win, vec![tab], Some(pane), None, out);
                }
            }
            SessionCmd::Detach(pane) => self.terminal_close(win, pane, None, out),
            SessionCmd::Restart(pane, proxy) => {
                self.terminal_close(win, pane, Some(proxy), out);
            }
            SessionCmd::EndAll => self.quit(true, out),
            SessionCmd::Quit => self.quit(false, out),
            SessionCmd::Refresh(project) => {
                self.existing_sessions.entry(project).or_default().revision = None;
                self.request_sessions(project, out);
            }
            SessionCmd::Open(project, session, opening) => {
                self.open_session(project, session, opening, out);
            }
        }
    }

    fn open_session(
        &mut self,
        project: ProjectId,
        session: SessionId,
        opening: Opening,
        out: &mut Effects,
    ) {
        let Some(id) = self.state.project_server(project) else {
            return;
        };
        let Some(list) = self.existing_sessions.get(&project) else {
            return;
        };
        let Some(listed) = list.entries.iter().find(|e| e.info.id == session) else {
            return;
        };
        if listed.attached || self.state.session_panes(id, session).next().is_some() {
            return;
        }
        if listed.info.project != project {
            self.fail(tr!("Session belongs to a different project"), out);
        } else if matches!(listed.status, SessionStatus::Live | SessionStatus::Starting) {
            super::transact(out, Then::Changed, move |state| {
                open_tab(state, project, session, opening).map(drop)
            });
        }
    }

    fn request_sessions(&mut self, project: ProjectId, out: &mut Effects) {
        let Some(id) = self.state.project_server(project) else {
            return;
        };
        let Some(server) = self.servers.get(&id).filter(|s| s.ready()) else {
            return;
        };
        let listing = self.existing_sessions.entry(project).or_default();
        let revision = server.sessions_revision;
        if listing.pending || listing.revision.is_some_and(|r| r >= revision) {
            return;
        }
        listing.pending = true;
        listing.error = None;
        out.push(server.epoch(id).send(Work::ProjectSessions { project }));
    }

    pub(super) fn session_page(
        &mut self,
        epoch: Epoch,
        project: ProjectId,
        result: Reply<ProjectSessions>,
        out: &mut Effects,
    ) {
        if self.state.project_server(project) != Some(epoch.server) {
            return;
        }
        let Some(listing) = self.existing_sessions.get_mut(&project) else {
            return;
        };
        listing.pending = false;
        match result {
            Ok(page) => {
                listing.revision = Some(page.revision);
                listing.error = None;
                listing.entries = page.sessions;
            }
            Err(error) => {
                listing.revision = Some(self.servers[&epoch.server].sessions_revision);
                listing.entries.clear();
                listing.error = Some(error.to_string());
            }
        }
        self.request_sessions(project, out);
        self.refresh_sessions(out);
    }

    pub(super) fn refresh_sessions(&mut self, out: &mut Effects) {
        let open = self
            .windows
            .values()
            .filter_map(|ui| ui.palette.sessions())
            .collect::<Vec<_>>();
        for project in self.state.current_project_id().into_iter().chain(open) {
            self.request_sessions(project, out);
        }
        let id = ServerId::local();
        let server = &self.servers[&id];
        if self.quitting != Quitting::Idle
            || !server.ready()
            || server.catalog.restore.is_some()
            || server.catalog.pending
        {
            return;
        }
        let projects: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|p| p.server_id == id && p.status() == ProjectStatus::Available)
            .map(|p| p.id)
            .collect();
        let mut excluded = self.state.dismissed_sessions(id);
        excluded.extend(self.state.session_references(id));
        let mut adopt = Vec::new();
        for project in projects {
            self.request_sessions(project, out);
            let Some(listing) = self.existing_sessions.get(&project).filter(|l| !l.pending) else {
                continue;
            };
            for entry in &listing.entries {
                if entry.owner.is_some_and(|o| o.kind != ClientKind::Cli)
                    && !entry.attached
                    && entry.info.project == project
                    && matches!(entry.status, SessionStatus::Live | SessionStatus::Starting)
                    && excluded.insert(entry.info.id)
                {
                    adopt.push((project, entry.info.id));
                }
            }
        }
        if !adopt.is_empty() {
            super::transact(out, Then::Changed, move |state| {
                for (project, session) in adopt {
                    open_tab(state, project, session, Opening::Background)?;
                }
                Ok(())
            });
        }
    }
}

pub(super) fn open_tab(
    state: &mut AppState,
    project: ProjectId,
    session: SessionId,
    opening: Opening,
) -> Result<PaneId, AppError> {
    let pane = match opening {
        Opening::Background => state.open_background_terminal_tab(project)?,
        Opening::Selected => {
            state.open_terminal_tab(project)?;
            state.reveal_current_project();
            super::tabs::new_pane(state)?
        }
    };
    state.set_pane_session(pane, Some(session))?;
    Ok(pane)
}
