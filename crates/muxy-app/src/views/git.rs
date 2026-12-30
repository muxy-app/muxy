mod ai;
mod ai_provider;
mod confirmation;
mod form;
mod pr;
mod worktree_form;
pub(crate) use ai::AiConfirmation;
pub(crate) use ai_provider::AiProviderMenu;
pub(crate) use pr::PullRequestPopover;

use super::form::{bind, input};
use super::overlays::{Dismissal, Mark, Overlay, OverlayView, Placement};
use crate::l10n::{tr, tr_key, translate};
use crate::model::{AppModel, git::Repository};
use muxy_protocol::{
    GitAction, OperationId, ProjectId, ServerPath, WorktreeAction, WorktreeIntent,
};
use muxy_ui::picker::{
    DropdownWidth, Picker, PickerAction, PickerConfig, PickerEvent, PickerItem, PickerRow,
    PickerStatus,
};
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Entity, Focusable, IntoElement, Window,
};
use muxy_ui::text_input::TextInput;

fn end_git_interaction(model: &mut AppModel) -> Dismissal {
    model.git.interaction = model.git.interaction.wrapping_add(1);
    Dismissal::Close
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Branches,
    Changes,
}
impl Kind {
    pub(crate) fn action(self) -> GitAction {
        match self {
            Self::Branches => GitAction::Branches,
            Self::Changes => GitAction::Changes,
        }
    }
    fn search_placeholder(self) -> &'static str {
        match self {
            Self::Branches => tr_key!("Search branches…"),
            Self::Changes => tr_key!("Search changes…"),
        }
    }
}
pub(crate) struct GitPicker {
    _events: runtime::Subscription,
    pub(crate) project: ProjectId,
    pub(crate) kind: Kind,
    pub(crate) picker: Entity<Picker>,
    pub(crate) anchor: muxy_ui::popover::PopoverAnchor,
    selected: Vec<ServerPath>,
}
pub(crate) struct Form {
    project: ProjectId,
    worktree: bool,
    existing: bool,
    branch_anchor: muxy_ui::field::PickerAnchor,
    chooser: Option<(Entity<Picker>, runtime::Subscription)>,
    name: Entity<TextInput>,
    branch: Entity<TextInput>,
    existing_branch: Entity<TextInput>,
    template: Entity<TextInput>,
    location_mode: &'static str,
    hooks: Option<Vec<muxy_protocol::WorktreeHook>>,
    hooks_error: Option<String>,
    run_setup: bool,
    directory: Entity<TextInput>,
    base: Entity<TextInput>,
    _subscriptions: [runtime::Subscription; 6],
    error: Option<String>,
    suggested_branch: String,
}

impl OverlayView for GitPicker {
    fn render(
        &self,
        _: Option<Mark>,
        _: &AppModel,
        _: &Window,
        _: &mut Context<AppModel>,
    ) -> AnyElement {
        self.picker.clone().into_any_element()
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::StatusBar(self.anchor.clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        end_git_interaction(model)
    }
}

impl OverlayView for Form {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        form::render(self, model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::Modal
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        end_git_interaction(model)
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        crate::views::form::typed(
            &[&self.name, &self.branch, &self.template, &self.directory],
            cx,
        )
    }
}

impl AppModel {
    pub(crate) fn show_git_picker(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if let Some(project) = self.state.current_project_id() {
            self.open_git_picker(project, kind, cx);
        }
    }

    fn toggle_git_stage(&mut self, row: &str, cx: &mut Context<Self>) {
        let Some(Overlay::Git(picker)) = &self.overlay else {
            return;
        };
        if picker.kind != Kind::Changes || !self.session_listing_ready() {
            return;
        }
        let Some(file) = self
            .git
            .projects
            .get(&picker.project)
            .and_then(|repository| {
                repository
                    .files
                    .iter()
                    .find(|file| path_key(&file.path) == row)
            })
        else {
            return;
        };
        let action = if file.unstaged() || file.untracked() {
            "stage"
        } else {
            "unstage"
        };
        self.git_selection(row, Some(action), cx);
    }

