use muxy_app_core::{ProjectId, ProjectStatus, ServerId};
use muxy_core::{shortcuts::ShortcutId as Id, tr};
use muxy_desktop_core::{
    boot::Update,
    opener::{self, ProjectApp},
};
use muxy_protocol::{
    ExitReason, GitAction, GitPullRequest, GitPullRequestAction, GitReply, GitRequest, GitSummary,
};

use super::{
    Effect, Effects, Epoch, Msg, Reply, S, Then, Win, Work, messages::WindowCmd, transact,
};
use crate::navigation::{Location, Step};

impl S {
    pub(super) fn arrive(
        &mut self,
        previous: &muxy_app_core::AppState,
        index: usize,
        pane: Option<muxy_app_core::PaneId>,
        out: &mut Effects,
    ) {
        self.enter(pane);
        out.push(Effect::Activate(self.foreground));
        let held = self.history.hold();
        let connect = self
            .state
            .current_project()
            .map(|p| p.server_id)
            .filter(|id| !id.is_local());
        self.project_saved(previous, connect, out);
        self.history.release(held);
        if let Some(location) = self.location() {
            self.history.arrive(index, location);
        }
    }

    pub(super) fn location(&self) -> Option<Location> {
        if let Win::Tab(id) = self.surface(self.foreground) {
            let (p, t, _) = self.state.tab_window(id)?;
            return Some(Location {
                project: p.id,
                tab: Some(t.id),
            });
        }
        let p = self.state.current_project()?;
        (p.status() == ProjectStatus::Available && self.server_shown(p.server_id)).then(|| {
            Location {
                project: p.id,
                tab: self.main_tab().map(|t| t.id),
            }
        })
    }

    pub(crate) fn history_step(&self, forward: bool) -> Option<Step> {
        let page = self
            .active(self.foreground)
            .and_then(|id| self.browsers.get(&id))
            .is_some_and(|p| p.history[usize::from(forward)])
            && self.browser_enabled();
        self.history.step(forward, page, self.location(), |mut l| {
            let p = self.state.project(l.project)?;
            if p.status() != ProjectStatus::Available
                || !self.state.is_listed(p)
                || !self.server_shown(p.server_id)
                || p.parent_id.is_some_and(|id| !self.trees_visible(id))
            {
                return None;
            }
            if l.tab.is_none() {
                l.tab = self.state.window().selected_tab.get(&p.id).copied();
            }
            l.tab
                .is_none_or(|id| p.tabs.iter().any(|t| t.id == id))
                .then_some(l)
        })
    }

    pub(super) fn go(&self, forward: bool, out: &mut Effects) {
        #[cfg(not(windows))]
        if matches!(self.history_step(forward), Some(Step::Page))
            && let Some(id) = self.active(self.foreground)
        {
            let key = if forward {
                Id::BrowserForward
            } else {
                Id::BrowserBack
            };
            return out.push(Effect::Page(id, super::webview::Action::Key(key)));
        }
        if let Some(Step::Location(index, target)) = self.history_step(forward) {
            let pane = self
                .state
                .tab_windows()
                .find(|(_, t, _)| Some(t.id) == target.tab)
                .and_then(|(_, _, w)| w.active_pane());
            transact(out, Then::Navigate(index, pane), move |s| {
                match target.tab {
                    _ if let Some(pane) = pane => super::floating::reveal(s, pane),
                    Some(tab) => s.select_tab(target.project, tab),
                    None => s.select_project(target.project),
                }
            });
        }
    }

    pub(crate) fn project_app(&self) -> Option<&ProjectApp> {
        self.state
            .current_project()
            .filter(|p| p.server_id.is_local() && p.status() == ProjectStatus::Available)?;
        opener::default_project_app(&self.apps, self.settings.openers.project_target.as_deref())
    }

    pub(super) fn launch(&self, choice: Option<&String>, out: &mut Effects) {
        let (Some(p), Some(default)) = (self.state.current_project(), self.project_app()) else {
            return;
        };
        let app = choice.unwrap_or(&default.id);
        if !self.apps.iter().any(|a| a.id == *app) {
            return;
        }
        if choice.is_some() && self.settings.openers.project_target.as_ref() != Some(app) {
            let mut settings = self.settings.openers.clone();
            settings.project_target = Some(app.clone());
            out.push(Effect::Openers(Box::new(settings)));
        }
        out.push(Effect::Launch(p.directory.clone(), app.clone()));
    }

