use super::{
    CloseRequest, Effect, Effects, Epoch, Quitting, Reply, S, Then, Win, active::tab_project,
};
use muxy_app_core::{PaneId, ServerId, settings::CloseBehavior};
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::Feature;

impl S {
    pub(super) fn terminal_close(
        &mut self,
        win: Win,
        pane: PaneId,
        restart: Option<bool>,
        out: &mut Effects,
    ) {
        let target = self.state.pane_tab(pane).zip(self.state.pane_session(pane));
        let Some((tab, (id, _))) = target else { return };
        if self.quitting != Quitting::Idle
            || self.close_request.is_some()
            || self.windows.values().any(|ui| !ui.prompts.is_empty())
        {
            return;
        }
        if let Some(proxy) = restart {
            if let Some(s) = self.servers.get(&id)
                && s.ready()
                && (!proxy
                    || self.proxy.is_some() && s.features.contains(&Feature::SESSION_ENVIRONMENT))
            {
                self.begin_close(win, vec![tab], Some(pane), restart, out);
            }
        } else {
            Self::detach(vec![pane], out);
        }
    }

    fn detach(panes: Vec<PaneId>, out: &mut Effects) {
        super::transact(out, Then::Detached(panes.clone()), move |s| {
            panes.into_iter().try_for_each(|id| s.detach_pane(id))
        });
    }

    pub(super) fn close(&mut self, r: CloseRequest, out: &mut Effects) {
        if r.behavior == CloseBehavior::Detach {
            return Self::detach(r.panes, out);
        }
        let pane = r.panes[0];
        let Some(p) = tab_project(&self.state, r.tabs[0]) else {
            return;
        };
        let (project, server) = (p.id, p.server_id);
        let restart = r.restart.map(|proxy| {
            let directory = self.directory(pane).unwrap_or_else(|| p.directory.clone());
            (proxy, directory, self.size(pane))
        });
        out.push(Effect::edit(move |next| {
            let ending = next.sessions_ended_by_closing(&r.panes);
            let then = if let Some((proxy, directory, size)) = restart {
                let id = next.restart_terminal(pane)?;
                next.plan_creation(id, Some(&directory), Some(proxy));
                Then::Start(id, size)
            } else {
                if r.whole_tab {
                    for tab in r.tabs {
                        next.close_tab(project, tab)?;
                    }
                } else {
                    next.close_pane(pane)?;
                }
                Then::Removed(server)
            };
            for (_, server, session) in ending {
                next.queue_discard(server, session);
            }
            Ok(then)
        }));
    }

    pub(super) fn quit(&mut self, all: bool, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let local = ServerId::local();
        if all {
            let server = &self.servers[&local];
            if !server.ready() {
                let msg = tr!("Connect to the server before ending all sessions");
                return self.fail(msg, out);
            }
            self.quitting = Quitting::EndAll;
            let mut sessions = self.state.session_references(local);
            sessions.extend(self.state.pending_discards(local));
            out.push(server.epoch(local).send(Work::EndAll(sessions)));
        } else {
            self.quitting = Quitting::Preserve;
            for (&id, server) in &self.servers {
                if id.is_local() || server.ready() {
                    self.flushing.insert(id);
                    out.push(server.epoch(id).send(Work::Flush));
                }
            }
        }
    }

    pub(super) fn ended_all(&mut self, result: Reply<()>, out: &mut Effects) {
        if self.quitting != Quitting::EndAll {
            return;
        }
        let id = ServerId::local();
        match result {
            Ok(()) => super::transact(out, Then::Quit, move |state| {
                state.clear_terminal_panes(id)?;
                for session in state.pending_discards(id).to_vec() {
                    state.complete_discard(id, session);
                }
                Ok(())
            }),
            Err(error) => {
                self.cancel_quit(out);
                let msg = tr!("Could not end all sessions: %@", error.to_string());
                self.fail(msg, out);
            }
        }
    }

    pub(super) fn flushed(&mut self, epoch: Epoch, out: &mut Effects) {
        let id = epoch.server;
        if !self.flushing.contains(&id) {
            return;
        }
        if self.pending.values().any(|p| p.owner == epoch)
            || !self.servers[&id].discarding.is_empty()
        {
            out.push(epoch.send(Work::Flush));
        } else {
            self.flushing.remove(&id);
            if self.flushing.is_empty() {
                out.push(Effect::edit(|_| Ok(Then::Quit)));
            }
        }
    }

    pub(super) fn cancel_quit(&mut self, out: &mut Effects) {
        self.quitting = Quitting::Idle;
        self.flushing.clear();
        out.push(Effect::CancelQuit);
        self.sync_screens(out);
    }
}
