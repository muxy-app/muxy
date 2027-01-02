pub(crate) mod icons;
pub(crate) mod logo;

use super::form;
use crate::l10n::{tr, tr_key, translate};
use muxy_app_core::{ProjectId, ProjectStatus, TabId, WorkspaceId};
use muxy_ui::controls;
use muxy_ui::form::Form;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, Context, Entity, FluentBuilder, Focusable, IntoElement, Pixels, Point,
    Window, px, size,
};
use muxy_ui::text_input::TextInput;

use super::overlays::{Mark, Overlay, OverlayView, clamp};
use super::server_menu::Servers;
use crate::model::AppModel;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Field {
    Name,
    Icon,
    Directory,
}

#[derive(Clone, Copy)]
enum Target {
    Project(ProjectId),
    ProjectFolder(ProjectId),
    Tab(TabId),
    Workspace(WorkspaceId),
    NewWorkspace(Option<ProjectId>),
    NewServerGroup(Servers),
    ServerGroup(usize),
}

pub(crate) struct Editor {
    _events: runtime::Subscription,
    target: Target,
    input: Entity<TextInput>,
    position: Point<Pixels>,
    request: Option<u64>,
    pub(crate) error: Option<String>,
}

impl AppModel {
    pub(crate) fn editor_position(&self, window: &Window) -> Point<Pixels> {
        let size = window.viewport_size();
        runtime::point(
            size.width / 2.0 - self.metrics.scaled(120.0),
            size.height / 3.0,
        )
    }

    pub(crate) fn open_project_editor(
        &mut self,
        id: ProjectId,
        field: Field,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(field, Field::Directory) {
            let Some(project) = self
                .state
                .project(id)
                .filter(|project| self.can_change_folder(project))
            else {
                return;
            };
            let text = project.directory.display().to_string();
            self.open_metadata_editor(Target::ProjectFolder(id), text, position, window, cx);
            return;
        }
        let Some(project) = self
            .state
            .project(id)
            .filter(|project| project.status() == ProjectStatus::Available)
        else {
            return;
        };
        if matches!(field, Field::Icon) {
            self.open_project_icons(id, position, window, cx);
            return;
        }
        let text = project.name.clone();
        self.open_metadata_editor(Target::Project(id), text, position, window, cx);
    }

    pub(crate) fn open_tab_editor(
        &mut self,
        id: TabId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tab(id) else {
            return;
        };
        let text = tab.title(self.state.shown_pane(tab)).to_owned();
        self.open_metadata_editor(Target::Tab(id), text, position, window, cx);
    }

    pub(crate) fn open_workspace_editor(
        &mut self,
        id: WorkspaceId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(workspace) = self.state.workspace(id) {
            let text = workspace.name.clone();
            self.open_metadata_editor(Target::Workspace(id), text, position, window, cx);
        }
    }

    pub(crate) fn open_new_workspace_editor(
        &mut self,
        project: Option<ProjectId>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = Target::NewWorkspace(project);
        self.open_metadata_editor(target, String::new(), position, window, cx);
    }

    pub(crate) fn open_server_group_editor(
        &mut self,
        servers: Servers,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = Target::NewServerGroup(servers);
        self.open_metadata_editor(target, String::new(), position, window, cx);
    }

    pub(crate) fn open_group_rename_editor(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(group) = self.settings.server_groups().get(index) {
            let text = (*group).to_owned();
            self.open_metadata_editor(Target::ServerGroup(index), text, position, window, cx);
        }
    }

    fn open_metadata_editor(
        &mut self,
        target: Target,
        text: String,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = form::small_input(self, "project-editor", title(target), cx, |input| {
            input.with_text(text)
        });
        input.update(cx, TextInput::select_all_text);
        input.focus_handle(cx).focus(window, cx);
        let events = form::bind(
            &input,
            Self::submit_project_editor,
            |model, _, cx| {
                if let Some(Overlay::ProjectEditor(editor)) = &mut model.overlay {
                    editor.error = None;
                }
                cx.notify();
            },
            cx,
        );
        self.open_overlay(
            Overlay::ProjectEditor(Editor {
                _events: events,
                target,
                input,
                position,
                request: None,
                error: None,
            }),
            cx,
        );
        cx.notify();
    }

