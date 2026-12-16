use super::{CloseRequest, Effect, Epoch, Quitting, S, Then, Win};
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
        effects: &mut Vec<Effect>,
    ) {
        let Some(tab) = self.state.pane_tab(pane) else {
            return;
        };
        let Some((id, _)) = self.state.pane_session(pane) else {
            return;
        };
        if self.quitting != Quitting::Idle
            || self.close_request.is_some()
            || self.windows.values().any(|ui| ui.prompt.is_some())
        {
            return;
        }
        if let Some(proxy) = restart {
            if let Some(s) = self.servers.get(&id)
                && s.ready()
                && (!proxy
                    || self.proxy.is_some() && s.features.contains(&Feature::SESSION_ENVIRONMENT))
            {
                self.begin_close(win, vec![tab], Some(pane), restart, effects);
            }
        } else {
            self.detach(vec![pane], effects);
        }
    }

    fn detach(&mut self, panes: Vec<PaneId>, effects: &mut Vec<Effect>) {
        self.transact(
            Then::Detached(panes.clone()),
            |s| panes.into_iter().try_for_each(|id| s.detach_pane(id)),
            effects,
        );
    }

    pub(super) fn close(&mut self, r: CloseRequest, effects: &mut Vec<Effect>) {
        if r.behavior == CloseBehavior::Detach {
            return self.detach(r.panes, effects);
        }
        let pane = r.panes[0];
        let Some(p) = self.tab_project(r.tabs[0]) else {
            return;
        };
        let mut next = Box::new(self.state.clone());
        let then = if let Some(proxy) = r.restart {
            let directory = self.directory(pane).unwrap_or_else(|| p.directory.clone());
            next.restart_terminal(pane).map(|id| {
                next.plan_creation(id, Some(&directory), Some(proxy));
                Then::Start(id, self.size(pane))
            })
        } else {
            let closed = if r.whole_tab {
                r.tabs
                    .into_iter()
                    .try_for_each(|tab| next.close_tab(p.id, tab))
            } else {
                next.close_pane(pane)
            };
            closed.map(|()| Then::Removed(p.server_id))
        };
        match then {
            Ok(then) => {
                for (_, server, session) in r.ending {
                    next.queue_discard(server, session);
                }
                effects.push(Effect::Save(next, then));
            }
            Err(e) => self.fail(e.to_string(), effects),
        }
    }
}

impl S {
    pub(super) fn quit(&mut self, all: bool, effects: &mut Vec<Effect>) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let local = ServerId::local();
        if all {
            if !self.servers[&local].ready() {
                return self.fail(
                    tr!("Connect to the server before ending all sessions").into_owned(),
                    effects,
                );
            }
            self.quitting = Quitting::EndAll;
            let mut sessions = self.state.session_references(local);
            sessions.extend(self.state.pending_discards(local));
            effects.push(
                self.servers[&local]
                    .epoch(local)
                    .send(Work::EndAll(sessions)),
            );
        } else {
            self.quitting = Quitting::Preserve;
            for (&id, server) in &self.servers {
                if id.is_local() || server.ready() {
                    self.flushing.insert(id);
                    effects.push(server.epoch(id).send(Work::Flush));
                }
            }
        }
    }

    pub(super) fn flushed(&mut self, epoch: Epoch, effects: &mut Vec<Effect>) {
        let id = epoch.server;
        if !self.flushing.contains(&id) {
            return;
        }
        if self.pending.values().any(|p| p.owner == epoch)
            || !self.servers[&id].discarding.is_empty()
        {
            effects.push(epoch.send(Work::Flush));
        } else {
            self.flushing.remove(&id);
            if self.flushing.is_empty() {
                effects.push(Effect::Save(Box::new(self.state.clone()), Then::Quit));
            }
        }
    }

    pub(super) fn cancel_quit(&mut self, effects: &mut Vec<Effect>) {
        self.quitting = Quitting::Idle;
        self.flushing.clear();
        effects.push(Effect::CancelQuit);
        self.sync_screens(effects);
    }
}
