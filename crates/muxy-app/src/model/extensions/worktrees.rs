use muxy_app_core::extensions::api;
use muxy_client::Client;
use muxy_protocol::{ProjectId, ServerPath, WorktreeAction, WorktreeIntent};
use muxy_ui::runtime::Context;
use serde_json::{Value, json};

use super::{AppModel, Call};

pub(super) fn handles(verb: &str) -> bool {
    matches!(
        verb,
        "worktrees.refresh"
            | "worktrees.switch"
            | "worktrees.hide"
            | "worktrees.unhide"
            | "git.worktree.switch"
            | "git.worktree.add"
            | "git.worktree.remove"
            | "git.pr.checkoutWorktree"
    )
}

pub(super) async fn call(client: &Client, call: &Call, local: bool) -> Result<Value, String> {
    if matches!(call.verb.as_str(), "worktrees.hide" | "worktrees.unhide") {
        return client
            .set_worktree_hidden_async(call.project, call.verb == "worktrees.hide")
            .await
            .map(|_| Value::Null)
            .map_err(|error| error.to_string());
    }
    let catalog = client
        .catalog_async()
        .await
        .map_err(|error| error.to_string())?;
    let origin = catalog
        .projects
        .iter()
        .find(|p| p.id == call.project)
        .ok_or("project was not found")?;
    let root = origin.parent_id.unwrap_or(origin.id);
    if matches!(
        call.verb.as_str(),
        "worktrees.refresh" | "worktrees.switch" | "git.worktree.switch"
    ) {
        let directory = &catalog
            .projects
            .iter()
            .find(|p| p.id == root)
            .ok_or("project was not found")?
            .directory;
        let worktrees = crate::model::worktrees::list(client, root)
            .await
            .map_err(|error| error.to_string())?;
        crate::model::worktrees::register(client, root, directory, local, &worktrees)
            .await
            .map_err(|error| error.to_string())?;
        return Ok(json!({"count":worktrees.len()}));
    }
    let requested = api::text(&call.args, "path")?;
    let directory = resolve_path(
        requested,
        api::path_text(&origin.directory)?,
        api::path_text(&catalog.home_directory)?,
    )?;
    if call.verb == "git.worktree.remove" {
        let target = catalog
            .projects
            .iter()
            .find(|p| p.parent_id == Some(root) && p.directory == directory)
            .ok_or("worktree is not registered; refresh worktrees first")?;
        remove(
            client,
            target.id,
            call.args["force"].as_bool().unwrap_or(false),
        )
        .await?;
        return Ok(json!({"path":api::path_text(&directory)?,"dirRemoved":true}));
    }
    let action = if call.verb == "git.pr.checkoutWorktree" {
        WorktreeAction::CheckoutPullRequest {
            project: ProjectId::new(),
            directory,
            number: call.args["number"]
                .as_u64()
                .ok_or("invalid pull request number")?,
        }
    } else {
        WorktreeAction::Create {
            project: ProjectId::new(),
            directory,
            branch: api::text(&call.args, "branch")?.into(),
            base: call.args["createBranch"]
                .as_bool()
                .unwrap_or(false)
                .then(|| {
                    call.args["baseBranch"]
                        .as_str()
                        .filter(|base| !base.is_empty())
                        .unwrap_or("HEAD")
                        .to_owned()
                }),
        }
    };
    let project = client
        .git_add_worktree_async(root, new_worktree(action))
        .await
        .map_err(|error| error.to_string())?
        .project;
    if call.verb == "git.pr.checkoutWorktree" {
        let Some(summary) = client
            .git_summary_async(project.id)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Err("new worktree branch is unavailable".into());
        };
        Ok(json!({"branch":summary.branch}))
    } else {
        Ok(json!(api::path_text(&project.directory)?))
    }
}

fn new_worktree(action: WorktreeAction) -> WorktreeIntent {
    WorktreeIntent {
        options: None,
        operation: muxy_protocol::OperationId::new(),
        action,
    }
}

async fn remove(client: &Client, worktree: ProjectId, force: bool) -> Result<(), String> {
    let expected = client
        .git_inspect_removal_async(worktree)
        .await
        .map_err(|error| error.to_string())?;
    if expected.dirty && !force {
        return Err("worktree has uncommitted changes".into());
    }
    client
        .git_remove_worktree_async(worktree, expected, None)
        .await
        .map_err(|error| error.to_string())
}

fn resolve_path(path: &str, origin: &str, home: &str) -> Result<ServerPath, String> {
    let path = if let Some(suffix) = path.strip_prefix("~/") {
        std::path::Path::new(home).join(suffix)
    } else {
        std::path::Path::new(origin).join(path)
    };
    let path = path.to_str().ok_or("worktree path is not UTF-8")?;
    Ok(ServerPath::from(path))
}

impl AppModel {
    pub(super) fn extension_worktree(&self, call: &Call) -> Result<ProjectId, String> {
        let identifier = api::text(&call.args, "identifier")?;
        let origin = self
            .state
            .project(call.project)
            .ok_or("project was not found")?;
        let root = origin.root_id();
        self.state
            .projects()
            .iter()
            .filter(|p| p.id == root || p.parent_id == Some(root))
            .find(|p| {
                p.id.to_string() == identifier
                    || p.directory.to_str() == Some(identifier)
                    || p.name == identifier
                    || self
                        .git
                        .projects
                        .get(&p.id)
                        .and_then(|r| r.summary.as_ref())
                        .and_then(|s| s.branch.as_deref())
                        == Some(identifier)
            })
            .map(|p| p.id)
            .ok_or_else(|| "worktree was not found; refresh worktrees first".into())
    }

    pub(super) fn switch_extension_worktree(
        &mut self,
        call: &Call,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let target = self.extension_worktree(call)?;
        self.state
            .select_project(target)
            .map_err(|error| error.to_string())?;
        self.changed(cx);
        if self.webviews.modal.is_none() {
            self.focus_owner.request_active_pane();
        } else {
            self.focus_owner.settle();
        }
        Ok(Value::Null)
    }
}
