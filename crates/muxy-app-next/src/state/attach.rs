use super::messages::SessionCmd;
use super::{
    Effect, Effects, Epoch, Msg, ProxySettings, Quitting, Reply, Request, S, Screen, Then, Win,
};
use muxy_app_core::{PaneContent, PaneId, ProjectStatus};
use muxy_client::{Attachment, ClientError, RunGrid};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work, attach_tag, missing_session};
use muxy_protocol::{ErrorCode, ExitReason, Feature, SavedScreen, Size};

impl Effect {
    pub(super) fn attach(pane: PaneId, size: Size) -> Self {
        Msg::Session(Win::Main, SessionCmd::Attach(pane, size)).dispatch()
    }
}

impl S {
    pub(super) fn request_attach(&self, pane: PaneId, size: Size) -> Option<Effect> {
        let project = self.state.pane_project(pane)?;
        let id = project.server_id;
        let server = self.servers.get(&id)?;
        let runtime = self.pane_runtime.get(&pane);
        let PaneContent::Terminal { session } = self.state.pane(pane)?.content else {
            return None;
        };
        if !server.ready()
            || server.stopping
            || server.restarting.is_some()
            || (id.is_local() && self.updates.replacing)
            || self.quitting != Quitting::Idle
            || server.catalog.restore.is_some()
            || !self.state.project_intents(id).is_empty()
            || self.pending.contains_key(&pane)
            || project.status() != ProjectStatus::Available
            || runtime.is_some_and(|r| r.retained || r.live().is_some())
        {
            return None;
        }
        let quick = self.active(Win::Quick).filter(|&p| p == pane);
        let colors = quick.map(|_| {
            crate::terminal::window_colors(self, self.system_dark.unwrap_or(true), Win::Quick)
        });
        let home = quick.and_then(|p| self.state.pane_home(p));
        let path = home.unwrap_or_else(|| project.directory.clone());
        let proxy = self.proxy.as_ref().filter(|p| {
            let default = id.is_local() && p.global;
            session.is_none()
                && self.state.starting_proxy(pane).unwrap_or(default)
                && server.features.contains(&Feature::SESSION_ENVIRONMENT)
        });
        let epoch = server.epoch(id);
        let project = project.id;
        let use_proxy = proxy.is_some();
        let environment = proxy.map(ProxySettings::environment).unwrap_or_default();
        Some(Effect::edit(move |next| {
            let directory = next.prepare_creation(pane, &path).into();
            if session.is_none() {
                next.set_pane_proxy(pane, use_proxy)?;
            }
            let work = Work::Attach {
                tag: attach_tag(),
                pane,
                project,
                session,
                directory,
                size,
                environment,
                colors,
                resume_from: next.resume_source(pane).filter(|_| session.is_none()),
            };
            Ok(Then::Attach(epoch, pane, Box::new(work)))
        }))
    }

    fn renew(&mut self, pane: PaneId, last: bool, out: &mut Effects) {
        let local = self.state.pane_server(pane) == Some(muxy_app_core::ServerId::local());
        let size = self.size(pane);
        out.push(Effect::edit(move |next| {
            let id = next.renew_ended_terminal(pane, |path| last && (!local || path.is_dir()))?;
            Ok(Then::Start(id, size))
        }));
    }

