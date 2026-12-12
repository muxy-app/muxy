use std::convert::Infallible;

use super::{AppModel, ConnectionState, Overlay, Work};
use gpui::Context;
use muxy_app_core::browser::api;
use muxy_app_core::browser::automation::{Args, flag, string};
use muxy_app_core::{AppError, LocalCatalog, PaneId, ServerId};
use muxy_client::ClientError;
use muxy_protocol::{CatalogPage, ErrorCode, OperationId, ProjectId, ProjectMutation, SessionId};
use muxy_ui::tr;
use serde_json::Value;

impl AppModel {
    pub(crate) fn can_open_local_folders(&self) -> bool {
        self.servers.get(ServerId::local()).is_some_and(|runtime| {
            runtime.catalog.identified || runtime.connection == ConnectionState::Disconnected
        })
    }

    pub(super) fn refresh_catalog(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if self.ready(server)
            && self
                .servers
                .get(server)
                .is_some_and(|runtime| !runtime.catalog.pending)
        {
            let pending = self.send(server, Work::ReadCatalog, cx);
            if let Some(runtime) = self.servers.get_mut(server) {
                runtime.catalog.pending = pending;
            }
        }
    }

    pub(super) fn replay_projects(&mut self, cx: &mut Context<Self>) {
        for server in self.servers.ids() {
            self.replay_server_projects(server, cx);
        }
    }

    fn replay_server_projects(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if !self.ready(server)
            || !self.identified(server)
            || self
                .servers
                .get(server)
                .is_none_or(|runtime| runtime.catalog.replaying)
        {
            return;
        }
        if let Some(intent) = self.state.project_intents(server).first().cloned() {
            let replaying = self.send(server, Work::MutateProject(intent), cx);
            if let Some(runtime) = self.servers.get_mut(server) {
                runtime.catalog.replaying = replaying;
            }
        }
    }

    pub(super) fn receive_project_mutation(
        &mut self,
        server: ServerId,
        operation: OperationId,
        result: Result<u64, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let accepted = result.is_ok();
        let previous_project = self.state.current_project_id();
        if let Some(project) = self
            .state
            .finish_empty_project_removal(server, operation, accepted)
        {
            self.receive_empty_project_removal(server, project, previous_project, result, cx);
            return;
        }
        let Some(pending) = self
            .state
            .project_intents(server)
            .first()
            .filter(|intent| intent.operation == operation)
        else {
            return;
        };
        let created = match &pending.mutation {
            ProjectMutation::Create(record) => Some(record.id),
            _ => None,
        };
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        runtime.catalog.replaying = false;
        match result {
            Ok(revision) => runtime.catalog.dirty = runtime.catalog.dirty.max(revision),
            Err(ClientError::Server(error)) if error.code != ErrorCode::PersistenceFailed => {
                self.fail(self.server_message(server, &error.message), cx);
            }
            Err(error) => {
                self.fail(
                    tr!("Project edit is pending: %@", error.to_string()).to_string(),
                    cx,
                );
                return;
            }
        }
        let removed = self.state.removed_projects().len();
        match self.transact(
            |state| state.complete_project_intent(server, operation, accepted),
            cx,
        ) {
            Ok(Some(())) => {}
            Ok(None) => return,
            Err(error) => {
                self.fail(error.to_string(), cx);
                return;
            }
        }
        if self.state.removed_projects().len() != removed
            && matches!(&self.overlay, Some(Overlay::Menu(menu)) if menu.restores_removed_projects())
        {
            self.dismiss_overlay(cx);
        }
        if accepted {
            self.sync_git(cx);
            if let Some(project) = created {
                self.sync_worktrees(project, cx);
            }
        }
        if self.state.project_intents(server).is_empty() {
            self.refresh_catalog(server, cx);
        } else {
            self.replay_server_projects(server, cx);
        }
    }

