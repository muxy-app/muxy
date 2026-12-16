use std::collections::BTreeSet;

use muxy_app_core::{AppError, AppState, ProjectId, ProjectStatus, ServerId};
use muxy_client::ClientError;
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ClientKind, ProjectSessions, SessionId, SessionStatus};

use super::messages::{Opening, SessionCmd};
use super::{Effect, Epoch, Quitting, S, Then};

impl S {
    pub(super) fn sync_references(&mut self, effects: &mut Vec<Effect>) {
        for (&id, server) in &mut self.servers {
            let references = self.state.session_references(id);
            if id.is_local() {
                let shown: BTreeSet<_> = references.iter().copied().collect();
                if let Some(previous) = &server.shown
                    && self
                        .state
                        .dismiss_sessions(id, previous.difference(&shown).copied())
                {
                    effects.push(Effect::Save(Box::new(self.state.clone()), Then::SaveOnly));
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
                effects.push(epoch.send(Work::References(references.clone())));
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
                    effects.push(epoch.send(Work::SessionName {
                        session,
                        name,
                        replacing,
                    }));
                }
            }
        }
    }

    pub(super) fn session_command(
        &mut self,
        win: super::Win,
        cmd: SessionCmd,
        effects: &mut Vec<Effect>,
    ) {
        match cmd {
            SessionCmd::Attach(pane, size) => self.request_attach(pane, size, effects),
            SessionCmd::Viewport(pane, size) => self.viewport(pane, size, effects),
            SessionCmd::Bytes(pane, bytes) => {
                self.write(pane, |c, _| Some(Work::Input(c, bytes)), effects);
            }
            SessionCmd::Input(pane, input) => self.write(
                pane,
                |c, server| server.then_some(Work::TerminalInput(c, input)),
                effects,
            ),
            SessionCmd::Close(pane) => {
                if let Some(tab) = self.state.pane_tab(pane) {
                    self.begin_close(win, vec![tab], Some(pane), None, effects);
                }
            }
            SessionCmd::Detach(pane) => self.terminal_close(win, pane, None, effects),
            SessionCmd::Restart(pane, proxy) => {
                self.terminal_close(win, pane, Some(proxy), effects);
            }
            SessionCmd::EndAll => {
                let id = ServerId::local();
                if self.quitting == Quitting::Idle && self.servers[&id].ready() {
                    let mut sessions = self.state.session_references(id);
                    sessions.extend(self.state.pending_discards(id));
                    self.quitting = Quitting::EndAll;
                    effects.push(self.servers[&id].epoch(id).send(Work::EndAll(sessions)));
                }
            }
            SessionCmd::Refresh(project) => {
                self.existing_sessions.entry(project).or_default().revision = None;
                self.request_sessions(project, effects);
            }
            SessionCmd::Open(project, session, opening) => {
                self.open_session(project, session, opening, effects);
            }
        }
    }

    fn open_session(
        &mut self,
        project: ProjectId,
        session: SessionId,
        opening: Opening,
        effects: &mut Vec<Effect>,
    ) {
        let Some(id) = self.state.project_server(project) else {
            return;
        };
        let Some(listed) = self
            .existing_sessions
            .get(&project)
            .and_then(|l| l.entries.iter().find(|e| e.info.id == session))
        else {
            return;
        };
        if listed.attached || self.state.session_references(id).contains(&session) {
            return;
        }
        if listed.info.project != project {
            self.fail(
                tr!("Session belongs to a different project").into_owned(),
                effects,
            );
        } else if matches!(listed.status, SessionStatus::Live | SessionStatus::Starting) {
            self.transact(
                Then::Changed,
                |state| open_tab(state, project, session, opening),
                effects,
            );
        }
    }

    fn request_sessions(&mut self, project: ProjectId, effects: &mut Vec<Effect>) {
        let Some(id) = self.state.project_server(project) else {
            return;
        };
        let Some(server) = self.servers.get(&id).filter(|s| s.ready()) else {
            return;
        };
        let listing = self.existing_sessions.entry(project).or_default();
        if listing.pending
            || listing
                .revision
                .is_some_and(|r| r >= server.sessions_revision)
        {
            return;
        }
        listing.pending = true;
        listing.error = None;
        effects.push(server.epoch(id).send(Work::ProjectSessions { project }));
    }

    pub(super) fn session_page(
        &mut self,
        epoch: Epoch,
        project: ProjectId,
        result: Result<ProjectSessions, ClientError>,
        effects: &mut Vec<Effect>,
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
        self.request_sessions(project, effects);
        self.refresh_sessions(effects);
    }

    pub(super) fn refresh_sessions(&mut self, effects: &mut Vec<Effect>) {
        if let Some(project) = self.state.current_project_id() {
            self.request_sessions(project, effects);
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
            self.request_sessions(project, effects);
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
            self.transact(
                Then::Changed,
                |state| {
                    for (project, session) in adopt {
                        open_tab(state, project, session, Opening::Background)?;
                    }
                    Ok(())
                },
                effects,
            );
        }
    }
}

fn open_tab(
    state: &mut AppState,
    project: ProjectId,
    session: SessionId,
    opening: Opening,
) -> Result<(), AppError> {
    let pane = match opening {
        Opening::Background => state.open_background_terminal_tab(project)?,
        Opening::Selected => {
            state.open_terminal_tab(project)?;
            state.reveal_current_project();
            state
                .window()
                .active_pane
                .ok_or_else(|| AppError::InvalidState("new terminal has no pane".into()))?
        }
    };
    state.set_pane_session(pane, Some(session))
}