    pub(super) fn attachment_reply(&mut self, epoch: Epoch, update: Update, out: &mut Effects) {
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
                        self.ended(id, session, out);
                    } else {
                        self.renew(pane, true, out);
                    }
                }
                return;
            }
            Update::Saved { pane, result } => return self.saved(epoch, pane, result, out),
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
        let detached = self.finish(epoch, pane, Request::Attach).unwrap_or(false);
        if detached && let Some(server) = self.server(epoch) {
            server.references = None;
            self.sync_references(out);
        }
        if self.state.pane_server(pane) != Some(id)
            || detached
            || (session.is_some() && self.state.set_pane_session(pane, session).is_err())
        {
            if self.servers[&id].ready()
                && let Ok(a) = result
            {
                out.push(epoch.send(Work::Detach(a.terminal.channel())));
            }
            if let Some(session) = session {
                if created && !detached {
                    super::transact(out, Then::Cleanup(id), move |state| {
                        state.queue_discard(id, session);
                        Ok(())
                    });
                } else if id.is_local() && self.state.dismiss_sessions(id, [session]) {
                    out.push(Effect::save());
                }
            }
            return;
        }
        if session.is_some() {
            self.state.forget_starting_proxy(pane);
        }
        match result {
            Ok(a) if !self.servers[&id].ready() => {
                out.push(Effect::save());
                self.sync_references(out);
                self.set_screen(pane, Screen::Snapshot(a.terminal.grid), out);
            }
            Ok(a) => super::transact(out, Then::Bound(epoch, pane, Box::new(a)), move |s| {
                s.take_startup_command(pane);
                Ok(())
            }),
            Err(error) => {
                if session.is_some() {
                    out.push(Effect::save());
                }
                if matches!(&error, ClientError::Server(e) if e.code == ErrorCode::BadPath)
                    && self.state.pane_session(pane).is_none()
                    && self.state.starts_outside_project(pane)
                {
                    self.renew(pane, false, out);
                } else if missing_session(&error) {
                    if let Some((_, session)) = self.state.pane_session(pane) {
                        self.ended(id, session, out);
                    }
                } else {
                    self.fail(self.server_message(id, &error.to_string()), out);
                }
            }
        }
    }

    fn saved(&mut self, epoch: Epoch, pane: PaneId, result: Reply<SavedScreen>, out: &mut Effects) {
        let kind = self.pending.get(&pane).map(|p| p.kind);
        if let Some(Request::Saved(session)) = kind
            && self.finish(epoch, pane, Request::Saved(session)).is_some()
            && self.state.pane_session(pane) == Some((epoch.server, session))
            && self.visible_panes().contains(&pane)
        {
            let r = self.pane_runtime.entry(pane).or_default();
            r.exit = Some(result.as_ref().map(|s| s.reason).map_err(|_| ()));
            match result {
                Ok(screen) => {
                    r.scroll = super::scroll::Scroll::default();
                    self.set_screen(pane, Screen::Snapshot(RunGrid::from_saved(screen)), out);
                }
                Err(ClientError::Server(e)) if e.code == ErrorCode::SavedContentUnavailable => {}
                Err(e) => {
                    let msg = tr!("Could not restore terminal output: %@", e.to_string());
                    self.fail(msg, out);
                }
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
        out: &mut Effects,
    ) {
        self.sync_references(out);
        let channel = a.terminal.channel();
        if let Some(command) = command {
            out.push(Effect::Startup(epoch, pane, channel, command.into()));
        }
        let visible = self.visible_panes().contains(&pane);
        if !visible {
            out.push(epoch.send(Work::Detach(channel)));
            self.set_screen(pane, Screen::Snapshot(a.terminal.grid), out);
            return;
        }
        let r = self.pane_runtime.entry(pane).or_default();
        if let Some(frame) = r.viewport {
            if frame.size != a.terminal.grid.size {
                r.scroll = super::scroll::Scroll::default();
                out.push(epoch.send(Work::Resize(channel, frame.size)));
                a.terminal.grid.resize(frame.size);
            }
            out.push(epoch.send(Work::CellSize(channel, frame.cell)));
        }
        r.session_size = Some(a.terminal.grid.size);
        r.blink = None;
        let title = muxy_app_core::title::derive(&a.title, a.process.as_ref(), &a.directory);
        let _ = self.state.set_pane_title(pane, title);
        r.server_input = a.server_input;
        r.process = a.process;
        r.directory = Some(a.directory);
        r.title = a.title;
        self.set_screen(pane, Screen::Live(epoch, a.terminal), out);
        self.send_switch(pane, out);
    }
}