    fn receive_empty_project_removal(
        &mut self,
        server: ServerId,
        project: ProjectId,
        previous_project: Option<ProjectId>,
        result: Result<u64, ClientError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(revision) => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.catalog.dirty = runtime.catalog.dirty.max(revision);
                }
                self.save(cx);
                if matches!(&self.overlay, Some(Overlay::Menu(menu)) if menu.restores_removed_projects())
                {
                    self.dismiss_overlay(cx);
                }
                self.sync_git(cx);
                self.sync_extension_events(cx);
                self.record_location();
                self.sync_visible(cx);
                self.forget_expired_calls(cx);
                if previous_project != self.state.current_project_id() {
                    self.focus_owner.request_active_pane();
                }
                self.refresh_catalog(server, cx);
            }
            Err(ClientError::Disconnected) => {
                self.disconnect(server, cx);
                return;
            }
            Err(ClientError::Server(error))
                if matches!(
                    error.code,
                    ErrorCode::BadRequest | ErrorCode::Unsupported | ErrorCode::UnknownProject
                ) =>
            {
                if error.code == ErrorCode::UnknownProject {
                    self.refresh_catalog(server, cx);
                }
            }
            Err(error) => self.fail(self.server_message(server, &error.to_string()), cx),
        }
        self.finish_empty_project_cleanup(server, project, cx);
        cx.notify();
    }

    pub(super) fn receive_catalog(
        &mut self,
        server: ServerId,
        result: Result<CatalogPage, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let identifying_local = server.is_local() && !self.servers.local.catalog.identified;
        self.apply_catalog_result(server, result, cx);
        if identifying_local {
            self.refresh_unidentified_remotes(cx);
        }
    }

    fn apply_catalog_result(
        &mut self,
        server: ServerId,
        result: Result<CatalogPage, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        runtime.catalog.pending = false;
        let page = match result {
            Ok(page) => page,
            Err(ClientError::Disconnected) => return,
            Err(error) => {
                self.server_problem(
                    server,
                    tr!("Could not refresh projects: %@", error.to_string()).to_string(),
                    cx,
                );
                return;
            }
        };
        let replaced = server.is_local()
            && self
                .state
                .server_identity(server)
                .is_some_and(|identity| identity != page.server);
        if replaced {
            runtime.catalog.dirty = 0;
        } else if page.revision < self.state.catalog_revision(server) {
            return;
        }
        if self.waiting_for_local_catalog(server) {
            return;
        }
        if self
            .servers
            .get(server)
            .is_some_and(|runtime| page.revision < runtime.catalog.dirty)
        {
            self.refresh_catalog(server, cx);
            return;
        }
        if self.take_catalog(server, &page, cx) {
            self.finish_catalog(server, page.revision, cx);
        }
    }

    pub(super) fn receive_restore_sessions(
        &mut self,
        result: Result<Vec<muxy_protocol::SessionInfo>, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let local = ServerId::local();
        if !self.ready(local) {
            return;
        }
        self.servers.local.catalog.pending = false;
        let sessions = match result {
            Ok(sessions) => sessions,
            Err(error) => {
                self.disconnect(local, cx);
                self.server_problem(local, error.to_string(), cx);
                self.connect_server(local, cx);
                return;
            }
        };
        self.updates.sessions = sessions.len();
        self.servers.local.catalog.restore = Some(sessions);
        let revision = self.state.catalog_revision(local);
        if self.servers.local.catalog.dirty > revision {
            self.refresh_catalog(local, cx);
        } else {
            self.finish_catalog(local, revision, cx);
            self.refresh_unidentified_remotes(cx);
        }
    }

    fn finish_catalog(&mut self, server: ServerId, revision: u64, cx: &mut Context<Self>) {
        let first = self.servers.get_mut(server).is_some_and(|runtime| {
            runtime.catalog.identified = true;
            !std::mem::replace(&mut runtime.settled, true)
        });
        self.prune_dismissed(server, cx);
        self.sync_session_names(cx);
        if !self.state.project_intents(server).is_empty() {
            self.replay_server_projects(server, cx);
        } else if let Some(sessions) = self
            .servers
            .get_mut(server)
            .and_then(|runtime| runtime.catalog.restore.take())
        {
            self.apply_restore(server, &sessions, cx);
            if server.is_local() {
                self.resume_update_attaches(cx);
            }
            self.sync_all_worktrees(cx);
        }
        if server.is_local()
            && self.servers.local.catalog.restore.is_none()
            && let Some(session) = self.unowned_quick_session()
        {
            self.send(server, Work::LocateSession(session), cx);
        }
        if server.is_local()
            && std::mem::take(&mut self.fresh_launch)
            && !self.state.projects().iter().any(|p| !p.tabs.is_empty())
        {
            self.new_home_tab(ServerId::local(), cx);
        }
        if let Some((_, project, context)) = self
            .git
            .select_after_catalog
            .take_if(|(owner, _, _)| *owner == server)
            && context == self.git.interaction
            && self.state.project(project).is_some()
        {
            if let Some(parent) = self
                .state
                .project(project)
                .and_then(|project| project.parent_id)
            {
                self.expanded_worktrees.insert(parent);
            }
            self.select_project(project, cx);
        }
        self.sync_visible(cx);
        self.resume_worktree_pruning(server, cx);
        if first {
            self.settle_layout_on(server, cx);
        }
        self.resume_empty_project_cleanup(server, cx);
        if self
            .servers
            .get(server)
            .is_some_and(|runtime| runtime.catalog.dirty > revision)
        {
            self.refresh_catalog(server, cx);
        }
        self.resume_activity_navigation(server, cx);
        self.resume_remote(server, cx);
        self.resume_folders(server, cx);
        self.resume_session_link(cx);
        self.check_remote_projects(server, cx);
        cx.notify();
    }

    fn waiting_for_local_catalog(&self, server: ServerId) -> bool {
        let local = &self.servers.local;
        let identifying = match local.connection {
            ConnectionState::Connecting => true,
            ConnectionState::Ready => local.catalog.pending,
            ConnectionState::Disconnected => false,
        };
        !server.is_local()
            && !local.catalog.identified
            && (self.state.server_identity(ServerId::local()).is_none()
                || (identifying && self.state.server_identity(server).is_none()))
    }

    pub(super) fn refresh_unidentified_remotes(&mut self, cx: &mut Context<Self>) {
        for remote in self.servers.ids() {
            if !self.identified(remote) && !self.waiting_for_local_catalog(remote) {
                self.refresh_catalog(remote, cx);
            }
        }
    }

    fn take_catalog(
        &mut self,
        server: ServerId,
        page: &CatalogPage,
        cx: &mut Context<Self>,
    ) -> bool {
        let alias = server
            .is_local()
            .then(|| self.state.provisional_alias(page.server))
            .flatten();
        if alias.is_some_and(|alias| self.state.catalog_revision(alias) > page.revision) {
            self.refresh_catalog(server, cx);
            return false;
        }
        let mut next = self.state.clone();
        let kept = self.kept_catalog().filter(|_| server.is_local());
        let first = self.state.server_identity(server).is_none();
        let applied = if server.is_local() {
            next.apply_local_catalog(page, kept.is_some())
        } else if first && !self.servers.local.catalog.identified {
            next.apply_provisional_catalog(server, page)
                .map(|()| LocalCatalog::Applied)
        } else {
            next.apply_catalog(server, page)
                .map(|()| LocalCatalog::Applied)
        };
        let applied = match applied {
            Ok(applied) => applied,
            Err(error) => {
                self.server_failed(server, &error, cx);
                return false;
            }
        };
        if !self.finish_save(muxy_app_core::store::save(&self.path, &next), cx) {
            return false;
        }
        if let Some(alias) = alias {
            self.retire_remote_connection(alias, cx);
        }
        self.state = next;
        if let Some(alias) = alias {
            self.server_failed(
                alias,
                &AppError::DuplicateServer {
                    server: alias,
                    existing: server,
                },
                cx,
            );
        }
        if applied != LocalCatalog::Applied
            && let Some(runtime) = self.servers.get_mut(server)
        {
            runtime.shown = None;
        }
        if applied == LocalCatalog::Fresh || (first && kept.is_some()) {
            let kept =
                kept.map(|kept| tr!("Your previous projects are kept in %@", kept).to_string());
            self.show_toast(
                tr!("The server started with a fresh project list").to_string(),
                kept,
                cx,
            );
        }
        self.forget_expired_calls(cx);
        if alias.is_some() {
            self.servers.local.catalog.pending = self.send(server, Work::ReadRestoreSessions, cx);
            return false;
        }
        true
    }

    fn server_failed(&mut self, server: ServerId, error: &AppError, cx: &mut Context<Self>) {
        let cause = matches!(error, AppError::ServerChanged(_))
            .then(|| self.unreadable_message(server))
            .flatten();
        self.server_problem(server, cause.unwrap_or_else(|| error.to_string()), cx);
    }

    fn kept_catalog(&self) -> Option<String> {
        let info = self.servers.get(ServerId::local())?.info.as_ref()?;
        let file = info.unreadable.iter().find(|file| file.is_catalog())?;
        Some(file.kept_as.as_path().display().to_string())
    }
}

