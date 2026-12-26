use std::fmt::Write as _;

use muxy_app_core::settings::WorktreeLocation;
use muxy_protocol::{
    GitAction, ProjectId, WorktreeHook, WorktreeIntent, WorktreeOptions, WorktreeRemoval,
};
use muxy_ui::accessibility;
use muxy_ui::controls::{self, Choice};
use muxy_ui::form::Form as FormLayout;
#[cfg(test)]
use muxy_ui::runtime::Focusable;
use muxy_ui::runtime::{self, AnyElement, App, Context, Entity, FluentBuilder, IntoElement};
use muxy_ui::task::then;
use muxy_ui::text_input::TextInput;
use muxy_ui::{Direction, Paint, Space, Stack, TextStyle};

use super::{AppModel, Form, Overlay};
use crate::l10n::tr;

impl Form {
    #[cfg(test)]
    pub(crate) fn target(&self) -> (ProjectId, bool) {
        (self.project, self.worktree)
    }

    #[cfg(test)]
    pub(crate) fn set_modes(&mut self, existing: bool, location_mode: &'static str) {
        self.existing = existing;
        self.location_mode = location_mode;
    }

    #[cfg(test)]
    pub(crate) fn focused_input(&self, window: &runtime::Window, cx: &App) -> Option<&'static str> {
        if let Some((chooser, _)) = &self.chooser
            && chooser.focus_handle(cx).contains_focused(window, cx)
        {
            return Some("chooser");
        }
        [
            ("name", &self.name),
            ("branch", &self.branch),
            ("template", &self.template),
            ("directory", &self.directory),
        ]
        .into_iter()
        .find(|(_, input)| input.focus_handle(cx).is_focused(window))
        .map(|(name, _)| name)
    }

    pub(super) fn branch_input(&self) -> &Entity<TextInput> {
        if self.worktree && self.existing {
            &self.existing_branch
        } else {
            &self.branch
        }
    }

    pub(super) fn location(&self, cx: &App) -> WorktreeLocation {
        WorktreeLocation {
            path_template: if self.location_mode == "template" {
                self.template.read(cx).text().trim().into()
            } else {
                String::new()
            },
            parent_path: if self.location_mode == "folder" {
                self.directory.read(cx).text().trim().into()
            } else {
                String::new()
            },
        }
    }
}

impl AppModel {
    pub(crate) fn worktree_directory(
        &self,
        form: &Form,
        cx: &App,
    ) -> Result<std::path::PathBuf, String> {
        let location = form.location(cx);
        if form.location_mode != "default" && location.is_default() {
            return Err(if form.location_mode == "template" {
                tr!("Path template is required.")
            } else {
                tr!("Folder is required.")
            }
            .into());
        }
        let project = self
            .state
            .project(form.project)
            .ok_or_else(|| tr!("Project is unavailable").to_string())?;
        self.settings
            .worktrees
            .directory(
                project,
                &location,
                form.name.read(cx).text().trim(),
                form.branch_input().read(cx).text().trim(),
                self.remote_home(project.server_id).as_deref(),
            )
            .map_err(|e| e.to_string())
    }

    pub(crate) fn receive_worktree_hooks(
        &mut self,
        project: ProjectId,
        result: Result<Vec<WorktreeHook>, String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(Overlay::GitForm(form)) = &mut self.overlay
            && form.project == project
        {
            form.run_setup = false;
            match result {
                Ok(hooks) => {
                    form.hooks = Some(hooks);
                    form.hooks_error = None;
                }
                Err(error) => {
                    form.hooks = None;
                    form.hooks_error = Some(error);
                }
            }
            cx.notify();
        }
    }

    pub(crate) fn confirm_worktree_removal(
        &mut self,
        project: ProjectId,
        expected: WorktreeRemoval,
        hooks: Result<Vec<WorktreeHook>, String>,
        cx: &mut Context<Self>,
    ) -> Option<crate::model::dialogs::DialogId> {
        let name = self.state.project(project)?.name.clone();
        let mut message = if expected.dirty {
            tr!("Remove worktree “%@” and permanently discard its uncommitted changes? Local processes will stop and its files will be deleted.", &name)
        } else {
            tr!("Remove worktree “%@” and delete its files? Local processes running from this worktree will stop.", &name)
        }
        .to_string();
        let hooks = match hooks {
            Ok(hooks) => {
                if !hooks.is_empty() {
                    let _ = write!(
                        message,
                        "\n\n{}\n",
                        tr!("Optional teardown commands (review before enabling):")
                    );
                    for hook in &hooks {
                        let _ = write!(
                            message,
                            "\n[{}] {}",
                            if hook.project {
                                tr!("Project")
                            } else {
                                tr!("Per-machine")
                            },
                            hook.command
                        );
                    }
                }
                Some(hooks)
            }
            Err(error) => {
                let _ = write!(
                    message,
                    "\n\n{}",
                    tr!(
                        "Teardown hooks could not be loaded: %@\nContinuing will remove without hooks.",
                        error
                    )
                );
                None
            }
        };
        Some(self.confirm_git_action(
            project,
            GitAction::Worktree(WorktreeIntent {
                operation: muxy_protocol::OperationId::new(),
                action: muxy_protocol::WorktreeAction::Remove { expected },
                options: Some(WorktreeOptions { name: None, hooks }),
            }),
            [
                tr!("Remove Worktree “%@”?", &name).to_string(),
                tr!("Remove Worktree").to_string(),
                message,
            ],
            cx,
        ))
    }