    pub(crate) fn open_git_picker(
        &mut self,
        project: ProjectId,
        kind: Kind,
        cx: &mut Context<Self>,
    ) {
        if matches!(&self.overlay, Some(Overlay::Git(picker)) if picker.project == project && picker.kind == kind)
        {
            self.dismiss_overlay(cx);
            return;
        }
        self.git.interaction = self.git.interaction.wrapping_add(1);
        let anchor = match kind {
            Kind::Branches => self.git.branch_anchor.clone(),
            Kind::Changes => self.git.changes_anchor.clone(),
        };
        let width = match kind {
            Kind::Branches => 440.0,
            Kind::Changes => 400.0,
        };
        let (picker, events) = self.picker(
            PickerConfig {
                width: Some(width),
                ..PickerConfig::popover("git-picker", translate(kind.search_placeholder()))
            },
            |model, event, cx| match event {
                PickerEvent::QueryChanged { .. } => model.update_git_picker(cx),
                PickerEvent::Confirmed(selection) => {
                    model.git_selection(selection.id.as_ref(), None, cx);
                }
                PickerEvent::SecondaryConfirmed(selection) => {
                    model.toggle_git_stage(selection.id.as_ref(), cx);
                }
                PickerEvent::RowAction { row, action } => {
                    model.git_selection(row.as_ref(), Some(action.as_ref()), cx);
                }
                PickerEvent::FooterAction(action) => model.git_footer(action.as_ref(), cx),
                _ => (),
            },
            cx,
        );
        self.open_overlay(
            Overlay::Git(GitPicker {
                _events: events,
                project,
                kind,
                picker,
                anchor,
                selected: vec![],
            }),
            cx,
        );
        self.queue_git_refresh(project, vec![GitAction::Summary, kind.action()], cx);
        self.update_git_picker(cx);
        cx.notify();
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Render the Git picker contents together"
    )]
    pub(crate) fn update_git_picker(&self, cx: &mut Context<Self>) {
        let Some(Overlay::Git(picker)) = &self.overlay else {
            return;
        };
        let repository = self.git.projects.get(&picker.project);
        let query = picker.picker.read(cx).query().to_lowercase();
        let offline = !self.session_listing_ready();
        let mut items = Vec::new();
        if let Some(repository) = repository {
            match picker.kind {
                Kind::Branches => {
                    for branch in &repository.branches {
                        let mut row = PickerRow::new(branch.name.clone(), branch.name.clone());
                        row.current = branch.current;
                        row.trailing = branch.checked_out.then(|| tr!("Checked out"));
                        if !branch.checked_out {
                            row.actions.push(
                                PickerAction::new("delete", tr!("Delete…"))
                                    .destructive(true)
                                    .disabled(offline),
                            );
                        }
                        row.disabled = offline;
                        items.push(row);
                    }
                }
                Kind::Changes => {
                    for file in &repository.files {
                        let mut row = PickerRow::new(
                            path_key(&file.path),
                            String::from_utf8_lossy(&file.path.0).into_owned(),
                        );
                        row.selected = picker.selected.contains(&file.path);
                        row.detail = Some(if file.conflicted() {
                            tr!("Conflict")
                        } else if file.untracked() {
                            tr!("Untracked")
                        } else if file.staged() && file.unstaged() {
                            tr!("Staged and unstaged")
                        } else if file.staged() {
                            tr!("Staged")
                        } else {
                            tr!("Unstaged")
                        });
                        row.trailing = file
                            .added
                            .zip(file.removed)
                            .map(|(a, d)| format!("+{a} −{d}").into());
                        if !file.conflicted() && (file.unstaged() || file.untracked()) {
                            row.actions.push(
                                PickerAction::new("discard", tr!("Discard…"))
                                    .destructive(true)
                                    .disabled(offline),
                            );
                        }
                        if file.unstaged() || file.untracked() {
                            row.actions
                                .push(PickerAction::new("stage", tr!("Stage")).disabled(offline));
                        }
                        if file.staged() {
                            row.actions.push(
                                PickerAction::new("unstage", tr!("Unstage")).disabled(offline),
                            );
                        }
                        row.disabled = offline;
                        items.push(row);
                    }
                }
            }
        }
        let items = picker_items(items, &query, picker.kind == Kind::Changes);
        let mut actions = vec![PickerAction::new("refresh", tr!("Refresh")).disabled(offline)];
        match picker.kind {
            Kind::Branches => {
                actions.push(PickerAction::new("create", tr!("New Branch…")).disabled(offline));
            }
            Kind::Changes => {
                let selected = !picker.selected.is_empty();
                let idle = |action| {
                    offline
                        || repository.is_none_or(|repository| {
                            footer_paths(repository, &picker.selected, action).is_empty()
                        })
                };
                actions.push(
                    PickerAction::new(
                        "stage",
                        if selected {
                            tr!("Stage Selected")
                        } else {
                            tr!("Stage All")
                        },
                    )
                    .disabled(idle("stage")),
                );
                actions.push(
                    PickerAction::new(
                        "unstage",
                        if selected {
                            tr!("Unstage Selected")
                        } else {
                            tr!("Unstage All")
                        },
                    )
                    .disabled(idle("unstage")),
                );
            }
        }
        let status = if !self.session_listing_ready() {
            PickerStatus::Error(tr!("Reconnect to use Git"))
        } else if let Some(error) = repository.and_then(|r| r.load_error(&picker.kind.action())) {
            PickerStatus::Error(error.clone().into())
        } else if repository.is_none_or(|r| !r.has_loaded(&picker.kind.action()))
            && items.is_empty()
        {
            PickerStatus::Loading(tr!("Loading…"))
        } else if items.is_empty() {
            PickerStatus::Empty(match (picker.kind, repository) {
                (Kind::Branches, Some(repository)) if repository.branches.is_empty() => {
                    tr!("No branches")
                }
                (Kind::Changes, Some(repository)) if repository.files.is_empty() => {
                    tr!("No changes")
                }
                _ => tr!("No matches"),
            })
        } else {
            PickerStatus::Ready
        };
        picker.picker.update(cx, |view, cx| {
            view.set_items(items, cx);
            view.set_footer_actions(actions, cx);
            view.set_status(status, cx);
        });
    }