#[derive(Default)]
pub(super) struct Synchronization {
    pub(super) pending: bool,
    pub(super) dirty: u64,
    pub(super) restore: Option<Vec<muxy_protocol::SessionInfo>>,
    pub(super) identified: bool,
    pub(super) replaying: bool,
    pub(super) empty_cleanup: super::tabs::EmptyProjectCleanup,
    pub(super) cancelling: std::collections::HashSet<OperationId>,
    pub(super) cleanup_failure: Option<String>,
}

impl AppModel {
    pub(super) fn receive_creation_cancelled(
        &mut self,
        server: ServerId,
        operation: OperationId,
        result: Result<(), ClientError>,
        cx: &mut Context<Self>,
    ) {
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.catalog.cancelling.remove(&operation);
        }
        match result {
            Ok(()) => {
                let _ = self.transact(
                    |state| {
                        state.complete_cancellation(server, operation);
                        Ok::<_, Infallible>(())
                    },
                    cx,
                );
                self.settle_cleanup(server, cx);
            }
            Err(error) => self.report_cleanup_failure(
                server,
                tr!("Closed pane cleanup is pending: %@", error.to_string()).to_string(),
                cx,
            ),
        }
    }

    fn report_cleanup_failure(
        &mut self,
        server: ServerId,
        message: String,
        cx: &mut Context<Self>,
    ) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        if runtime.catalog.cleanup_failure.is_some() {
            return;
        }
        runtime.catalog.cleanup_failure = Some(message.clone());
        self.fail(message, cx);
    }

    fn settle_cleanup(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if !self.state.pending_discards(server).is_empty()
            || !self.state.pending_cancellations(server).is_empty()
        {
            return;
        }
        let Some(message) = self
            .servers
            .get_mut(server)
            .and_then(|runtime| runtime.catalog.cleanup_failure.take())
        else {
            return;
        };
        if self.error.as_deref() == Some(message.as_str()) {
            self.set_banner_error(None);
            cx.notify();
        }
    }
    pub(super) fn receive_discarded(
        &mut self,
        server: ServerId,
        session: SessionId,
        result: Result<(), ClientError>,
        cx: &mut Context<Self>,
    ) {
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.discarding.remove(&session);
        }
        match result {
            Ok(()) => {
                let _ = self.transact(
                    |state| {
                        state.complete_discard(server, session);
                        Ok::<_, Infallible>(())
                    },
                    cx,
                );
                self.settle_cleanup(server, cx);
            }
            Err(ClientError::Disconnected) => self.disconnect(server, cx),
            Err(error) => self.report_cleanup_failure(
                server,
                tr!(
                    "Tab closed; server cleanup is pending: %@",
                    error.to_string()
                )
                .to_string(),
                cx,
            ),
        }
    }
}

