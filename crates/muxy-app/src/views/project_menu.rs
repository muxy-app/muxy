use muxy_app_core::{AppState, Project, ProjectId, ProjectStatus, WorkspaceId};
use muxy_protocol::Feature;
use muxy_ui::dialog::{ConfirmationResponse, Parent, Question, ask};
use muxy_ui::runtime::{AsyncApp, Context};

use super::menu::{Command, Item, color_items};
use super::project_editor::Field;
use crate::l10n::{tr, tr_key, translate};
use crate::model::{AppModel, git::Repository};

pub(crate) fn items(
    state: &AppState,
    project: &Project,
    worktrees: Option<Vec<Item>>,
    focus: Item,
    change_folder: bool,
) -> Vec<Item> {
    let id = project.id;
    let removable = !state.server_requires_project(id);
    let folder = change_folder.then(|| {
        Item::action(
            tr!("Change Folder…"),
            Command::EditProject(id, Field::Directory),
        )
    });
    if project.status() != ProjectStatus::Available {
        return folder
            .into_iter()
            .chain(removable.then(|| {
                Item::action(tr!("Remove Project…"), Command::RemoveProject(id)).destructive()
            }))
            .collect();
    }
    let mut items = terminal_items(id);
    items.extend([
        focus.separated_if(true),
        Item::action(tr!("Rename…"), Command::EditProject(id, Field::Name)).separated_if(true),
        Item::submenu(tr!("Icon"), icon_items(project)),
        Item::submenu(
            tr!("Color"),
            color_items(Some(project.color.as_str()), |index| {
                Command::ProjectColor(id, index)
            }),
        ),
        Item::submenu(tr!("Workspaces"), workspace_items(state, id)),
    ]);
    if let Some(worktrees) = worktrees {
        items.push(Item::submenu(tr!("Worktrees"), worktrees).separated_if(true));
    }
    items.extend(path_items(project));
    items.extend(folder.map(|item| item.separated_if(true)));
    if removable {
        items.push(
            Item::action(tr!("Remove Project…"), Command::RemoveProject(id))
                .destructive()
                .separated_if(true),
        );
    }
    items
}

fn terminal_items(id: ProjectId) -> Vec<Item> {
    vec![
        Item::action(tr!("New Terminal Tab"), Command::NewProjectTab(id)),
        Item::action(tr!("Existing Terminals…"), Command::ExistingSessions(id)),
        Item::action(tr!("Apply Layout…"), Command::ProjectLayouts(id)),
    ]
}

fn path_items(project: &Project) -> Vec<Item> {
    let id = project.id;
    let local = project.server_id.is_local();
    let mut items = Vec::new();
    if local {
        items.push(
            Item::action(crate::opener::reveal_label(), Command::RevealPath(id)).separated_if(true),
        );
    }
    items.push(Item::action(tr!("Copy Path"), Command::CopyPath(id)).separated_if(!local));
    items
}

fn icon_items(project: &Project) -> Vec<Item> {
    let id = project.id;
    let mut items = vec![
        Item::action(tr!("Choose Icon…"), Command::EditProject(id, Field::Icon)),
        Item::action(tr!("Set Logo…"), Command::ProjectLogo(id)),
    ];
    if project.logo.is_some() {
        items.push(Item::action(
            tr!("Remove Logo"),
            Command::RemoveProjectLogo(id),
        ));
    }
    items
}

fn worktree_toggle_items(id: ProjectId, visible: bool) -> Vec<Item> {
    vec![
        Item::action(tr!("Show Worktrees"), Command::Worktrees(id)).checked_if(visible),
        Item::action(tr!("New Worktree…"), Command::NewWorktree(id)).separated_if(true),
    ]
}

pub(crate) fn workspace_items(state: &AppState, project: ProjectId) -> Vec<Item> {
    let mut items: Vec<_> = state
        .workspaces()
        .iter()
        .map(|workspace| {
            Item::action(
                workspace.name.clone(),
                Command::ToggleWorkspaceMember(workspace.id, project),
            )
            .checked_if(workspace.projects.contains(&project))
        })
        .collect();
    let create = Item::action(tr!("New Workspace…"), Command::NewWorkspace(Some(project)));
    items.push(create.separated_if(!items.is_empty()));
    items
}

pub(crate) fn worktree_items(
    project: &Project,
    primary: bool,
    visibility: Option<Item>,
    change_folder: bool,
) -> Vec<Item> {
    let id = project.id;
    let folder = (change_folder && !primary).then(|| {
        Item::action(
            tr!("Change Folder…"),
            Command::EditProject(id, Field::Directory),
        )
    });
    if project.status() != ProjectStatus::Available {
        return if primary {
            Vec::new()
        } else {
            folder
                .into_iter()
                .chain([Item::action(
                    tr!("Remove Worktree…"),
                    Command::RemoveProject(id),
                )])
                .collect()
        };
    }
    let mut items = terminal_items(id);
    if !primary {
        items.push(
            Item::action(
                tr!("Rename Worktree…"),
                Command::EditProject(id, Field::Name),
            )
            .separated_if(true),
        );
    }
    items.extend(path_items(project));
    items.extend(folder.map(|item| item.separated_if(true)));
    if !primary {
        let separate = visibility.is_none();
        items.extend(visibility.map(|item| item.separated_if(true)));
        items.push(
            Item::action(
                tr!("Remove Worktree and Files…"),
                Command::RemoveWorktree(id),
            )
            .destructive()
            .separated_if(separate),
        );
    }
    items
}