    fn choose_worktree_folder(&mut self, cx: &mut Context<Self>) {
        let context = self.git.interaction;
        let result = cx.prompt_for_paths(runtime::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr!("Choose Folder")),
        });
        then(cx, result, move |model, result, cx| {
            if model.git.interaction != context {
                return;
            }
            if let Some(Overlay::GitForm(form)) = &mut model.overlay {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            form.location_mode = "folder";
                            form.directory.update(cx, |input, cx| {
                                input.set_text(path.to_string_lossy().into_owned(), cx);
                            });
                        }
                    }
                    Ok(Ok(None)) => (),
                    Ok(Err(error)) => form.error = Some(error.to_string()),
                    Err(error) => form.error = Some(error.to_string()),
                }
            }
            cx.notify();
        })
        .detach();
    }
}

fn location_hint(form: &Form) -> Option<runtime::SharedString> {
    match form.location_mode {
        "template" => Some(tr!(
            "Templates must include {branch}. Relative paths start from the project folder."
        )),
        "folder" => Some(tr!("Relative paths start from the project folder.")),
        _ => None,
    }
}

pub(super) fn location(
    form: &Form,
    directory: Result<std::path::PathBuf, String>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let mut content = Stack::new(style)
        .direction(Direction::Column)
        .gap(Space::S3)
        .child(controls::segmented(
            style,
            controls::ControlSize::Small,
            "worktree-location",
            &tr!("Location"),
            &[
                Choice::new("default", tr!("Default")),
                Choice::new("template", tr!("Template")),
                Choice::new("folder", tr!("Folder")),
            ],
            form.location_mode,
            cx.listener(|model, value: &runtime::SharedString, _, cx| {
                if let Some(Overlay::GitForm(form)) = &mut model.overlay {
                    form.location_mode = match value.as_ref() {
                        "template" => "template",
                        "folder" => "folder",
                        _ => "default",
                    };
                    form.error = None;
                }
                cx.notify();
            }),
        ));
    match form.location_mode {
        "template" => {
            content = content.child(controls::text_field(
                style,
                "git-template",
                &form.template,
                None,
            ));
        }
        "folder" => {
            content = content
                .child(controls::text_field(
                    style,
                    "git-directory",
                    &form.directory,
                    None,
                ))
                .when(model.project_is_local(form.project), |content| {
                    content.child(
                        controls::Button::new(
                            style,
                            "settings-button-worktree-choose-folder",
                            &tr!("Choose Folder…"),
                        )
                        .on_activate(
                            cx.listener(|model, _, _, cx| model.choose_worktree_folder(cx)),
                        ),
                    )
                });
        }
        _ => {
            let default = &model.settings.worktrees.default_location;
            let description = if !default.path_template.is_empty() {
                Some(tr!("Global template: %@", &default.path_template))
            } else if !default.parent_path.is_empty() {
                Some(tr!("Global folder: %@", &default.parent_path))
            } else {
                None
            };
            content = content.children(description.map(|description| {
                Stack::block(style)
                    .text_style(TextStyle::FOOTNOTE)
                    .child(accessibility::label("git-location-default", description))
            }));
        }
    }
    let preview = match directory {
        Ok(path) => Stack::block(style)
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(Paint::FgMuted)
            .child(accessibility::label(
                "git-location-preview",
                path.to_string_lossy().into_owned(),
            ))
            .into_any_element(),
        Err(error) => FormLayout::new(style)
            .message("git-location-error", error, model.theme.danger, true)
            .into_any_element(),
    };
    content = content
        .child(preview)
        .children(location_hint(form).map(|hint| {
            Stack::block(style)
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(accessibility::label("git-location-hint", hint))
        }));
    FormLayout::new(style)
        .labeled(&tr!("Location"), content.into_any_element())
        .into_any_element()
}

pub(super) fn hooks(form: &Form, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let style = &model.style();
    let mut content = Stack::new(style)
        .direction(Direction::Column)
        .gap(Space::S3)
        .text_style(TextStyle::FOOTNOTE);
    if let Some(error) = &form.hooks_error {
        let error = tr!(
            "Setup hooks unavailable: %@. You can create without hooks.",
            error
        );
        content = content.child(FormLayout::new(style).message(
            "git-hooks-error",
            error,
            model.theme.danger,
            true,
        ));
    } else if let Some(hooks) = &form.hooks {
        if hooks.is_empty() {
            content = content.child(accessibility::label(
                "git-hooks-none",
                tr!("Optional setup commands: add setup to .muxy/worktree.json in the project or $XDG_CONFIG_HOME/muxy/worktree.json (defaults to ~/.config/muxy/worktree.json)."),
            ));
        } else {
            content = content.child(accessibility::label(
                "git-hooks-intro",
                tr!(
                    "Commands run in the new worktree. Review project commands before enabling them."
                ),
            ));
            for (index, hook) in hooks.iter().enumerate() {
                content = content.child(accessibility::label(
                    ("git-hook", index),
                    format!(
                        "[{}] {}",
                        if hook.project {
                            tr!("Project")
                        } else {
                            tr!("Per-machine")
                        },
                        hook.command
                    ),
                ));
            }
            content = content.child(
                Stack::new(style)
                    .gap(Space::S3)
                    .child(
                        controls::Switch::new(
                            style,
                            "settings-toggle-worktree-setup",
                            &tr!("Run these commands after creating the worktree"),
                            form.run_setup,
                        )
                        .on_activate(cx.listener(|model, _, _, cx| {
                            if let Some(Overlay::GitForm(form)) = &mut model.overlay {
                                form.run_setup = !form.run_setup;
                            }
                            cx.notify();
                        })),
                    )
                    .child(tr!("Run these commands after creating the worktree")),
            );
        }
    } else {
        content = content.child(accessibility::label(
            "git-hooks-loading",
            tr!("Loading setup commands…"),
        ));
    }
    FormLayout::new(style)
        .labeled(&tr!("Setup commands"), content.into_any_element())
        .into_any_element()
}