impl AppModel {
    pub(crate) fn session_listing_ready(&self) -> bool {
        self.ready(self.status_server())
    }

    pub(crate) fn sessions_revision(&self, project: ProjectId) -> Option<u64> {
        let server = self.state.project_server(project)?;
        self.servers
            .get(server)
            .filter(|_| self.ready(server))
            .map(|runtime| runtime.sessions_revision)
    }

    pub(crate) fn send_session_request(
        &mut self,
        project: ProjectId,
        work: Work,
        cx: &mut Context<Self>,
    ) -> bool {
        let server = self
            .state
            .project_server(project)
            .unwrap_or_else(ServerId::local);
        self.send(server, work, cx)
    }

    pub(crate) fn open_existing_session(
        &mut self,
        project: ProjectId,
        session: &muxy_protocol::ProjectSession,
        cx: &mut Context<Self>,
    ) {
        let shown = self.state.project_server(project).is_some_and(|server| {
            self.state
                .session_references(server)
                .contains(&session.info.id)
        });
        if shown || session.attached {
            return;
        }
        if session.info.project != project {
            self.fail(
                tr!("Session belongs to a different project").to_string(),
                cx,
            );
            return;
        }
        if !matches!(
            session.status,
            muxy_protocol::SessionStatus::Live | muxy_protocol::SessionStatus::Starting
        ) {
            return;
        }
        let _ = self.open_session_tab(project, session.info.id, Opening::Selected, cx);
    }