    fn submit_project_editor(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::ProjectEditor(editor)) = &self.overlay else {
            return;
        };
        let target = editor.target;
        let typed = editor.input.read(cx).text().to_owned();
        let text = typed.trim().to_owned();
        let earlier = self.earlier_errors();
        let saved = match target {
            Target::ProjectFolder(id) => {
                let sent = self.change_project_folder(id, &typed, cx);
                if let Some(Overlay::ProjectEditor(editor)) = &mut self.overlay {
                    match sent {
                        Ok(token) => {
                            editor.request = Some(token);
                            editor.error = None;
                        }
                        Err(message) => editor.error = Some(message),
                    }
                }
                cx.notify();
                return;
            }
            Target::Tab(id) => self.edit_tab(|state| state.set_tab_title(id, Some(text)), cx),
            Target::Project(id) => self.edit_project(|state| state.rename_project(id, &text), cx),
            Target::Workspace(id) => {
                self.edit_workspaces(|state| state.rename_workspace(id, &text), cx)
            }
            Target::NewWorkspace(project) => {
                let created = self.create_workspace(&text, project, cx);
                if project.is_none() && created.is_some() {
                    self.select_workspace(created, cx);
                }
                created.is_some()
            }
            Target::NewServerGroup(servers) => self.name_server_group(servers, &text, cx),
            Target::ServerGroup(index) => {
                self.name_server_group(Servers::Group(Some(index)), &text, cx)
            }
        };
        if saved {
            self.dismiss_overlay(cx);
        } else {
            let raised = self.take_error_raised_since(&earlier);
            if let Some(Overlay::ProjectEditor(editor)) = &mut self.overlay {
                editor.error = raised;
            }
        }
        cx.notify();
    }
}

impl AppModel {
    pub(crate) fn finish_folder_editor(
        &mut self,
        token: u64,
        error: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Overlay::ProjectEditor(editor)) = &mut self.overlay else {
            return false;
        };
        if !matches!(editor.target, Target::ProjectFolder(_)) || editor.request != Some(token) {
            return false;
        }
        match error {
            Some(message) => {
                editor.error = Some(message.to_owned());
                cx.notify();
            }
            None => self.dismiss_overlay(cx),
        }
        true
    }
}

impl OverlayView for Editor {
    fn render(
        &self,
        mark: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(self, mark, model, window, cx)
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        form::typed(&[&self.input], cx)
    }
}

fn title(target: Target) -> &'static str {
    match target {
        Target::Tab(_) => tr_key!("Rename Tab"),
        Target::Project(_) => tr_key!("Rename Project"),
        Target::ProjectFolder(_) => tr_key!("Change Project Folder"),
        Target::Workspace(_) => tr_key!("Rename Workspace"),
        Target::NewWorkspace(_) => tr_key!("New Workspace"),
        Target::NewServerGroup(_) => tr_key!("New Group"),
        Target::ServerGroup(_) => tr_key!("Rename Group"),
    }
}

fn render(
    editor: &Editor,
    mark: Option<Mark>,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let style = &model.style();
    let heading = translate(title(editor.target));
    let origin = clamp(
        editor.position,
        size(m.scaled(320.0), m.scaled(220.0)),
        window.viewport_size(),
    );
    Popover::new(style)
        .surface()
        .id("project-editor")
        .role(runtime::Role::Dialog)
        .accessibility_id("project-editor")
        .label(heading.clone())
        .contain_focus(&model.overlay_focus)
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .width(
            m.scaled(320.0)
                .min((window.viewport_size().width - px(16.0)).max(px(0.0))),
        )
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when_some(mark, |card, mark| mark.cut(card, model))
        .child(Popover::new(style).title().child(heading))
        .child(
            Popover::new(style)
                .body()
                .child(
                    controls::TextField::new(style, "project-editor", &editor.input)
                        .size(controls::ControlSize::Small)
                        .invalid(editor.error.is_some()),
                )
                .children(editor.error.as_ref().map(|error| {
                    Form::new(style).message(
                        "project-editor-error",
                        error.clone(),
                        theme.danger,
                        true,
                    )
                })),
        )
        .child(
            Popover::new(style)
                .footer()
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-project-editor-cancel",
                        &tr!("Cancel"),
                    )
                    .size(controls::ControlSize::Small)
                    .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx))),
                )
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-save-project-editor",
                        &if matches!(
                            editor.target,
                            Target::NewWorkspace(_) | Target::NewServerGroup(_)
                        ) {
                            tr!("Create")
                        } else {
                            tr!("Save")
                        },
                    )
                    .size(controls::ControlSize::Small)
                    .kind(controls::ButtonKind::Primary)
                    .on_activate(cx.listener(|model, _, _, cx| model.submit_project_editor(cx))),
                ),
        )
        .into_any_element()
}
