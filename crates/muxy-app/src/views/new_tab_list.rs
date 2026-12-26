use std::collections::HashMap;

use muxy_app_core::{Project, ProjectId, ProjectStatus};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::picker::{
    Picker, PickerAction, PickerConfig, PickerDrawing, PickerEvent, PickerFooterStyle, PickerItem,
    PickerLeading, PickerRow, PickerStatus,
};
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Focusable, IntoElement, MouseButton, Window,
};
use muxy_ui::{Length, Measure, Sides, Stack, tabs};

use super::overlays::{Mark, Overlay, OverlayView, Placement};
use super::sidebar::project_tile;
use crate::l10n::tr;
use crate::model::AppModel;

const BUTTON: &str = "new-tab-in";
const ID: &str = "new-tab-list";
const ADD_PROJECT: &str = "add-project";
const WIDTH: f32 = 340.0;
const HEIGHT: f32 = 440.0;

pub(crate) struct NewTabList {
    _events: runtime::Subscription,
    pub(crate) picker: runtime::Entity<Picker>,
}

impl OverlayView for NewTabList {
    fn render(
        &self,
        _: Option<Mark>,
        _: &AppModel,
        _: &Window,
        _: &mut Context<AppModel>,
    ) -> AnyElement {
        self.picker.clone().into_any_element()
    }

    fn placement(&self, model: &AppModel) -> Placement {
        Placement::Below(model.new_tab_anchor.clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }
}

pub(super) fn button(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let anchor = model.new_tab_anchor.clone();
    let open = matches!(model.overlay, Some(Overlay::NewTab(_)));
    let name = tr!("New Tab in…");
    Stack::block(style)
        .relative()
        .fixed()
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            tabs::title_menu_button(style, BUTTON, name.clone(), Icon::Plus, open)
                .tooltip(name)
                .on_accessible_click(cx.listener(|model, _, window, cx| {
                    cx.stop_propagation();
                    model.toggle_new_tab_list(window, cx);
                })),
        )
        .child(
            Measure::new(style, move |bounds| anchor.set(Some(bounds)))
                .into_element()
                .inset(Sides::ALL, Length::ZERO),
        )
}