    fn git_selection(&mut self, row: &str, action: Option<&str>, cx: &mut Context<Self>) {
        let Some(Overlay::Git(picker)) = &mut self.overlay else {
            return;
        };
        let project = picker.project;
        let Some(repository) = self.git.projects.get(&project).filter(|r| !r.busy()) else {
            return;
        };
        let operation = match picker.kind {
            Kind::Branches => {
                let Some(branch) = repository.branches.iter().find(|branch| branch.name == row)
                else {
                    return;
                };
                if action == Some("delete") {
                    GitAction::DeleteBranch(branch.name.clone())
                } else if branch.current {
                    return;
                } else {
                    GitAction::SwitchBranch(branch.name.clone())
                }
            }
            Kind::Changes => {
                let Some(file) = repository
                    .files
                    .iter()
                    .find(|file| path_key(&file.path) == row)
                else {
                    return;
                };
                let paths = vec![file.path.clone()];
                match action {
                    Some("stage") => GitAction::Stage(paths),
                    Some("unstage") => GitAction::Unstage(paths),
                    Some("discard") => GitAction::Discard(paths),
                    _ => {
                        if picker.selected.contains(&file.path) {
                            picker.selected.retain(|p| *p != file.path);
                        } else {
                            picker.selected.push(file.path.clone());
                        }
                        self.update_git_picker(cx);
                        return;
                    }
                }
            }
        };
        match &operation {
            GitAction::DeleteBranch(branch) => {
                let title = tr!("Delete Branch “%@”?", branch).to_string();
                self.confirm_git_action(
                    project,
                    operation.clone(),
                    [
                        title,
                        tr!("Delete Branch").to_string(),
                        tr!("The branch is deleted for good. Commits not merged into another branch may become unreachable.").to_string(),
                    ],
                    cx,
                );
            }
            GitAction::Discard(paths) => {
                let file = String::from_utf8_lossy(&paths[0].0).into_owned();
                self.confirm_git_action(
                    project,
                    operation.clone(),
                    [
                        tr!("Discard Changes to “%@”?", &file).to_string(),
                        tr!("Discard Changes").to_string(),
                        tr!("Unstaged changes to the file are lost, and an untracked file is deleted. Staged changes stay.").to_string(),
                    ],
                    cx,
                );
            }
            _ => {
                self.git_request(project, operation, cx);
            }
        }
    }

    fn git_footer(&mut self, action: &str, cx: &mut Context<Self>) {
        let Some(Overlay::Git(picker)) = &self.overlay else {
            return;
        };
        let project = picker.project;
        if action == "refresh" {
            self.queue_git_refresh(project, vec![GitAction::Summary, picker.kind.action()], cx);
            return;
        }
        if action == "create" {
            self.open_git_form(project, false, cx);
            return;
        }
        let Some(repository) = self.git.projects.get(&project).filter(|r| !r.busy()) else {
            return;
        };
        let paths = footer_paths(repository, &picker.selected, action);
        if paths.is_empty() {
            return;
        }
        self.git_request(
            project,
            if action == "stage" {
                GitAction::Stage(paths)
            } else {
                GitAction::Unstage(paths)
            },
            cx,
        );
    }

