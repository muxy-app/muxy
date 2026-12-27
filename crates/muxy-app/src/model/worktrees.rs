use std::path::{Path, PathBuf};

use muxy_app_core::settings::WorktreeLocation;
use muxy_app_core::{Project, ProjectKind, ProjectStatus, ServerId};
use muxy_client::{Client, ClientError};
use muxy_protocol::{
    Feature, GitAction, GitRequest, GitWorktree, OperationId, ProjectId, ServerPath,
    WorktreeAction, WorktreeIntent,
};
use muxy_ui::runtime::Context;
use muxy_ui::task::{after, then};

use super::{AppModel, Work, git::Repository};
use crate::l10n::tr;

pub(super) const TAB_REPORT_RETRY: std::time::Duration = std::time::Duration::from_secs(10);

pub(crate) struct Creation {
    pub(crate) parent: ProjectId,
    pub(crate) name: String,
    operation: OperationId,
    location: WorktreeLocation,
    from: ProjectId,
    reveal: bool,
}

pub(crate) fn removes_worktree(action: &GitAction) -> bool {
    matches!(
        action,
        GitAction::Worktree(WorktreeIntent {
            action: WorktreeAction::Remove { .. },
            ..
        })
    )
}

pub(super) async fn list(
    client: &Client,
    root: ProjectId,
) -> Result<Vec<GitWorktree>, ClientError> {
    client.git_worktrees_async(root).await
}