    pub(super) fn placeholder(&mut self, name: String, out: &mut Effects) {
        let ui = self.windows.entry(Win::Main).or_default();
        let dialog = muxy_ui_next::Dialog::alert(
            name,
            tr!("This feature is not available yet."),
            tr!("Close"),
        );
        if ui
            .route
            .open(dialog, |d, _, tx| {
                crate::desktop::dispatch(d, Msg::Window(Win::Main, WindowCmd::RefreshFocus), tx);
            })
            .is_ok()
        {
            out.push(Effect::RedrawShared);
        }
    }

    pub(super) fn toggle_bar(&mut self, id: Option<Id>, out: &mut Effects) {
        let a = &mut self.settings.appearance;
        let old = Box::new(a.clone());
        let shown = match id {
            Some(Id::ToggleStatusBar) => &mut a.status_bar_visible,
            Some(_) => &mut a.top_bar_buttons_visible,
            None => &mut a.rail_expanded,
        };
        *shown = !*shown;
        if id == Some(Id::ToggleStatusBar) {
            self.windows.entry(Win::Main).or_default().server_popup = None;
        }
        out.extend([Effect::Appearance(old), Effect::RedrawShared]);
    }

    pub(crate) fn existing_count(&self) -> usize {
        self.state
            .current_project_id()
            .map_or(0, |id| self.available_sessions(id).count())
    }

    pub(super) fn available_sessions(
        &self,
        project: ProjectId,
    ) -> impl Iterator<Item = &muxy_protocol::ProjectSession> {
        let listing = self
            .existing_sessions
            .get(&project)
            .filter(|l| !l.entries.is_empty());
        let refs = listing
            .and_then(|_| self.state.project_server(project))
            .map(|server| self.state.session_references(server))
            .unwrap_or_default();
        listing
            .into_iter()
            .flat_map(|l| &l.entries)
            .filter(move |e| {
                !e.attached
                    && e.info.project == project
                    && !refs.contains(&e.info.id)
                    && matches!(
                        e.status,
                        muxy_protocol::SessionStatus::Live | muxy_protocol::SessionStatus::Starting
                    )
            })
    }
}

#[derive(Default)]
pub(crate) struct Status {
    owner: Option<(Epoch, ProjectId)>,
    request: u64,
    pub(crate) revision: u64,
    pub(crate) has_layouts: bool,
    non_repository: Option<ProjectId>,
    pub(crate) summary: Option<GitSummary>,
    pub(crate) pr: Option<Result<Option<Box<GitPullRequest>>, ()>>,
    loading: bool,
    dirty: bool,
}

const PR: GitAction = GitAction::PullRequest(GitPullRequestAction::Info);

impl Epoch {
    pub(super) fn git(self, project: ProjectId, action: GitAction) -> Effect {
        self.send(Work::Git(GitRequest { project, action }))
    }
}
impl Status {
    pub(super) fn update(&mut self, epoch: Epoch, update: Update, out: &mut Effects) {
        match update {
            Update::ProjectLayouts {
                project,
                request,
                result,
            } if self.owner == Some((epoch, project)) && request == self.request => {
                let any = result.is_ok_and(|list| !list.is_empty());
                if self.has_layouts != any {
                    self.has_layouts = any;
                    out.push(Effect::RedrawShared);
                }
            }
            _ => {}
        }
    }

    pub(super) fn refresh(&mut self, epoch: Epoch, project: ProjectId, out: &mut Effects) {
        if self.owner != Some((epoch, project)) {
            return;
        }
        if self.loading {
            self.dirty = true;
            return;
        }
        self.loading = true;
        out.push(epoch.git(project, GitAction::Summary));
    }