    pub(crate) fn confirm_git_action(
        &mut self,
        project: ProjectId,
        mut action: GitAction,
        [title, label, message]: [String; 3],
        cx: &mut Context<Self>,
    ) -> crate::model::dialogs::DialogId {
        let has_hooks = matches!(&action, GitAction::Worktree(intent) if intent.options.as_ref().and_then(|options| options.hooks.as_ref()).is_some_and(|hooks| !hooks.is_empty()));
        let context = self.git.interaction;
        self.ask_dialog(
            self.window,
            async move |parent, cx| {
                confirmation::prompt(parent, [&title, &label, &message], has_hooks, cx).await
            },
            move |model, confirmed, cx| {
                if confirmed == Some(false)
                    && let GitAction::Worktree(intent) = &mut action
                    && let Some(options) = &mut intent.options
                {
                    options.hooks = None;
                }
                if confirmed.is_some()
                    && model.git.interaction == context
                    && model.state.project(project).is_some()
                {
                    let removes = crate::model::removes_worktree(&action);
                    if model.git_request(project, action, cx) && removes {
                        model.leave_worktree(project, cx);
                    }
                }
            },
            cx,
        )
    }

    pub(crate) fn not_a_repository(&self, project: ProjectId) -> bool {
        self.git
            .projects
            .get(&project)
            .is_some_and(Repository::not_a_repository)
    }

    #[allow(clippy::too_many_lines, reason = "Creates all of the form's inputs")]
    pub(crate) fn open_git_form(
        &mut self,
        project: ProjectId,
        worktree: bool,
        cx: &mut Context<Self>,
    ) {
        self.git.interaction = self.git.interaction.wrapping_add(1);
        if self.state.project(project).is_none() || (worktree && self.not_a_repository(project)) {
            return;
        }
        let default = self
            .git
            .projects
            .get(&project)
            .and_then(|r| {
                r.branches
                    .iter()
                    .find(|b| b.default)
                    .or_else(|| r.branches.iter().find(|b| b.current))
            })
            .map_or_else(|| "HEAD".into(), |b| b.name.clone());
        let location = self
            .settings
            .worktrees
            .projects
            .get(&project)
            .cloned()
            .unwrap_or_default();
        let location_mode = if !location.path_template.is_empty() {
            "template"
        } else if !location.parent_path.is_empty() {
            "folder"
        } else {
            "default"
        };
        let name = input(self, "git-name", tr_key!("Name"), cx, |input| {
            input.with_placeholder("feature-x")
        });
        let existing_branch = input(
            self,
            "git-existing",
            tr_key!("Branch"),
            cx,
            std::convert::identity,
        );
        let template = input(self, "git-template", tr_key!("Template"), cx, |input| {
            input
                .with_placeholder(muxy_app_core::settings::SUGGESTED_WORKTREE_TEMPLATE)
                .with_text(location.path_template)
        });
        let branch = input(self, "git-branch", tr_key!("Branch name"), cx, |input| {
            input.with_placeholder("feature-x")
        });
        let directory = input(self, "git-directory", tr_key!("Folder"), cx, |input| {
            input
                .with_placeholder("/path/to/worktrees")
                .with_text(location.parent_path)
        });
        let base = input(self, "git-base", tr_key!("Base branch"), cx, |input| {
            input.with_text(default)
        });
        let subscriptions = [
            &name,
            &branch,
            &existing_branch,
            &template,
            &directory,
            &base,
        ]
        .map(|field| {
            bind(
                field,
                Self::submit_git_form,
                |model, _, cx| model.git_form_changed(cx),
                cx,
            )
        });
        let focus = if worktree {
            name.focus_handle(cx)
        } else {
            branch.focus_handle(cx)
        };
        let _ = self
            .window
            .update(cx, |_, window, cx| focus.focus(window, cx));
        let form = Form {
            project,
            worktree,
            existing: false,
            branch_anchor: muxy_ui::field::PickerAnchor::new(cx),
            chooser: None,
            name,
            branch,
            existing_branch,
            template,
            location_mode,
            hooks: None,
            hooks_error: None,
            run_setup: false,
            directory,
            base,
            _subscriptions: subscriptions,
            error: None,
            suggested_branch: String::new(),
        };
        self.open_overlay(Overlay::GitForm(Box::new(form)), cx);
        if worktree {
            self.git_request(project, GitAction::Branches, cx);
            self.git_request(project, GitAction::WorktreeHooks { teardown: false }, cx);
        }
        cx.notify();
    }

