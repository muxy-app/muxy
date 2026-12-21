use muxy_app_core::{Project, ProjectId, ProjectStatus};
use muxy_ui::runtime::{
    AccessibleAction, AnyElement, Context, FluentBuilder, FontWeight, IntoElement, MouseButton,
    Role, SharedString,
};
use muxy_ui::{
    Align, Cursor, Direction, Justify, Length, Paint, PressInfo, Radius, Sides, Space, Stack,
    TextStyle,
};
use muxy_ui::{
    components::IconGlyph,
    controls::{Glyph, IconButton},
    icon::Icon,
};

use crate::l10n::tr;
use crate::model::AppModel;

impl AppModel {
    pub(crate) fn worktrees_visible(&self, id: ProjectId) -> bool {
        !self.state.server_requires_project(id) && !self.appearance.hidden_worktrees.contains(&id)
    }

    pub(crate) fn toggle_worktree_visibility(&mut self, id: ProjectId, cx: &mut Context<Self>) {
        if !self.appearance.hidden_worktrees.remove(&id) {
            self.appearance.hidden_worktrees.insert(id);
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
        self.worktrees_toggled(id, cx);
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
                })
            })
            .unwrap_or(parent)
    }

    pub(crate) fn toggle_worktree_list(&mut self, id: ProjectId, cx: &mut Context<Self>) {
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
    let expanded = model.expanded_worktrees.contains(&id);
    Stack::block(&model.style())
        .test_selector(move || format!("project-worktrees-toggle-{id}"))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            IconButton::glyph(
                &model.style(),
                SharedString::from(format!("project-worktrees-toggle-{id}")),
                if expanded {
                    tr!("Collapse Worktrees")
                } else {
                    tr!("Expand Worktrees")
                },
                Glyph::new(
                    if expanded {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    Length::ICON_XS,
                ),
                Length::CONTROL_SMALL,
                None,
            )
            .accessibility_id(format!("project-worktrees-toggle-{}", project.name))
            .expanded(expanded)
            .on_accessible_click(cx.listener(move |model, _, _, cx| {
                cx.stop_propagation();
                model.toggle_worktree_list(id, cx);
            })),
        )
        .into_any_element()
}

pub(super) fn group(
    project: &Project,
    index: usize,
    shortcut: Option<usize>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let mut group = Stack::new(&model.style())
        .direction(Direction::Column)
        .child(super::project_row(project, index, shortcut, model, cx));
    if model.appearance.sidebar_expanded
        && model.expanded_worktrees.contains(&project.id)
        && model.has_worktrees(project)
        && project.status() == ProjectStatus::Available
    {
        let mut worktrees = Stack::new(&model.style())
            .direction(Direction::Column)
            .gap(Space::scaled(1.0))
            .padding_on(Sides::TOP, Space::S1)
            .padding_on(Sides::BOTTOM, Space::S2)
            .child(row(project, true, model, cx));
        for child in model.worktree_children(project.id) {
            worktrees = worktrees.child(row(child, false, model, cx));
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
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let id = project.id;
    let m = model.metrics;

    let active = model.state.current_project_id() == Some(id);
    let missing = project.status() == ProjectStatus::Missing;
    let unavailable = missing || model.worktree_removing(id);
    let activity = super::super::tab_activity::worktree_status(id, model);
    Stack::new(&model.style())
        .align(Align::Center)
        .id(SharedString::from(format!("worktree-{id}")))
        .role(Role::TreeItem)
        .accessibility_id(format!("worktree-row-{}", project.name))
        .label(project.name.clone())
        .selected(active)
        .level(2)
        .disabled(unavailable)
        .when_some(
            worktree_description(primary, missing, activity),
            Stack::description,
        )
        .test_selector(move || format!("worktree-{id}"))
        .relative()
        .when(!unavailable, |row| {
            row.child(crate::views::move_drag::zone(
                &model.style(),
                &model.move_drag.zones,
                crate::views::move_drag::Owner::Sidebar,
                crate::views::move_drag::ZoneKind::Project(id),
            ))
        })
        .gap(Space::S3)
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .height(super::row_height(model))
        .radius(Radius::MD)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::Fg)
        .when(active, |row| row.background(Paint::Hover))
        .when(unavailable, |row| row.opacity(0.5))
        .hover(|style| style.background(Paint::Hover))
        .when(!unavailable, |row| {
            row.cursor(Cursor::PointingHand)
                .on_click(cx.listener(move |model, _, window, cx| {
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
                    model.open_menu(
                        super::super::project_menu::worktree_items(project, primary),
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
                    model.open_menu(
                        super::super::project_menu::worktree_items(project, primary),
                        *position,
                        window,
                        cx,
                    );
                }
            }),
        ))
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .width(super::tile_size(model))
                .justify(Justify::Center)
                .child(super::super::tab_activity::status_glyph(
                    format!("worktree-activity-{id}"),
                    activity,
                    m.icon_sm(),
                    model,
                )),
        )
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S2)
                .child(
                    Stack::block(&model.style())
                        .min_width(Length::ZERO)
                        .truncate()
                        .child(project.name.clone()),
                )
                .when(primary, |label| {
                    label.child(
                        Stack::block(&model.style())
                            .fixed()
                            .padding_on(Sides::HORIZONTAL, Space::S2)
                            .padding_on(Sides::VERTICAL, Space::scaled(1.0))
                            .radius(Radius::FULL)
                            .background(Paint::Surface)
                            .text_style(TextStyle::MICRO.weight(FontWeight::BOLD))
                            .child(tr!("PRIMARY")),
                    )
                }),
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

fn creating_row(name: &str, parent: ProjectId, index: usize, model: &AppModel) -> AnyElement {
    let m = model.metrics;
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
        .height(super::row_height(model))
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .width(super::tile_size(model))
                .justify(Justify::Center)
                .child(super::super::tab_activity::status_glyph(
                    key,
                    creating,
                    m.icon_sm(),
                    model,
                )),
        )
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .child(name.to_owned()),
        )
        .into_any_element()
}

pub(crate) fn new_worktree(
    id: ProjectId,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let group = SharedString::from(format!("new-worktree-{id}"));
    let name = model.state.project(id).map_or("", |project| &project.name);
    Stack::new(&model.style())
        .align(Align::Center)
        .id(SharedString::from(format!("new-worktree-{id}")))
        .role(Role::Button)
        .accessibility_id(format!("new-worktree-{name}"))
        .label(tr!("New Worktree"))
        .test_selector(move || format!("new-worktree-{id}"))
        .group(group.clone())
        .gap(Space::S3)
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .height(super::row_height(model))
        .radius(Radius::MD)
        .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
        .text_paint(Paint::Fg)
        .hover(|style| style.text_paint(Paint::Accent))
        .cursor(Cursor::PointingHand)
        .on_accessible_click(cx.listener(move |model, _, window, cx| {
            model.open_git_form(id, true, cx);
            model.focus_git_form(window, cx);
        }))
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .width(super::tile_size(model))
                .fixed()
                .justify(Justify::Center)
                .child(
                    IconGlyph::new(Icon::Plus, m.font_caption(), theme.fg)
                        .hover_in_group(group, theme.accent),
                ),
        )
        .child(tr!("New Worktree"))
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
