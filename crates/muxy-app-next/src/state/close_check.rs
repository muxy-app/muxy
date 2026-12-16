use muxy_app_core::{PaneId, ProjectStatus, TabId, closing::runs_program, settings::CloseBehavior};
use muxy_core::tr;
use muxy_desktop_core::boot::{CloseCheckId, Work, missing_session};
use muxy_protocol::{ForegroundProcess, SessionId};

use super::{
    CloseRequest, Effects, Epoch, Quitting, Reply, S, Win, active::tab_project, projects::Prompt,
};

impl S {
    fn targets(&self, tabs: &[TabId], pane: Option<PaneId>, restart: bool) -> Option<Vec<PaneId>> {
        let p = tab_project(&self.state, *tabs.first()?)?;
        if p.status() == ProjectStatus::Missing {
            return None;
        }
        let mut panes = Vec::new();
        for id in tabs {
            let t = p.tabs.iter().find(|t| t.id == *id)?;
            if !restart && t.pinned && !t.detached() && (pane.is_none() || t.panes.len() == 1) {
                return None;
            }
            match pane {
                Some(id) if t.layout.contains(id) => panes.push(id),
                Some(_) => return None,
                None => panes.extend(t.layout.leaves()),
            }
        }
        Some(panes)
    }

    pub(super) fn begin_close(
        &mut self,
        window: Win,
        tabs: Vec<TabId>,
        pane: Option<PaneId>,
        restart: Option<bool>,
        out: &mut Effects,
    ) {
        if self.quitting != Quitting::Idle || self.close_request.is_some() {
            return;
        }
        let Some(panes) = self.targets(&tabs, pane, restart.is_some()) else {
            return;
        };
        let ending = self.state.sessions_ended_by_closing(&panes);
        let behavior = if restart.is_some() {
            CloseBehavior::CloseSession
        } else {
            self.settings.window.close_behavior
        };
        let request = CloseRequest {
            window,
            tabs,
            panes,
            whole_tab: pane.is_none(),
            ending,
            checking: 0,
            check: None,
            dialog: None,
            behavior,
            restart,
        };
        self.check_next(request, out);
    }

    fn check_next(&mut self, mut r: CloseRequest, out: &mut Effects) {
        if r.behavior == CloseBehavior::CloseSession && self.settings.window.confirm_running_process
        {
            while let Some(&(pane, id, session)) = r.ending.get(r.checking) {
                let runtime = self.pane_runtime.get(&pane);
                if let Some(server) = self.servers.get(&id).filter(|s| s.ready())
                    && !runtime.is_some_and(|p| p.retained)
                {
                    let check = CloseCheckId::new();
                    out.push(server.epoch(id).send(Work::CheckClose {
                        check,
                        session,
                        size: self.size(pane),
                    }));
                    r.check = Some(check);
                    self.close_request = Some(r);
                    return;
                }
                if runtime.is_some_and(|p| p.live().is_some() && runs_program(p.process.as_ref())) {
                    return self.ask_close(r);
                }
                r.checking += 1;
            }
        }
        self.confirmed(r, out);
    }

    fn ask_close(&mut self, mut r: CloseRequest) {
        self.ask(r.window, Prompt::Close);
        if let Some((id, Prompt::Close)) = &self.windows[&r.window].prompt {
            r.dialog = Some(*id);
            self.close_request = Some(r);
        }
    }

    pub(super) fn checked(
        &mut self,
        epoch: Epoch,
        check: CloseCheckId,
        session: SessionId,
        result: Reply<Option<ForegroundProcess>>,
        out: &mut Effects,
    ) {
        let matches =
            |r: &mut CloseRequest| r.check == Some(check) && r.ending[r.checking].1 == epoch.server;
        let Some(mut r) = self.close_request.take_if(matches) else {
            return;
        };
        let (pane, id, target) = r.ending[r.checking];
        if session != target || self.state.pane_session(pane) != Some((id, target)) {
            return;
        }
        r.check = None;
        match result {
            Ok(p) if runs_program(p.as_ref()) => return self.ask_close(r),
            Err(e) if !missing_session(&e) => {
                let msg = tr!("Could not check the running process: %@", e.to_string());
                return self.fail(msg, out);
            }
            _ => {}
        }
        r.checking += 1;
        self.check_next(r, out);
    }

    pub(super) fn confirmed(&mut self, r: CloseRequest, out: &mut Effects) {
        let pane = (!r.whole_tab).then_some(r.panes[0]);
        if self.quitting == Quitting::Idle
            && self.targets(&r.tabs, pane, r.restart.is_some()).as_ref() == Some(&r.panes)
            && self.state.sessions_ended_by_closing(&r.panes) == r.ending
        {
            self.close(r, out);
        }
    }
}
