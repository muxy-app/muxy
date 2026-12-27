use muxy_app_core::{Project, ProjectId, ProjectStatus};
use muxy_ui::runtime::{
    AccessibleAction, AnyElement, Context, FluentBuilder, IntoElement, MouseButton, Role,
    SharedString,
};
use muxy_ui::{
    Align, Direction, Justify, Length, Paint, PressInfo, Radius, Sides, Space, Stack, TextStyle,
};
use muxy_ui::{
    controls,
    icon::Icon,
    navigation::{self, State},
};

use crate::l10n::tr;
use crate::model::AppModel;
use crate::views::hidden_worktrees::HiddenTerminals;

use super::filter::{self, ListFocus, ListRow};

impl AppModel {
    pub(crate) fn worktrees_visible(&self, id: ProjectId) -> bool {
        !self.state.server_requires_project(id) && !self.appearance.worktrees_off.contains(&id)
    }

    pub(crate) fn hidden_worktree(&self, project: &Project) -> bool {
        project.hidden && self.state.current_project_id() != Some(project.id)
    }

    pub(crate) fn unlisted_worktree(&self, project: &Project) -> bool {
        self.hidden_worktree(project)
            || project.tabs.is_empty()
                && project
                    .parent_id
                    .is_some_and(|parent| !self.worktrees_visible(parent))
    }