pub(super) async fn register(
    client: &Client,
    root: ProjectId,
    directory: &ServerPath,
    local: bool,
    worktrees: &[GitWorktree],
) -> Result<(), ClientError> {
    let own = resolved(directory, local);
    let mut failures = Vec::new();
    for worktree in worktrees
        .iter()
        .filter(|worktree| listed(worktree, &own, local) && worktree.registered.is_none())
    {
        let intent = WorktreeIntent {
            options: None,
            operation: OperationId::new(),
            action: WorktreeAction::Register {
                project: ProjectId::new(),
                directory: worktree.directory.clone(),
            },
        };
        if let Err(error) = client.git_add_worktree_async(root, intent).await {
            failures.push((&worktree.directory, error));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    let current = list(client, root).await?;
    failures
        .into_iter()
        .find(|(directory, _)| {
            current
                .iter()
                .any(|worktree| worktree.directory == **directory && worktree.registered.is_none())
        })
        .map_or(Ok(()), |(_, error)| Err(error))
}

pub(super) fn listed(worktree: &GitWorktree, own: &Path, local: bool) -> bool {
    !worktree.primary
        && !worktree.bare
        && !worktree.prunable
        && resolved(&worktree.directory, local) != own
}

pub(super) fn resolved(directory: &ServerPath, local: bool) -> PathBuf {
    let path = directory.as_path().to_path_buf();
    if !local {
        return path;
    }
    muxy_core::files::canonicalize(&path).unwrap_or(path)
}

async fn has_worktrees(
    client: &Client,
    root: ProjectId,
    directory: &ServerPath,
    local: bool,
) -> Result<bool, ClientError> {
    let own = resolved(directory, local);
    Ok(list(client, root)
        .await?
        .iter()
        .any(|worktree| listed(worktree, &own, local) || worktree.locked))
}

impl AppModel {
    pub(crate) fn create_worktree(
        &mut self,
        parent: ProjectId,
        intent: WorktreeIntent,
        location: WorktreeLocation,
        cx: &mut Context<Self>,
    ) {
        let WorktreeAction::Create { branch, .. } = &intent.action else {
            return;
        };
        let name = intent
            .options
            .as_ref()
            .and_then(|options| options.name.clone())
            .unwrap_or_else(|| branch.clone());
        let operation = intent.operation;
        if !self.git_request(parent, GitAction::Worktree(intent), cx) {
            return;
        }
        self.dismiss_overlay(cx);
        self.git.creations.push(Creation {
            parent,
            name,
            operation,
            location,
            from: self.state.current_project_id().unwrap_or(parent),
            reveal: self.appearance.worktrees_off.contains(&parent),
        });
    }

    pub(super) fn take_creation(&mut self, request: &GitRequest) -> Option<Creation> {
        let GitAction::Worktree(intent) = &request.action else {
            return None;
        };
        let index = self
            .git
            .creations
            .iter()
            .position(|creation| creation.operation == intent.operation)?;
        Some(self.git.creations.remove(index))
    }

    pub(super) fn worktree_created(
        &mut self,
        creation: Creation,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) {
        self.save_worktree_preference(creation.parent, creation.location, cx);
        self.git.unchecked_worktrees.remove(&creation.parent);
        if creation.reveal && self.appearance.worktrees_off.remove(&creation.parent) {
            self.save_appearance(cx);
        }
        if self.state.current_project_id() == Some(creation.from) {
            let server = self.project_server_or_local(creation.parent);
            self.git.select_after_catalog = Some((server, project, self.git.interaction));
        }
    }

    pub(crate) fn worktree_creations(&self, parent: ProjectId) -> impl Iterator<Item = &Creation> {
        self.git
            .creations
            .iter()
            .filter(move |creation| creation.parent == parent)
    }

    pub(crate) fn worktree_removing(&self, project: ProjectId) -> bool {
        self.git
            .projects
            .get(&project)
            .and_then(Repository::mutation)
            .is_some_and(removes_worktree)
    }

    pub(crate) fn start_worktree_removal(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let available = self
            .state
            .project(project)
            .is_some_and(|project| project.status() == ProjectStatus::Available);
        if available {
            self.git_request(project, GitAction::InspectRemoval, cx);
        } else {
            self.confirm_remove_project(project, cx);
        }
    }

    pub(crate) fn hidden_worktrees(&self, parent: ProjectId) -> Vec<&Project> {
        let mut worktrees = self.worktree_children(parent);
        worktrees.retain(|project| project.hidden);
        worktrees
    }

    pub(crate) fn offers_hiding(&self, project: &Project) -> bool {
        project.kind == Some(ProjectKind::Worktree)
            && self.server_supports(project.server_id, Feature::HIDDEN_WORKTREES)
    }

    pub(crate) fn can_change_hidden(&self, project: &Project) -> bool {
        self.offers_hiding(project)
            && self.ready(project.server_id)
            && !self.worktree_removing(project.id)
    }

    pub(crate) fn hideable_worktree(&self) -> Option<ProjectId> {
        self.state
            .current_project()
            .filter(|project| !project.hidden && self.can_change_hidden(project))
            .map(|project| project.id)
    }

    pub(crate) fn set_worktree_hidden(
        &mut self,
        project: ProjectId,
        hidden: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(record) = self.state.project(project)
            && self.can_change_hidden(record)
        {
            let server = record.server_id;
            self.send(server, Work::HideWorktree { project, hidden }, cx);
        }
    }

    pub(super) fn receive_worktree_hidden(
        &mut self,
        server: ServerId,
        project: ProjectId,
        hidden: bool,
        result: Result<u64, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let revision = match result {
            Ok(revision) => revision,
            Err(error) => {
                let message = match error {
                    ClientError::Server(reply) => reply.message,
                    error => error.to_string(),
                };
                self.fail(self.server_message(server, &message), cx);
                return;
            }
        };
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.catalog.dirty = runtime.catalog.dirty.max(revision);
        }
        self.refresh_catalog(server, cx);
        let Some(name) = self
            .state
            .project(project)
            .filter(|_| hidden)
            .map(|project| project.name.clone())
        else {
            return;
        };
        self.leave_worktree(project, cx);
        self.show_toast(
            tr!("“%@” is hidden", &name).to_string(),
            Some(
                tr!(
                    "Any terminals in it keep running. Find it under Worktrees → Hidden Worktrees… in the project’s menu."
                )
                .to_string(),
            ),
            cx,
        );
    }

    pub(crate) fn leave_worktree(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if self.state.current_project_id() != Some(project) {
            return;
        }
        if let Some(parent) = self
            .state
            .project(project)
            .and_then(|record| record.parent_id)
        {
            self.select_project(parent, cx);
        }
    }

    pub(crate) fn save_worktree_preference(
        &mut self,
        project: ProjectId,
        location: WorktreeLocation,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings.clone();
        if location.is_default() {
            settings.worktrees.projects.remove(&project);
        } else {
            settings.worktrees.projects.insert(project, location);
        }
        match settings.save_worktrees(&self.path.with_file_name("settings.toml")) {
            Ok(()) => self.settings.worktrees = settings.worktrees,
            Err(error) => self.fail(
                tr!(
                    "Worktree created, but its location preference could not be saved: %@",
                    error.to_string()
                )
                .to_string(),
                cx,
            ),
        }
    }

    pub(super) fn hide_new_project_worktrees(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) {
        self.git.unchecked_worktrees.insert(project);
        self.appearance.worktrees_off.insert(project);
        self.save_appearance(cx);
    }

    pub(super) fn check_new_project_worktrees(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let unchecked: Vec<_> = self
            .git
            .unchecked_worktrees
            .iter()
            .filter_map(|id| self.state.project(*id))
            .filter(|project| {
                project.server_id == server
                    && project.status() == ProjectStatus::Available
                    && !self.state.project_creation_pending(project.id)
            })
            .map(|project| (project.id, ServerPath::from(&project.directory)))
            .collect();
        for (project, directory) in unchecked {
            let (sender, receiver) = async_channel::bounded(1);
            if !self.send(server, Work::ExtensionClient(sender), cx) {
                return;
            }
            let task = cx.background_executor().spawn(async move {
                match receiver.recv().await {
                    Ok(Some(client)) => {
                        has_worktrees(&client, project, &directory, server.is_local()).await
                    }
                    _ => Err(ClientError::Disconnected),
                }
            });
            then(cx, task, move |model, found, cx| {
                model.new_project_worktrees_checked(project, &found, cx);
            })
            .detach();
        }
    }

    pub(super) fn new_project_worktrees_checked(
        &mut self,
        project: ProjectId,
        found: &Result<bool, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let found = match found {
            Ok(found) => *found,
            Err(ClientError::Server(_)) => false,
            Err(_) => return,
        };
        if self.git.unchecked_worktrees.remove(&project) && found {
            self.appearance.worktrees_off.remove(&project);
            self.save_appearance(cx);
            cx.notify();
        }
    }

    pub(super) fn worktree_tabs_rejected(
        server: ServerId,
        error: &ClientError,
        cx: &mut Context<Self>,
    ) {
        crate::diagnostics::event(
            "worktrees.tabs",
            format_args!("server={server:?} error={error}"),
        );
        after(cx, TAB_REPORT_RETRY, move |model, cx| {
            if let Some(runtime) = model.servers.get_mut(server) {
                runtime.worktree_tabs = None;
            }
            model.report_worktree_tabs(cx);
        })
        .detach();
    }

    pub(super) fn report_worktree_tabs(&mut self, cx: &mut Context<Self>) {
        for server in self.servers.ids() {
            if !self.ready(server) || !self.server_supports(server, Feature::WORKTREE_SYNC) {
                continue;
            }
            let worktrees = self.state.worktrees_with_tabs(server);
            if self
                .servers
                .get(server)
                .is_none_or(|runtime| runtime.worktree_tabs.as_ref() == Some(&worktrees))
            {
                continue;
            }
            let known = self.state.app_identity(server);
            let app = known.unwrap_or_else(|| self.state.create_app_identity(server));
            if known.is_none() {
                self.save(cx);
            }
            let work = Work::WorktreeTabs {
                app,
                worktrees: worktrees.clone(),
            };
            if self.send(server, work, cx)
                && let Some(runtime) = self.servers.get_mut(server)
            {
                runtime.worktree_tabs = Some(worktrees);
            }
        }
    }
}