    pub(crate) fn show_session(
        &mut self,
        args: &Args,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let server = ServerId::local();
        let session = string(args, "session")?
            .parse()
            .ok()
            .and_then(SessionId::new)
            .ok_or("invalid session ID")?;
        let project = string(args, "project")?;
        let loading = !self.ready(server)
            || self
                .servers
                .get(server)
                .is_none_or(|runtime| runtime.catalog.restore.is_some() || runtime.catalog.pending);
        if loading {
            return Err(api::NOT_READY.into());
        }
        let opening = if flag(args, "background") {
            Opening::Background
        } else {
            Opening::Selected
        };
        let shown = self
            .session_pane(server, session)
            .map(|(project, tab, pane)| (project.id, tab, pane));
        if let (Some((_, _, pane)), Opening::Background) = (shown, opening) {
            return Ok(pane.to_string().into());
        }
        let pane = if let Some((project, tab, pane)) = shown {
            self.navigating(cx, |model, cx| {
                model.select_project(project, cx);
                model.select_tab(tab, cx);
                model.focus_pane(pane, cx);
            });
            pane
        } else {
            let project = self
                .state
                .projects()
                .iter()
                .find(|candidate| {
                    candidate.server_id == server && candidate.id.to_string() == project
                })
                .map(|candidate| candidate.id)
                .ok_or(api::NOT_READY)?;
            self.open_session_tab(project, session, opening, cx)?
        };
        if opening == Opening::Selected {
            self.dismiss_overlay(cx);
            self.focus_owner.request_active_pane();
        }
        Ok(pane.to_string().into())
    }

    pub(super) fn open_session_tab(
        &mut self,
        project: ProjectId,
        session: SessionId,
        opening: Opening,
        cx: &mut Context<Self>,
    ) -> Result<PaneId, String> {
        if opening == Opening::Selected
            && let Some(server) = self.state.project_server(project)
        {
            self.reveal_server(server, cx);
        }
        let opened = self.transact(
            |state| {
                let pane = match opening {
                    Opening::Selected => {
                        state.open_terminal_tab(project)?;
                        state.window().active_pane.ok_or_else(|| {
                            AppError::InvalidState("new terminal has no pane".into())
                        })?
                    }
                    Opening::Background => state.open_background_terminal_tab(project)?,
                };
                state.set_pane_session(pane, Some(session))?;
                if opening == Opening::Selected {
                    state.reveal_current_project();
                }
                Ok::<_, AppError>(pane)
            },
            cx,
        );
        let pane = match opened {
            Ok(Some(pane)) => pane,
            Ok(None) => return Err("could not save tabs".into()),
            Err(error) => {
                let message = error.to_string();
                self.fail(message.clone(), cx);
                return Err(message);
            }
        };
        if opening == Opening::Selected {
            self.dismiss_overlay(cx);
        }
        self.sync_visible(cx);
        Ok(pane)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opening {
    Selected,
    Background,
}
