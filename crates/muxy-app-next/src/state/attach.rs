use super::messages::SessionCmd;
use super::{Effect, Epoch, Msg, Quitting, Request, S, Screen, Then, Win};
use muxy_app_core::{PaneContent, PaneId, ProjectStatus};
use muxy_client::{Attachment, ClientError, RunGrid};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work, attach_tag, missing_session};
use muxy_protocol::{ErrorCode, ExitReason, Feature, Size};

impl Effect {
    pub(super) fn attach(pane: PaneId, size: Size) -> Self {
        Self::Dispatch(Box::new(Msg::Session(
            Win::Main,
            SessionCmd::Attach(pane, size),
        )))
    }
}

impl S {
    pub(super) fn request_attach(&mut self, pane: PaneId, size: Size, effects: &mut Vec<Effect>) {
        let Some(project) = self.state.pane_project(pane) else {
            return;
        };
        let id = project.server_id;
        let Some(server) = self.servers.get(&id) else {
            return;
        };
        if !server.ready()
            || self.quitting != Quitting::Idle
            || !matches!(
                self.state.pane(pane).map(|p| &p.content),
                Some(PaneContent::Terminal { .. })
            )
            || server.catalog.restore.is_some()
            || !self.state.project_intents(id).is_empty()
            || self.pending.contains_key(&pane)
            || project.status() != ProjectStatus::Available
            || self
                .pane_runtime
                .get(&pane)
                .is_some_and(|r| r.retained || r.live().is_some())
        {
            return;
        }
        let mut next = Box::new(self.state.clone());
        let home = self
            .state
            .pane_tab(pane)
            .is_none()
            .then(|| self.state.pane_home(pane))
            .flatten();
        let directory = next
            .prepare_creation(pane, home.as_ref().unwrap_or(&project.directory))
            .into();
        let session = next.pane_session(pane).map(|(_, s)| s);
        let mut environment = std::collections::BTreeMap::new();
        if session.is_none() {
            let proxy = self.proxy.as_ref().filter(|p| {
                next.starting_proxy(pane)
                    .unwrap_or(id.is_local() && p.global)
                    && server.features.contains(&Feature::SESSION_ENVIRONMENT)
            });
            let _ = next.set_pane_proxy(pane, proxy.is_some());
            if let Some(p) = proxy {
                environment = p.environment();
            }
        }
        let work = Work::Attach {
            tag: attach_tag(),
            pane,
            project: project.id,
            session,
            directory,
            size,
            environment,
            colors: None,
            resume_from: next.resume_source(pane).filter(|_| session.is_none()),
        };
        effects.push(Effect::Save(
            next,
            Then::Attach(server.epoch(id), pane, Box::new(work)),
        ));
    }

    fn renew(&mut self, pane: PaneId, last: bool, effects: &mut Vec<Effect>) {
        let local = self
            .state
            .pane_server(pane)
            .is_some_and(muxy_app_core::ServerId::is_local);
        let mut next = Box::new(self.state.clone());
        match next.renew_ended_terminal(pane, |path| last && (!local || path.is_dir())) {
            Ok(id) => effects.push(Effect::Save(next, Then::Start(id, self.size(pane)))),
            Err(e) => self.fail(e.to_string(), effects),
        }
    }