    pub(crate) fn toggle_worktree_visibility(&mut self, id: ProjectId, cx: &mut Context<Self>) {
        self.git.unchecked_worktrees.remove(&id);
        if !self.appearance.worktrees_off.remove(&id) {
            self.appearance.worktrees_off.insert(id);
        }
        self.save_appearance(cx);
        if !self.worktrees_visible(id) {
            self.expanded_worktrees.remove(&id);
            if self
                .state
                .current_project()
                .is_some_and(|project| project.parent_id == Some(id))
            {
                self.select_project(id, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn has_worktrees(&self, project: &Project) -> bool {
        project.parent_id.is_none()
            && self.worktrees_visible(project.id)
            && (self
                .state
                .projects()
                .iter()
                .any(|child| child.parent_id == Some(project.id))
                || self
                    .git
                    .projects
                    .get(&project.id)
                    .is_some_and(|repo| repo.summary.is_some()))
    }

    pub(crate) fn worktree_children(&self, parent: ProjectId) -> Vec<&Project> {
        self.state
            .projects()
            .iter()
            .filter(|project| project.parent_id == Some(parent))
            .collect()
    }

    pub(crate) fn listed_worktrees(&self, parent: ProjectId) -> Vec<&Project> {
        let mut worktrees = self.worktree_children(parent);
        worktrees.retain(|project| !self.hidden_worktree(project));
        worktrees
    }

    pub(crate) fn preferred_worktree(&self, parent: ProjectId) -> ProjectId {
        if !self.worktrees_visible(parent) {
            return parent;
        }
        if let Some(active) = self.state.current_project()
            && (active.id == parent || active.parent_id == Some(parent))
            && active.status() == ProjectStatus::Available
        {
            return active.id;
        }
        self.appearance
            .worktree_recent
            .iter()
            .copied()
            .find(|id| {
                self.state.project(*id).is_some_and(|project| {
                    (project.id == parent || project.parent_id == Some(parent))
                        && project.status() == ProjectStatus::Available
                        && !project.hidden
                })
            })
            .unwrap_or(parent)
    }

    pub(crate) fn pressed_project(&self, id: ProjectId) -> ProjectId {
        let missing = self
            .state
            .project(id)
            .is_some_and(|project| project.status() == ProjectStatus::Missing);
        if missing {
            id
        } else {
            self.preferred_worktree(id)
        }
    }

    pub(crate) fn toggle_worktree_list(&mut self, id: ProjectId, cx: &mut Context<Self>) {
        let held_open = self.sidebar_filter.active()
            && self
                .state
                .project(id)
                .is_some_and(|project| !self.project_matches(project));
        if held_open {
            return;
        }
        if !self.expanded_worktrees.remove(&id) {
            self.expanded_worktrees.insert(id);
        }
        cx.notify();
    }

    pub(crate) fn new_worktree_target(&self) -> Option<ProjectId> {
        let current = self.state.current_project()?;
        let project = self.state.project(current.root_id())?;
        (project.status() == ProjectStatus::Available
            && self.worktrees_visible(project.id)
            && !self.not_a_repository(project.id))
        .then_some(project.id)
    }
}

pub(super) fn disclosure(
    project: &Project,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let id = project.id;
    let expanded = model.worktree_list_open(project);
    let style = &model.style();
    let key = SharedString::from(format!("project-worktrees-toggle-{id}"));
    let state = State::default();
    let label = if expanded {
        tr!("Collapse Worktrees")
    } else {
        tr!("Expand Worktrees")
    };
    let icon = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    navigation::tile(
        style,
        key.clone(),
        label.clone(),
        model.metrics.control_small(),
        state,
    )
    .radius(Radius::SM)
    .accessibility_id(format!("project-worktrees-toggle-{}", project.name))
    .expanded(expanded)
    .tooltip(label)
    .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .on_accessible_click(cx.listener(move |model, _, _, cx| {
        cx.stop_propagation();
        model.toggle_worktree_list(id, cx);
    }))
    .child(navigation::tile_glyph(
        style,
        key,
        icon,
        Length::ICON_MD,
        state,
    ))
    .into_any_element()
}

pub(in crate::views) fn hidden_terminals_mark(
    project: &Project,
    hidden: HiddenTerminals,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let id = project.id;
    let style = &model.style();
    let m = model.metrics;
    let wide = model.sidebar_wide();
    let key = SharedString::from(format!("hidden-terminals-{id}"));
    let state = State::default();
    let size = if wide { m.control_small() } else { m.icon_lg() };
    let mark = navigation::tile(style, key.clone(), hidden.description(), size, state)
        .radius(Radius::SM)
        .accessibility_id(format!("hidden-terminals-{}", project.name))
        .tooltip(hidden.description())
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_activate(cx.listener(move |model, _, _, cx| {
            cx.stop_propagation();
            model.open_hidden_worktrees(id, cx);
        }))
        .child(navigation::tile_glyph(
            style,
            key,
            Icon::Terminal,
            if wide {
                Length::ICON_SM
            } else {
                Length::ICON_XS
            },
            state,
        ));
    if wide {
        return mark.into_any_element();
    }
    let inset = (super::collapsed_item_size(model) - super::tile_size(model)) * 0.5;
    Stack::block(style)
        .absolute()
        .inset(Sides::BOTTOM | Sides::RIGHT, inset - size * 0.5)
        .radius(Radius::SM)
        .background(super::sidebar_surface(model))
        .child(mark)
        .into_any_element()
}

pub(super) fn listed(project: &Project, model: &AppModel) -> bool {
    model.sidebar_wide()
        && model.worktree_list_open(project)
        && model.has_worktrees(project)
        && project.status() == ProjectStatus::Available
}

pub(super) fn group(
    project: &Project,
    index: usize,
    shortcut: Option<usize>,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let mut group = Stack::new(&model.style())
        .direction(Direction::Column)
        .child(super::project_row(
            project, index, shortcut, focus, model, cx,
        ));
    if listed(project, model) {
        let mut worktrees = Stack::new(&model.style())
            .direction(Direction::Column)
            .gap(Space::scaled(1.0))
            .padding_on(Sides::TOP, Space::S1)
            .padding_on(Sides::BOTTOM, Space::S2)
            .when(model.project_matches(project), |list| {
                list.child(row(project, true, focus, model, cx))
            });
        for child in model.matching_worktrees(project) {
            worktrees = worktrees.child(row(child, false, focus, model, cx));
        }
        if model.sidebar_filter.active() {
            return group.child(worktrees).into_any_element();
        }
        for (index, creation) in model.worktree_creations(project.id).enumerate() {
            worktrees = worktrees.child(creating_row(&creation.name, project.id, index, model));
        }
        group = group.child(worktrees.child(new_worktree(project.id, model, cx)));
    }
    group.into_any_element()
}

#[allow(
    clippy::too_many_lines,
    reason = "Declarative worktree row and interaction layout"
)]
fn row(
    project: &Project,
    primary: bool,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let id = project.id;
    let active = model.state.current_project_id() == Some(id);
    let missing = project.status() == ProjectStatus::Missing;
    let unavailable = missing || model.worktree_removing(id);
    let activity = super::super::tab_activity::worktree_status(id, model);
    let source = SharedString::from(format!("worktree-{id}"));
    let actions_source = source.clone();
    let state = State {
        current: active,
        open: model.menu_opened_from(&source),
        highlighted: focus.highlights(ListRow::Worktree(id)),
        disabled: unavailable,
        ..State::default()
    };
    let truncation = model.truncations.of(format!("worktree-{id}"));
    let tooltip = (!state.open && !model.hides_name_tooltips(cx))
        .then(|| truncation.tooltip(project.name.clone().into(), &model.style()));
    navigation::tree_child_row(&model.style(), source.clone(), state)
        .when_some(tooltip, Stack::tooltip_view)
        .accessibility_id(format!("worktree-row-{}", project.name))
        .map(|row| filter::held(row, focus.holds(ListRow::Worktree(id)), model))
        .label(project.name.clone())
        .level(2)
        .when_some(
            worktree_description(primary, missing, activity),
            Stack::description,
        )
        .test_selector(move || format!("worktree-{id}"))
        .when(!unavailable, |row| {
            row.child(crate::views::move_drag::zone(
                &model.style(),
                &model.move_drag.zones,
                crate::views::move_drag::Owner::Sidebar,
                crate::views::move_drag::ZoneKind::Project(id),
            ))
        })
        .when(!unavailable, |row| {
            row.on_click(cx.listener(move |model, _, window, cx| {
                model.select_project(id, cx);
                model.focus_active(window, cx);
            }))
            .on_accessible_action(
                AccessibleAction::Click,
                muxy_ui::accessibility::press(cx, move |model, window, cx| {
                    model.select_project(id, cx);
                    model.focus_active(window, cx);
                }),
            )
        })
        .on_press(
            MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                if let Some(project) = model.state.project(id) {
                    model.open_menu_from(
                        &source,
                        model.worktree_menu(project, primary),
                        event.position,
                        window,
                        cx,
                    );
                }
            }),
        )
        .child(muxy_ui::accessibility::action(
            &model.style(),
            SharedString::from(format!("worktree-actions-{}", project.name)),
            tr!("Actions for %@", &project.name),
            cx.listener(move |model, position, window, cx| {
                if let Some(project) = model.state.project(id) {
                    model.open_menu_from(
                        &actions_source,
                        model.worktree_menu(project, primary),
                        *position,
                        window,
                        cx,
                    );
                }
            }),
        ))
        .child(navigation::tree_child_mark(&model.style(), active))
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S2)
                .child(
                    Stack::block(&model.style())
                        .relative()
                        .min_width(Length::ZERO)
                        .truncate()
                        .child(filter::matched_text(&project.name, model))
                        .child(truncation.watch(&model.style(), project.name.clone())),
                )
                .when(primary, |label| {
                    label.child(controls::compact_tag(&model.style(), tr!("PRIMARY")))
                }),
        )
        .when(
            activity != super::super::tab_activity::Status::None,
            |row| {
                row.child(activity_badge(
                    format!("worktree-activity-{id}"),
                    activity,
                    model,
                ))
            },
        )
        .into_any_element()
}