    pub(super) fn git(
        &mut self,
        epoch: Epoch,
        request: GitRequest,
        result: Reply<GitReply>,
        out: &mut Effects,
    ) {
        let project = request.project;
        if self.owner != Some((epoch, project)) {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        match (request.action, result) {
            (GitAction::Summary, Ok(GitReply::Summary(summary))) => {
                if self.summary.as_ref().map(|s| &s.branch) != summary.as_ref().map(|s| &s.branch) {
                    self.pr = None;
                }
                self.non_repository = self.owner.filter(|_| summary.is_none()).map(|o| o.1);
                self.summary = summary;
                if self.summary.is_some() && !self.dirty {
                    out.push(epoch.git(project, PR));
                    out.push(Effect::RedrawShared);
                    return;
                }
            }
            (GitAction::Summary, _) => self.summary = None,
            (PR, Ok(GitReply::PullRequest(pr))) => self.pr = Some(Ok(pr)),
            (PR, _) => self.pr = Some(Err(())),
            _ => return,
        }
        self.loading = false;
        if std::mem::take(&mut self.dirty) {
            self.refresh(epoch, project, out);
        }
        out.push(Effect::RedrawShared);
    }
}

impl S {
    pub(super) fn sync_status(&mut self, out: &mut Effects) {
        let owner = self
            .state
            .current_project_id()
            .and_then(|id| self.repository(id).map(|e| (e, id)));
        if self.status.owner == owner {
            return;
        }
        self.windows.entry(Win::Main).or_default().server_popup = None;
        let request = muxy_desktop_core::boot::attach_tag();
        self.status = Status {
            revision: self.status.revision.wrapping_add(1),
            owner,
            request,
            ..Status::default()
        };
        if let Some((epoch, project)) = owner {
            out.push(epoch.send(Work::ProjectLayouts { project, request }));
            out.push(epoch.git(project, GitAction::Watch));
            self.status.refresh(epoch, project, out);
        }
    }

    pub(super) fn retry_pr(&mut self, out: &mut Effects) {
        if let Some((epoch, project)) = self.status.owner
            && matches!(self.status.pr, Some(Err(())))
            && !self.status.loading
        {
            self.status.pr = None;
            self.status.revision = self.status.revision.wrapping_add(1);
            self.status.loading = true;
            out.push(epoch.git(project, PR));
            out.push(Effect::RedrawShared);
        }
    }

    pub(super) fn repository(&self, id: ProjectId) -> Option<Epoch> {
        let (epoch, p) = self.project_target(id)?;
        let server = self.servers.get(&p.server_id)?;
        (server.catalog.restore.is_none() && self.state.project_intents(p.server_id).is_empty())
            .then_some(epoch)
    }
    pub(crate) fn can_add_worktree(&self, id: ProjectId) -> bool {
        self.trees_visible(id)
            && self.status.non_repository != Some(id)
            && self
                .state
                .project(id)
                .is_some_and(|p| p.status() == ProjectStatus::Available)
    }

    pub(crate) fn tracks_worktrees(&self, id: ProjectId) -> bool {
        !self.state.server_requires_project(id)
            && (self.status.non_repository != Some(id) || self.children_of(id).next().is_some())
    }

    pub(crate) fn server_controls(&self, id: ServerId) -> (bool, bool) {
        let Some(server) = self.servers.get(&id) else {
            return (false, false);
        };
        (
            self.quitting == super::Quitting::Idle
                && (server.worker_available || server.password_needed),
            !server.installing
                && server.ready()
                && server
                    .outdated
                    .as_ref()
                    .is_some_and(muxy_desktop_core::remote_servers::Outdated::updatable),
        )
    }

    pub(crate) fn server_failure(&self, id: ServerId) -> Option<muxy_client::RemoteReason> {
        self.servers.get(&id)?.failure
    }

    pub(crate) fn server_version(&self, id: ServerId) -> Option<&str> {
        Some(&self.servers.get(&id)?.info.as_ref()?.build.version)
    }

    pub(crate) fn exit_label(&self) -> Option<String> {
        let p = self.pane_runtime.get(&self.active(Win::Main)?)?;
        p.retained.then(|| {
            match p.exit.as_ref() {
                Some(Err(())) => tr!("Session exited · Saved output unavailable"),
                Some(Ok(Some(ExitReason::Exited(code)))) => {
                    tr!("Session exited · Exit code %lld", *code)
                }
                Some(Ok(Some(ExitReason::Signaled(sig)))) => {
                    tr!("Session exited · Signal %lld", *sig)
                }
                _ => tr!("Session exited"),
            }
            .into_owned()
        })
    }
}