    pub(super) fn attachment_reply(
        &mut self,
        epoch: Epoch,
        update: Update,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let (pane, session, created, result) = match update {
            Update::EndReason {
                pane,
                session,
                result,
            } => {
                let kind = Request::EndReason(session);
                if self.finish(epoch, pane, kind).is_some()
                    && self.state.pane_session(pane) == Some((id, session))
                {
                    if matches!(result, Ok(Some(ExitReason::Exited(_) | ExitReason::Ended))) {
                        self.ended(id, session, effects);
                    } else {
                        self.renew(pane, true, effects);
                    }
                }
                return;
            }
            Update::Saved { pane, result } => return self.saved(epoch, pane, result, effects),
            Update::Attached {
                pane,
                session,
                created,
                attachment,
            } => {
                if let Some(server) = self.server(epoch) {
                    server.last_channel = server.last_channel.max(attachment.terminal.channel().0);
                }
                (pane, Some(session), created, Ok(attachment))
            }
            Update::AttachFailed {
                pane,
                session,
                created,
                error,
            } => (pane, session, created, Err(error)),
            _ => return,
        };
        let Some(detached) = self.finish(epoch, pane, Request::Attach) else {
            if let Ok(a) = result {
                effects.push(epoch.send(Work::Detach(a.terminal.channel())));
            }
            return;
        };
        if detached && let Some(server) = self.server(epoch) {
            server.references = None;
            self.sync_references(effects);
        }
        if self.state.pane_server(pane) != Some(id) || detached {
            if let Ok(a) = result {
                effects.push(epoch.send(Work::Detach(a.terminal.channel())));
            }
            if let Some(session) = session {
                if created && !detached {
                    let mut next = Box::new(self.state.clone());
                    next.queue_discard(id, session);
                    next.prepare_closes(id);
                    effects.push(Effect::Save(next, Then::Cleanup(id)));
                } else if id.is_local() && self.state.dismiss_sessions(id, [session]) {
                    effects.push(self.save());
                }
            }
            return;
        }
        match result {
            Ok(a) => self.transact(
                Then::Bound(epoch, pane, Box::new(a)),
                |s| {
                    s.forget_starting_proxy(pane);
                    s.take_startup_command(pane);
                    s.set_pane_session(pane, session)
                },
                effects,
            ),
            Err(error) => {
                if session.is_some() {
                    self.state.forget_starting_proxy(pane);
                    let _ = self.state.set_pane_session(pane, session);
                    effects.push(self.save());
                }
                if matches!(&error, ClientError::Server(e) if e.code == ErrorCode::BadPath)
                    && self.state.pane_session(pane).is_none()
                    && self.state.starts_outside_project(pane)
                {
                    self.renew(pane, false, effects);
                } else if missing_session(&error) {
                    if let Some((_, session)) = self.state.pane_session(pane) {
                        self.ended(id, session, effects);
                    }
                } else {
                    self.fail(self.server_message(id, &error.to_string()), effects);
                }
            }
        }
    }

    fn saved(
        &mut self,
        epoch: Epoch,
        pane: PaneId,
        result: Result<muxy_protocol::SavedScreen, ClientError>,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let Some(super::Pending {
            owner,
            kind: Request::Saved(session),
            ..
        }) = self.pending.get(&pane)
        else {
            return;
        };
        if *owner != epoch {
            return;
        }
        let valid = self.state.pane_session(pane) == Some((id, *session));
        self.pending.remove(&pane);
        if valid && self.visible_panes().contains(&pane) {
            let r = self.pane_runtime.entry(pane).or_default();

            r.exit = Some(result.as_ref().map(|s| s.reason).map_err(|_| ()));
            match result {
                Ok(screen) => {
                    r.screen = Some(Screen::Snapshot(RunGrid::from_saved(screen)));
                }
                Err(ClientError::Server(e)) if e.code == ErrorCode::SavedContentUnavailable => {}
                Err(e) => self.fail(
                    tr!("Could not restore terminal output: %@", e.to_string()).to_string(),
                    effects,
                ),
            }
        }
    }

    fn finish(&mut self, epoch: Epoch, pane: PaneId, kind: Request) -> Option<bool> {
        let p = self.pending.get(&pane)?;
        if p.owner != epoch || p.kind != kind {
            return None;
        }
        self.pending.remove(&pane).map(|p| p.detached)
    }

    pub(super) fn bound(
        &mut self,
        epoch: Epoch,
        pane: PaneId,
        mut a: Attachment,
        command: Option<&str>,
        effects: &mut Vec<Effect>,
    ) {
        self.sync_references(effects);
        let channel = a.terminal.channel();
        if let Some(command) = command {
            effects.push(Effect::Startup(epoch, pane, channel, command.into()));
        }
        if !self.visible_panes().contains(&pane) {
            effects.push(epoch.send(Work::Detach(channel)));
            self.pane_runtime.entry(pane).or_default().screen =
                Some(Screen::Snapshot(a.terminal.grid));
            return;
        }
        let r = self.pane_runtime.entry(pane).or_default();
        if let Some(size) = r.viewport.filter(|s| *s != a.terminal.grid.size) {
            effects.push(epoch.send(Work::Resize(channel, size)));
            a.terminal.grid.resize(size);
        }
        let title = muxy_app_core::title::derive(&a.title, a.process.as_ref(), &a.directory);
        let _ = self.state.set_pane_title(pane, title);
        r.server_input = a.server_input;
        r.process = a.process;
        r.directory = Some(a.directory);
        r.title = a.title;
        r.screen = Some(Screen::Live(epoch, a.terminal));
    }
}