fn worktree_description(
    primary: bool,
    missing: bool,
    activity: super::super::tab_activity::Status,
) -> Option<SharedString> {
    super::describe([
        primary.then(|| tr!("PRIMARY")),
        missing.then(|| tr!("Folder missing")),
        super::super::tab_activity::activity_description(activity),
    ])
}

fn activity_badge(
    id: String,
    activity: super::super::tab_activity::Status,
    model: &AppModel,
) -> Stack {
    Stack::new(&model.style())
        .align(Align::Center)
        .fixed()
        .min_width(super::tile_size(model))
        .justify(Justify::Center)
        .child(super::super::tab_activity::status_glyph(
            id,
            activity,
            model.metrics.icon_sm(),
            model,
        ))
}

fn creating_row(name: &str, parent: ProjectId, index: usize, model: &AppModel) -> AnyElement {
    let key = format!("worktree-creating-{parent}-{index}");
    let selector = key.clone();
    let creating = super::super::tab_activity::Status::Busy(super::super::tab_activity::CREATING);
    Stack::new(&model.style())
        .align(Align::Center)
        .id(SharedString::from(key.clone()))
        .role(Role::TreeItem)
        .accessibility_id(format!("worktree-creating-{name}"))
        .label(name.to_owned())
        .level(2)
        .disabled(true)
        .when_some(
            super::super::tab_activity::activity_description(creating),
            Stack::description,
        )
        .test_selector(move || selector.clone())
        .gap(Space::S3)
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .height(navigation::ROW_HEIGHT)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .child(navigation::tree_child_mark(&model.style(), false))
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .child(name.to_owned()),
        )
        .child(activity_badge(key, creating, model))
        .into_any_element()
}

pub(crate) fn new_worktree(
    id: ProjectId,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let group = SharedString::from(format!("new-worktree-{id}"));
    let name = model.state.project(id).map_or("", |project| &project.name);
    let state = State::default();
    navigation::action_child_row(style, group.clone(), tr!("New Worktree"), state)
        .accessibility_id(format!("new-worktree-{name}"))
        .test_selector(move || format!("new-worktree-{id}"))
        .group(group.clone())
        .on_accessible_click(cx.listener(move |model, _, window, cx| {
            model.open_git_form(id, true, cx);
            model.focus_git_form(window, cx);
        }))
        .child(
            Stack::new(style)
                .align(Align::Center)
                .width(super::tile_size(model))
                .fixed()
                .justify(Justify::Center)
                .child(navigation::tile_glyph(
                    style,
                    group,
                    Icon::Plus,
                    Length::ICON_SM,
                    state,
                )),
        )
        .child(
            Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .child(tr!("New Worktree")),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::super::tab_activity::Status;
    use super::*;

    #[test]
    fn a_worktree_row_reports_primary_missing_and_its_work() {
        assert_eq!(worktree_description(false, false, Status::None), None);
        assert_eq!(
            worktree_description(true, false, Status::None),
            Some("PRIMARY".into()),
        );
        assert_eq!(
            worktree_description(false, true, Status::None),
            Some("Folder missing".into()),
        );
        assert_eq!(
            worktree_description(true, false, Status::Busy("Removing worktree")),
            Some("PRIMARY, Removing worktree".into()),
        );
    }
}