    pub(crate) fn focus_git_form(&self, window: &mut Window, cx: &mut runtime::App) {
        if let Some(Overlay::GitForm(form)) = &self.overlay {
            let input = if form.worktree {
                &form.name
            } else {
                &form.branch
            };
            input.focus_handle(cx).focus(window, cx);
        }
    }

    fn set_worktree_branch_mode(&mut self, existing: bool, cx: &mut Context<Self>) {
        if let Some(Overlay::GitForm(form)) = &mut self.overlay {
            form.existing = existing;
            form.error = None;
            form.chooser = None;
        }
        cx.notify();
    }

    fn git_form_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(Overlay::GitForm(form)) = &mut self.overlay {
            form.error = None;
            if form.worktree {
                let name = form.name.read(cx).text().to_owned();
                if form.branch.read(cx).text() == form.suggested_branch
                    && name != form.suggested_branch
                {
                    form.branch
                        .update(cx, |input, cx| input.set_text(name.clone(), cx));
                }
                form.suggested_branch = name;
            }
        }
        cx.notify();
    }

    fn dismiss_worktree_branch(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::GitForm(form)) = &mut self.overlay else {
            return;
        };
        if form.chooser.take().is_none() {
            return;
        }
        let focus = form.branch_anchor.focus.clone();
        let handle = self.window;
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| focus.focus(window, cx));
        });
        cx.notify();
    }

    pub(crate) fn choose_worktree_branch(&mut self, base: bool, cx: &mut Context<Self>) {
        let Some(Overlay::GitForm(form)) = &self.overlay else {
            return;
        };
        if form.chooser.is_some() {
            self.dismiss_worktree_branch(cx);
            return;
        }
        let project = form.project;
        let chooser = cx.new(|cx| {
            Picker::new(
                PickerConfig::popover("worktree-branch", tr!("Search branches…")),
                self.theme.clone(),
                self.metrics,
                cx,
            )
            .with_dropdown_anchor(
                form.branch_anchor.bounds.clone(),
                DropdownWidth::MatchTrigger,
            )
        });
        let target = if base {
            form.base.clone()
        } else {
            form.existing_branch.clone()
        };
        let subscription = cx.subscribe(&chooser, move |model, chooser, event, cx| {
            match event {
                PickerEvent::Confirmed(selection) => {
                    target.update(cx, |input, cx| input.set_text(selection.id.clone(), cx));
                    model.dismiss_worktree_branch(cx);
                    model.git_form_changed(cx);
                }
                PickerEvent::Dismissed => model.dismiss_worktree_branch(cx),
                PickerEvent::QueryChanged { query, .. } => {
                    model.worktree_branch_choices(project, &chooser, query.as_ref(), base, cx);
                }
                _ => (),
            }
            cx.notify();
        });
        self.worktree_branch_choices(project, &chooser, "", base, cx);
        let focus = chooser.focus_handle(cx);
        let _ = self
            .window
            .update(cx, |_, window, cx| focus.focus(window, cx));
        if let Some(Overlay::GitForm(form)) = &mut self.overlay {
            form.chooser = Some((chooser, subscription));
        }
        cx.notify();
    }

    fn worktree_branch_choices(
        &self,
        project: ProjectId,
        chooser: &Entity<Picker>,
        query: &str,
        base: bool,
        cx: &mut Context<Self>,
    ) {
        let query = query.to_lowercase();
        let chosen = match &self.overlay {
            Some(Overlay::GitForm(form)) => {
                let target = if base {
                    &form.base
                } else {
                    &form.existing_branch
                };
                target.read(cx).text().to_owned()
            }
            _ => String::new(),
        };
        let items = self.git.projects.get(&project).map_or_default(|r| {
            r.branches
                .iter()
                .filter(|b| (base || !b.checked_out) && b.name.to_lowercase().contains(&query))
                .map(|b| {
                    let mut row = PickerRow::new(b.name.clone(), b.name.clone());
                    row.current = b.name == chosen;
                    PickerItem::Row(row)
                })
                .collect()
        });
        chooser.update(cx, |picker, cx| picker.set_items(items, cx));
    }

    pub(crate) fn update_worktree_default(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let Some(Overlay::GitForm(form)) = &self.overlay else {
            return;
        };
        if form.project != project {
            return;
        }
        if form.existing_branch.read(cx).text().is_empty()
            && let Some(branch) = self
                .git
                .projects
                .get(&project)
                .and_then(|r| r.branches.iter().find(|branch| !branch.checked_out))
        {
            form.existing_branch
                .update(cx, |input, cx| input.set_text(branch.name.clone(), cx));
        }
        if form.base.read(cx).text() == "HEAD"
            && let Some(branch) = self.git.projects.get(&project).and_then(|r| {
                r.branches
                    .iter()
                    .find(|b| b.default)
                    .or_else(|| r.branches.iter().find(|b| b.current))
            })
        {
            form.base
                .update(cx, |input, cx| input.set_text(branch.name.clone(), cx));
        }
        if let Some((chooser, _)) = &form.chooser {
            let query = chooser.read(cx).query().to_string();
            self.worktree_branch_choices(project, chooser, &query, !form.existing, cx);
        }
    }

    fn submit_git_form(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::GitForm(form)) = &self.overlay else {
            return;
        };
        if !self.session_listing_ready()
            || self
                .git
                .projects
                .get(&form.project)
                .is_some_and(Repository::busy)
        {
            return;
        }
        let branch = form.branch_input().read(cx).text().trim().to_owned();
        let directory = if form.worktree {
            self.worktree_directory(form, cx)
        } else {
            Ok(std::path::PathBuf::new())
        };
        let error = if branch.is_empty() {
            Some(tr!("Enter a branch name.").into())
        } else if form.worktree && form.name.read(cx).text().trim().is_empty() {
            Some(tr!("Enter a worktree name.").into())
        } else if let Err(error) = &directory {
            Some(error.clone())
        } else {
            None
        };
        if let Some(error) = error {
            if let Some(Overlay::GitForm(form)) = &mut self.overlay {
                form.error = Some(error);
            }
            cx.notify();
            return;
        }
        let project = form.project;
        if !form.worktree {
            self.git_request(project, GitAction::CreateBranch(branch), cx);
            return;
        }
        let Ok(directory) = directory else {
            return;
        };
        let base = form.base.read(cx).text().trim().to_owned();
        let intent = WorktreeIntent {
            options: Some(muxy_protocol::WorktreeOptions {
                name: Some(form.name.read(cx).text().trim().into()),
                hooks: form.run_setup.then(|| form.hooks.clone()).flatten(),
            }),
            operation: OperationId::new(),
            action: WorktreeAction::Create {
                project: ProjectId::new(),
                directory: ServerPath::from(directory),
                branch,
                base: (!form.existing).then_some(if base.is_empty() {
                    "HEAD".into()
                } else {
                    base
                }),
            },
        };
        let location = form.location(cx);
        self.create_worktree(project, intent, location, cx);
    }
}