impl AppModel {
    pub(crate) fn tracks_worktrees(&self, project: ProjectId) -> bool {
        if self.state.server_requires_project(project) {
            return false;
        }
        self.state
            .projects()
            .iter()
            .any(|child| child.parent_id == Some(project))
            || !self
                .git
                .projects
                .get(&project)
                .is_some_and(Repository::not_a_repository)
    }

    pub(crate) fn project_menu(&self, project: &Project) -> Vec<Item> {
        if project.parent_id.is_some() {
            return self.worktree_menu(project, false);
        }
        let repository = self.tracks_worktrees(project.id);
        let focus = if self.appearance.sidebar_focus {
            Item::action(
                self.state.active_workspace().map_or_else(
                    || tr!("Show All Projects"),
                    |workspace| tr!("Show “%@”", &workspace.name),
                ),
                Command::FocusProject(None),
            )
        } else {
            Item::action(
                tr!("Focus Project"),
                Command::FocusProject(Some(project.id)),
            )
        };
        items(
            &self.state,
            project,
            repository.then(|| self.worktree_section_items(project)),
            focus,
            self.can_change_folder(project),
        )
    }

    fn worktree_section_items(&self, project: &Project) -> Vec<Item> {
        let mut items = worktree_toggle_items(project.id, self.worktrees_visible(project.id));
        if self.server_supports(project.server_id, Feature::HIDDEN_WORKTREES) {
            items.push(
                Item::action(
                    tr!("Hidden Worktrees…"),
                    Command::HiddenWorktrees(project.id),
                )
                .enabled(!self.hidden_worktrees(project.id).is_empty()),
            );
        }
        items
    }

    pub(crate) fn worktree_menu(&self, project: &Project, primary: bool) -> Vec<Item> {
        let visibility = self.offers_hiding(project).then(|| {
            let label = if project.hidden {
                tr!("Unhide Worktree")
            } else {
                tr!("Hide Worktree")
            };
            Item::action(label, Command::HideWorktree(project.id, !project.hidden))
                .enabled(self.can_change_hidden(project))
        });
        worktree_items(
            project,
            primary,
            visibility,
            self.can_change_folder(project),
        )
    }

    pub(crate) fn confirm_remove_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let Some(record) = self.state.project(project) else {
            return;
        };
        let gone = record.parent_id.is_some() && record.status() != ProjectStatus::Available;
        let message = if gone {
            tr!(
                "Remove “%@” from every client? Its folder is already gone. All of its terminal sessions will end, including those displayed in other clients, and their saved output will be discarded.",
                &record.name
            )
        } else {
            tr!(
                "Remove “%@” from every client? All of its terminal sessions will end, including those displayed in other clients, and their saved output will be discarded. The folder and its files will stay on disk.",
                &record.name
            )
        }
        .to_string();
        self.confirm(
            if gone {
                tr_key!("Remove Worktree?")
            } else {
                tr_key!("Remove Project?")
            },
            message,
            if gone {
                tr_key!("Remove Worktree")
            } else {
                tr_key!("Remove Project")
            },
            cx,
            move |model, cx| {
                if gone {
                    model.leave_worktree(project, cx);
                }
                model.remove_project_confirmed(project, cx);
            },
        );
    }

    pub(crate) fn delete_workspace(&mut self, workspace: WorkspaceId, cx: &mut Context<Self>) {
        self.dismiss_overlay(cx);
        self.edit_workspaces(|state| state.delete_workspace(workspace), cx);
    }

    pub(crate) fn confirm(
        &mut self,
        title: &'static str,
        message: String,
        action: &'static str,
        cx: &mut Context<Self>,
        confirmed: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        self.dismiss_overlay(cx);
        self.ask_dialog(
            self.window,
            async move |parent, cx| prompt(parent, title, message, action, cx).await,
            move |model, response, cx| {
                model.focus_owner.request_active_pane();
                match response {
                    Ok(ConfirmationResponse::Confirmed { .. }) => confirmed(model, cx),
                    Ok(ConfirmationResponse::Cancelled) => {}
                    Err(error) => {
                        model.fail(
                            tr!("Could not show confirmation: %@", error).to_string(),
                            cx,
                        );
                    }
                }
            },
            cx,
        );
    }
}

async fn prompt(
    parent: &Parent,
    title: &'static str,
    message: String,
    action: &'static str,
    cx: &mut AsyncApp,
) -> Result<ConfirmationResponse, String> {
    let question = Question::Confirm {
        title: &translate(title),
        message: &message,
        confirm: &translate(action),
        checkbox: None,
        role: muxy_ui::dialog::ConfirmRole::Destructive,
    };
    let answer = ask(parent, question, cx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(answer.map_or(ConfirmationResponse::Cancelled, |_| {
        ConfirmationResponse::Confirmed {
            dont_ask_again: false,
        }
    }))
}