impl AppModel {
    pub(crate) fn toggle_new_tab_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(Overlay::NewTab(_))) {
            self.dismiss_overlay(cx);
            return;
        }
        if self.dialogs.is_open() {
            return;
        }
        self.refresh_project_statuses(cx);
        let picker = cx.new(|cx| {
            Picker::new(
                PickerConfig {
                    width: Some(WIDTH),
                    height: Some(HEIGHT),
                    footer_style: PickerFooterStyle::Compact,
                    footer_actions: vec![PickerAction::new(ADD_PROJECT, tr!("Add Project…"))],
                    ..PickerConfig::popover(ID, tr!("Search projects…"))
                },
                self.theme.clone(),
                self.metrics,
                cx,
            )
        });
        picker.focus_handle(cx).focus(window, cx);
        let events = cx.subscribe_in(&picker, window, |model, _, event, window, cx| match event {
            PickerEvent::Confirmed(selection) => {
                model.open_tab_from_list(selection.id.as_ref(), cx);
            }
            PickerEvent::QueryChanged { .. } => {
                model.update_new_tab_list(cx);
                model.select_in_new_tab_list(cx);
            }
            PickerEvent::FooterAction(action) if action.as_ref() == ADD_PROJECT => {
                model.dismiss_overlay(cx);
                model.open_project_picker(window, cx);
            }
            PickerEvent::Dismissed => model.dismiss_overlay(cx),
            _ => {}
        });
        self.open_overlay(
            Overlay::NewTab(NewTabList {
                _events: events,
                picker,
            }),
            cx,
        );
        self.update_new_tab_list(cx);
        self.select_in_new_tab_list(cx);
        cx.notify();
    }

    fn open_tab_from_list(&mut self, id: &str, cx: &mut Context<Self>) {
        self.refresh_project_statuses(cx);
        let Some(project) = self
            .new_tab_projects()
            .into_iter()
            .find(|project| project.id.to_string() == id)
            .filter(|project| self.takes_new_tabs(project))
            .map(|project| project.id)
        else {
            cx.notify();
            return;
        };
        self.dismiss_overlay(cx);
        self.join_active_workspace(project, cx);
        self.new_tab_in(project, cx);
    }

    fn takes_new_tabs(&self, project: &Project) -> bool {
        project.status() == ProjectStatus::Available && !self.worktree_removing(project.id)
    }

    pub(crate) fn update_new_tab_list(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::NewTab(open)) = &self.overlay else {
            return;
        };
        let query = open.picker.read(cx).query().to_lowercase();
        let found: Vec<_> = self
            .new_tab_projects()
            .into_iter()
            .filter(|project| self.found_by(project, &query))
            .collect();
        let several = self.known_servers().len() > 1;
        let current = self.state.current_project();
        let home = current
            .and_then(|current| self.state.home_project(current.server_id))
            .map(|home| home.id);
        let current = current.map(|project| project.id);
        let model = cx.weak_entity();
        let items: Vec<_> = found
            .iter()
            .map(|project| {
                let id = project.id;
                let parent = project
                    .parent_id
                    .and_then(|parent| self.state.project(parent));
                let nested =
                    parent.is_some_and(|parent| found.iter().any(|row| row.id == parent.id));
                let mut row = PickerRow::new(id.to_string(), project.name.clone());
                row.nested = nested;
                row.leading = Some(if parent.is_some() {
                    PickerLeading::Icon(Icon::Branch)
                } else {
                    let model = model.clone();
                    PickerLeading::Drawn(PickerDrawing::new(id.to_string(), move |size, cx| {
                        model
                            .upgrade()
                            .and_then(|model| {
                                let model = model.read(cx);
                                let project = model.state.project(id)?;
                                Some(project_tile(project, model, size))
                            })
                            .unwrap_or_else(muxy_ui::empty)
                    }))
                });
                let mut detail = Vec::new();
                if !nested {
                    detail.extend(parent.map(|parent| parent.name.clone()));
                    if several && !project.server_id.is_local() {
                        detail.push(self.server_label(project.server_id));
                    }
                }
                if project.status() == ProjectStatus::Missing {
                    detail.push(tr!("Project folder is missing").to_string());
                }
                row.detail = (!detail.is_empty()).then(|| detail.join(" · ").into());
                row.trailing = if Some(id) == current {
                    self.shortcut_label(ShortcutId::NewTab)
                } else if Some(id) == home {
                    self.shortcut_label(ShortcutId::NewHomeTab)
                } else {
                    None
                };
                row.disabled = !self.takes_new_tabs(project);
                PickerItem::Row(row)
            })
            .collect();
        let status = if !items.is_empty() {
            PickerStatus::Ready
        } else if query.is_empty() {
            PickerStatus::Empty(tr!("No projects"))
        } else {
            PickerStatus::Empty(tr!("No matches"))
        };
        open.picker.update(cx, |picker, cx| {
            picker.set_items(items, cx);
            picker.set_status(status, cx);
        });
    }

    fn found_by(&self, project: &Project, query: &str) -> bool {
        let place = project
            .parent_id
            .and_then(|parent| self.state.project(parent))
            .map_or_else(
                || self.project_path_label(project),
                |parent| parent.name.clone(),
            );
        let text = format!(
            "{} {place} {}",
            project.name,
            self.server_label(project.server_id)
        )
        .to_lowercase();
        query.split_whitespace().all(|word| text.contains(word))
    }

    fn select_in_new_tab_list(&self, cx: &mut Context<Self>) {
        let Some(Overlay::NewTab(open)) = &self.overlay else {
            return;
        };
        let query = open.picker.read(cx).query().trim().to_lowercase();
        let current = self.state.current_project();
        let root = current.map(Project::root_id);
        let current = current.map(|project| project.id);
        let best = self
            .new_tab_projects()
            .into_iter()
            .filter(|project| self.takes_new_tabs(project) && self.found_by(project, &query))
            .min_by_key(|project| {
                if query.is_empty() {
                    match Some(project.id) {
                        id if id == current => 0,
                        id if id == root => 1,
                        _ => 2,
                    }
                } else {
                    closeness(&project.name.to_lowercase(), &query)
                }
            })
            .map(|project| project.id.to_string());
        if let Some(best) = best {
            open.picker.update(cx, |picker, cx| {
                let _ = picker.select_row(&best, cx);
            });
        }
    }

    fn new_tab_projects(&self) -> Vec<&Project> {
        let recent = |ids: &[ProjectId]| -> HashMap<ProjectId, usize> {
            ids.iter()
                .enumerate()
                .map(|(index, id)| (*id, index))
                .collect()
        };
        let projects = recent(&self.appearance.project_recent);
        let worktrees = recent(&self.appearance.worktree_recent);
        let used = |ages: &HashMap<ProjectId, usize>, id| ages.get(&id).copied();
        let current = self.state.current_project();
        let home = current
            .and_then(|current| self.state.home_project(current.server_id))
            .map(|home| home.id);
        let current = current.map(Project::root_id);
        let mut parents: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|project| project.parent_id.is_none() && self.project_shown(project))
            .collect();
        parents.sort_by_key(|project| {
            let age = used(&projects, project.id);
            (
                Some(project.id) != current,
                Some(project.id) != home,
                age.is_none(),
                age,
            )
        });
        parents
            .into_iter()
            .flat_map(|parent| {
                let mut children = self.listed_worktrees(parent.id);
                if !self.worktrees_visible(parent.id) {
                    children.retain(|child| child.listed_tabs().next().is_some());
                }
                children.sort_by_key(|child| {
                    let age = used(&worktrees, child.id);
                    (age.is_none(), age)
                });
                std::iter::once(parent).chain(children)
            })
            .collect()
    }
}

fn closeness(name: &str, query: &str) -> u8 {
    if name == query {
        0
    } else if name.starts_with(query) {
        1
    } else if name
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| word.starts_with(query))
    {
        2
    } else if name.contains(query) {
        3
    } else {
        4
    }
}