fn picker_items(mut rows: Vec<PickerRow>, query: &str, group_by_status: bool) -> Vec<PickerItem> {
    rows.retain(|row| {
        format!(
            "{} {}",
            row.title,
            row.detail.as_ref().map_or("", |s| s.as_ref())
        )
        .to_lowercase()
        .contains(query)
    });
    if !group_by_status {
        return rows.into_iter().map(PickerItem::Row).collect();
    }
    rows.sort_by(|a, b| a.detail.cmp(&b.detail));
    let mut items = Vec::new();
    let mut section = None;
    for mut row in rows {
        let status = row.detail.take();
        if status != section {
            if let Some(label) = &status {
                items.push(PickerItem::section(label.clone()));
            }
            section = status;
        }
        items.push(PickerItem::Row(row));
    }
    items
}

fn footer_paths(repository: &Repository, selected: &[ServerPath], action: &str) -> Vec<ServerPath> {
    repository
        .files
        .iter()
        .filter(|file| selected.is_empty() || selected.contains(&file.path))
        .filter(|file| {
            if action == "stage" {
                file.unstaged() || file.untracked()
            } else {
                file.staged()
            }
        })
        .map(|file| file.path.clone())
        .collect()
}

fn path_key(path: &ServerPath) -> String {
    muxy_core::hex::encode(&path.0)
}
