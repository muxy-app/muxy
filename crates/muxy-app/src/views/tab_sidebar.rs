use muxy_app_core::settings::ProjectOrder;
use muxy_app_core::{Axis, Project, ProjectId, ProjectStatus, Tab};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::navigation::{self, RowColors, State};
use muxy_ui::runtime::{
    self, AccessibleAction, AnyElement, Context, FluentBuilder, FontWeight, IntoElement, Pixels,
    Point, Role, SharedString, Window,
};
use muxy_ui::{
    Direction, Identified, Length, Paint, PressInfo, Scroll, Sides, Space, Stack, TextStyle,
    Truncation,
};

use super::move_drag::{self, Owner, ZoneKind};
use super::sidebar::describe;
use super::sidebar::filter::{self, ListFocus, ListRow};
use super::tab_activity::{self, Status};
use super::tab_icon::{self, Place};
use super::tab_strip::drag::{Source, measure_tabs};
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::tab_list::{TabGroupRow, TabListRow};

const ZONE_REACH: f32 = 5.0;

pub(crate) mod drag;

pub(super) fn list(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let rows = model.tab_list(cx);
    let focus = model.list_focus(window, cx);
    let mut children = Vec::with_capacity(rows.len());
    let numbers = model.projects_in(&rows);
    model.tab_drag.rows.borrow_mut().clear();
    model.list_drag.groups.borrow_mut().clear();
    let sorts = !model.sidebar_filter.active();
    let mut owner = None;
    let mut tabs = 0;
    let mut previous = None;
    for row in &rows {
        let (kind, element) = match row {
            TabListRow::Server(server) => (
                Kind::Server,
                super::sidebar::server_heading(*server, focus, model, cx),
            ),
            TabListRow::Group(group) => {
                let root = group.project.parent_id.unwrap_or(group.project.id);
                owner = Some((group.project.id, root));
                let number = numbers
                    .iter()
                    .position(|project| project.label == group.project.id);
                (Kind::Label, label(group, number, focus, model, cx))
            }
            TabListRow::Creating {
                parent,
                name,
                index,
            } => {
                owner = Some((parent.id, parent.id));
                (Kind::Label, creating(parent, name, *index, model))
            }
            TabListRow::Tab(tab) => {
                tabs += 1;
                let row = tab_row(tab, tabs - 1, focus, model, cx);
                (Kind::Tab, slot(tab, owner.filter(|_| sorts), row, model))
            }
        };
        children.push(
            Stack::block(&model.style())
                .fixed()
                .relative()
                .margin(Sides::TOP, Length::scaled(space(previous, kind)))
                .child(element)
                .when_some(owner.filter(|_| kind != Kind::Server), |row, (_, root)| {
                    row.child(drag::measure_group(root, model))
                }),
        );
        previous = Some(kind);
    }
    let empty = children.is_empty().then(|| nothing(model, cx));
    Scroll::with_state(&model.style(), "tab-list", &model.sidebar_filter.scroll)
        .direction(Direction::Column)
        .role(Role::Tree)
        .accessibility_id("tab-list")
        .label(tr!("Tabs"))
        .test_selector(|| "tab-list".into())
        .flexible()
        .min_height(Length::ZERO)
        .map(|list| drag::sorts_projects(list, cx))
        .padding_on(Sides::HORIZONTAL, Space::S3)
        .padding_on(Sides::TOP, Space::S2)
        .padding_on(Sides::BOTTOM, Space::S3)
        .children(children)
        .children(empty)
        .into_any_element()
}

fn slot(
    tab: &Tab,
    owner: Option<(ProjectId, ProjectId)>,
    row: AnyElement,
    model: &AppModel,
) -> AnyElement {
    let Some((project, _)) = owner else {
        return row;
    };
    let style = &model.style();
    let id = tab.id;
    let slides = model.tab_drag.row_slides.clone();
    let content = Stack::block(style)
        .relative()
        .top(slides.offset(id))
        .child(row);
    measure_tabs(
        Stack::block(style).child(content),
        vec![id],
        model.tab_drag.rows.clone(),
        slides,
        Source::List,
    )
    .child(move_drag::zone_reaching(
        model.metrics.scaled(ZONE_REACH),
        style,
        &model.move_drag.zones,
        Owner::Sidebar,
        ZoneKind::Tab {
            project,
            tab: id,
            axis: Axis::Vertical,
        },
    ))
    .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Server,
    Label,
    Tab,
}

fn space(previous: Option<Kind>, kind: Kind) -> f32 {
    match (previous, kind) {
        (None, _) => 0.0,
        (Some(Kind::Tab), Kind::Tab) => 1.0,
        (Some(_), Kind::Tab) => 4.0,
        (Some(_), Kind::Label) => 8.0,
        (Some(_), Kind::Server) => 10.0,
    }
}

impl AppModel {
    fn hovers_row(&self, row: ListRow) -> bool {
        self.hovered_row == Some(row)
            && self.tab_drag.lifted().is_none()
            && !self.layout_drag.active()
    }

    pub(super) fn hover_list_row(&mut self, row: ListRow, hovered: bool, cx: &mut Context<Self>) {
        let next = if hovered {
            Some(row)
        } else if self.hovered_row == Some(row) {
            None
        } else {
            return;
        };
        if self.hovered_row != next {
            self.hovered_row = next;
            self.sidebar_view.update(cx, |_, cx| cx.notify());
        }
    }

    pub(super) fn press_group(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let has_tabs = self
            .state
            .project(project)
            .is_some_and(|project| project.listed_tabs().next().is_some());
        if !has_tabs {
            self.open_hidden_worktrees(project, cx);
        } else if !self.sidebar_filter.active() {
            let folded = self.appearance.sidebar_folded.contains(&project);
            self.set_group_folded(project, !folded, cx);
        }
    }

    pub(super) fn open_list_row_menu(
        &mut self,
        row: ListRow,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match row {
            ListRow::Tab(tab) => {
                self.open_tab_menu(tab, super::tab_menu::Order::Down, position, window, cx);
            }
            ListRow::Project(id) | ListRow::Worktree(id) => {
                if let Some(project) = self.state.project(id) {
                    let items = self.project_menu(project);
                    self.open_menu_from(&group_id(id), items, position, window, cx);
                }
            }
            ListRow::Server(server) => {
                self.open_sidebar_server_menu(server, position, window, cx);
                self.mark_menu_source(&super::sidebar::server_menu_id(server));
            }
        }
    }
}

pub(crate) fn group_id(project: ProjectId) -> SharedString {
    format!("project-{project}").into()
}

fn row_actions(row: ListRow, shown: &str, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    muxy_ui::accessibility::action(
        &model.style(),
        SharedString::from(format!("list-actions-{shown}")),
        tr!("Actions for %@", shown),
        cx.listener(move |model, position, window, cx| {
            model.open_list_row_menu(row, *position, window, cx);
        }),
    )
    .into_any_element()
}

fn interactive(
    row: Stack<Identified>,
    key: ListRow,
    focus: ListFocus,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> Stack<Identified> {
    filter::held(row, focus.holds(key), model)
        .on_hover(cx.listener(move |model, hovered: &bool, _, cx| {
            model.hover_list_row(key, *hovered, cx);
        }))
        .on_press(
            runtime::MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                cx.stop_propagation();
                model.open_list_row_menu(key, event.position, window, cx);
            }),
        )
}

fn label(
    group: &TabGroupRow<'_>,
    number: Option<usize>,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let project = group.project;
    let id = project.id;
    let key = ListRow::Project(id);
    let source = group_id(id);
    let filtering = model.sidebar_filter.active();
    let busy = model.worktree_removing(id);
    let closed = group.folded || group.count == 0;
    let status = if closed || busy {
        tab_activity::group_status(project, model)
    } else {
        Status::None
    };
    let hidden = group
        .hidden
        .filter(|_| closed && !busy && status == Status::None);
    let state = State {
        current: group.folded && model.state.current_project_id() == Some(id),
        open: model.menu_opened_from(&source),
        highlighted: focus.highlights(key),
        ..State::default()
    };
    let server = group.names_server.then(|| server_suffix(project, model));
    let name = SharedString::from(format!(
        "{}{}",
        model.place_name(project),
        server.as_deref().unwrap_or_default()
    ));
    let hovered = model.hovers_row(key);
    let shows_actions = hovered || focus.holds(key) || state.open;
    let selector = source.clone();
    let truncation = model.truncations.of(format!("group-{id}"));
    let tooltip = (!state.open && !model.hides_name_tooltips(cx))
        .then(|| truncation.tooltip(name.clone(), style));
    let row = navigation::list_label(style, source, state)
        .when_some(tooltip, Stack::tooltip_view)
        .accessibility_id(format!("tab-group-{}", project.name))
        .label(name.clone())
        .level(1)
        .when(group.count > 0, |row| row.expanded(!group.folded))
        .when_some(
            describe([
                (group.count > 0).then(|| tab_count(group.count)),
                tab_activity::activity_description(status),
                hidden.map(super::hidden_worktrees::HiddenTerminals::description),
            ]),
            Stack::description,
        )
        .test_selector(move || format!("tab-group-{selector}"))
        .on_click(cx.listener(move |model, _, _, cx| model.press_group(id, cx)))
        .on_accessible_action(
            AccessibleAction::Click,
            muxy_ui::accessibility::press(cx, move |model, _, cx| model.press_group(id, cx)),
        );
    let available = project.status() == ProjectStatus::Available;
    let sortable = available
        && project.parent_id.is_none()
        && !filtering
        && model.appearance.sidebar_project_order == ProjectOrder::Manual;
    interactive(row, key, focus, model, cx)
        .when(available, |row| {
            row.child(move_drag::zone_reaching(
                model.metrics.scaled(ZONE_REACH),
                style,
                &model.move_drag.zones,
                Owner::Sidebar,
                ZoneKind::Project(id),
            ))
        })
        .when(sortable, |row| {
            row.draggable_without_preview(super::sidebar::DraggedProject::new(id))
        })
        .child(row_actions(key, &name, model, cx))
        .child(label_text(
            group.parent,
            &project.name,
            server.as_deref(),
            group.folded.then_some(group.count),
            number.and_then(|index| hint(&ShortcutId::PROJECTS, index, model)),
            &truncation,
            model,
        ))
        .child(
            navigation::row_end(style)
                .when(shows_actions && !busy, |end| {
                    end.child(new_tab_button(project, model, cx))
                })
                .when(shows_actions && group.count > 0 && !filtering, |end| {
                    end.child(fold_button(id, group.folded, model, cx))
                })
                .when_some(hidden, |end, hidden| {
                    end.child(super::sidebar::worktrees::hidden_terminals_mark(
                        project, hidden, model, cx,
                    ))
                })
                .when(status != Status::None, |end| {
                    end.child(status_slot(format!("tab-group-{id}"), status, model))
                }),
        )
        .into_any_element()
}

fn creating(parent: &Project, name: &str, index: usize, model: &AppModel) -> AnyElement {
    let style = &model.style();
    let id = SharedString::from(format!("creating-worktree-{}-{index}", parent.id));
    let status = Status::Busy(tab_activity::CREATING);
    let selector = id.clone();
    navigation::list_label(style, id.clone(), State::default())
        .label(format!("{} / {name}", parent.name))
        .level(1)
        .when_some(
            tab_activity::activity_description(status),
            Stack::description,
        )
        .test_selector(move || selector.to_string())
        .child(label_text(
            Some(parent),
            name,
            None,
            None,
            None,
            &Truncation::default(),
            model,
        ))
        .child(navigation::row_end(style).child(status_slot(format!("tab-{id}"), status, model)))
        .into_any_element()
}

fn server_suffix(project: &Project, model: &AppModel) -> String {
    let server = project.server_id;
    let name = model.server_label(server);
    if model.status_of(server) == crate::model::ServerStatus::Connected {
        format!(" · {name}")
    } else {
        let status = super::sidebar::server_status_label(server, model);
        format!(" · {name} · {status}")
    }
}

fn label_text(
    parent: Option<&Project>,
    name: &str,
    server: Option<&str>,
    count: Option<usize>,
    hint: Option<Stack>,
    truncation: &Truncation,
    model: &AppModel,
) -> Stack {
    let style = &model.style();
    let place = parent.map(|parent| format!("{} / ", parent.name));
    let light = Some(FontWeight::NORMAL);
    let measured = [
        (place.as_deref().unwrap_or_default(), light),
        (name, None),
        (server.unwrap_or_default(), light),
    ]
    .map(|(part, weight)| (SharedString::from(part.to_owned()), weight));
    let text = filter::matched_parts(
        [
            (place.as_deref().unwrap_or_default(), light, true),
            (name, None, true),
            (server.unwrap_or_default(), light, false),
        ],
        model,
    );
    Stack::new(style)
        .align(muxy_ui::Align::Center)
        .flexible()
        .min_width(Length::ZERO)
        .gap(Space::S3)
        .child(
            Stack::block(style)
                .relative()
                .min_width(Length::ZERO)
                .truncate()
                .child(text)
                .child(truncation.watch_parts(style, measured.into())),
        )
        .map(|text| {
            if let Some(hint) = hint {
                return text.child(hint);
            }
            let Some(count) = count else {
                return text;
            };
            text.child(
                Stack::block(style)
                    .fixed()
                    .text_style(TextStyle::FOOTNOTE.weight(FontWeight::NORMAL))
                    .child(count.to_string()),
            )
        })
}

fn hint(shortcuts: &[ShortcutId], index: usize, model: &AppModel) -> Option<Stack> {
    let shortcut = *shortcuts.get(index)?;
    let label = model
        .shortcut_hints
        .label(shortcut, &model.settings.keymap)?;
    let style = &model.style();
    Some(
        Stack::block(style)
            .fixed()
            .test_selector(move || format!("list-shortcut-{shortcut:?}"))
            .child(muxy_ui::shortcuts::KeyHint::new(
                style,
                label,
                model.metrics.icon_md(),
            )),
    )
}

fn tab_count(count: usize) -> SharedString {
    if count == 1 {
        tr!("1 Tab")
    } else {
        tr!("%lld Tabs", count)
    }
}

pub(super) fn matches(model: &AppModel, cx: &runtime::App) -> SharedString {
    let count = model
        .tab_list(cx)
        .iter()
        .filter(|row| matches!(row, TabListRow::Tab(_)))
        .count();
    if count == 1 {
        tr!("1 tab matches")
    } else {
        tr!("%lld tabs match", count)
    }
}

fn status_slot(id: String, status: Status, model: &AppModel) -> Stack {
    navigation::row_slot(&model.style()).child(tab_activity::status_glyph(
        id,
        status,
        model.metrics.icon_sm(),
        model,
    ))
}

fn new_tab_button(
    project: &Project,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> Stack<Identified> {
    let id = project.id;
    let name = tr!("New Tab in %@", &project.name);
    navigation::row_button(
        &model.style(),
        format!("new-tab-in-{id}"),
        name.clone(),
        Icon::Plus,
        model.theme.fg_muted,
    )
    .tooltip(name)
    .on_accessible_click(cx.listener(move |model, _, window, cx| {
        cx.stop_propagation();
        model.new_tab_in(id, cx);
        model.focus_active(window, cx);
    }))
}

fn fold_button(
    id: ProjectId,
    folded: bool,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> Stack<Identified> {
    let (name, icon) = if folded {
        (tr!("Expand Tabs"), Icon::ChevronRight)
    } else {
        (tr!("Collapse Tabs"), Icon::ChevronDown)
    };
    navigation::row_button(
        &model.style(),
        format!("fold-tabs-{id}"),
        name.clone(),
        icon,
        model.theme.fg_muted,
    )
    .tooltip(name)
    .on_accessible_click(cx.listener(move |model, _, _, cx| {
        cx.stop_propagation();
        model.set_group_folded(id, !folded, cx);
    }))
}

fn tab_row(
    tab: &Tab,
    index: usize,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let id = tab.id;
    let key = ListRow::Tab(id);
    let source = SharedString::from(format!("tab-{id}"));
    let spoken = model.listed_title(tab, cx);
    let state = State {
        current: model.active_tab() == Some(id),
        open: model.menu_opened_from(&source),
        highlighted: focus.highlights(key),
        ..State::default()
    };
    let lifted = model.tab_drag.lifted();
    let hovered = model.hovers_row(key);
    let tint = super::tab_strip::tint(tab);
    let colors = RowColors::new(&model.theme, state, hovered, tint);
    let status = tab_activity::tab_status(tab, model);
    let truncation = model.truncations.of(format!("row-{id}"));
    let tooltip = (!state.open && !model.hides_name_tooltips(cx))
        .then(|| truncation.tooltip(spoken.clone(), style));
    let row = navigation::list_row(style, source, state, tint)
        .when_some(tooltip, Stack::tooltip_view)
        .accessibility_id(format!("tab-row-{id}"))
        .label(spoken.clone())
        .level(2)
        .when_some(
            super::tab_strip::tab_description(
                tab.pinned,
                status,
                tab_icon::rings(tab, model, cx),
                tab_icon::pane_count(tab),
            ),
            Stack::description,
        )
        .test_selector(move || format!("tab-row-{id}"))
        .when(lifted == Some(id), |row| row.opacity(0.4))
        .on_press(
            runtime::MouseButton::Left,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                cx.stop_propagation();
                model.begin_tab_drag(id, event.position, Source::List, cx);
                model.select_tab(id, cx);
                model.focus_active(window, cx);
            }),
        )
        .on_press(
            runtime::MouseButton::Middle,
            cx.listener(move |model, _, window, cx| {
                cx.stop_propagation();
                model.close_tab(id, cx);
                model.focus_active(window, cx);
            }),
        )
        .on_accessible_action(
            AccessibleAction::Click,
            muxy_ui::accessibility::press(cx, move |model, window, cx| {
                model.select_tab(id, cx);
                model.focus_active(window, cx);
            }),
        );
    interactive(row, key, focus, model, cx)
        .child(row_actions(key, &spoken, model, cx))
        .child(
            navigation::row_slot(style).child(match hint(&ShortcutId::TABS, index, model) {
                Some(hint) => hint.into_any_element(),
                None => tab_icon::tab_icon(tab, Place::Sidebar, colors.icon, model, cx),
            }),
        )
        .child(
            Stack::block(style)
                .relative()
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .child(filter::matched_text(&spoken, model))
                .child(truncation.watch(style, spoken.clone())),
        )
        .child(
            navigation::row_end(style)
                .when(hovered || state.open || focus.holds(key), |end| {
                    if tab.pinned {
                        end.child(pin_mark(id, colors.icon, tint.is_some(), model))
                    } else {
                        end.child(close_button(
                            id,
                            &spoken,
                            colors.icon,
                            tint.is_some(),
                            model,
                            cx,
                        ))
                    }
                })
                .when(status != Status::None, |end| {
                    end.child(status_slot(format!("tab-list-{id}"), status, model))
                }),
        )
        .into_any_element()
}

fn pin_mark(
    id: muxy_app_core::TabId,
    icon: runtime::Color,
    tinted: bool,
    model: &AppModel,
) -> Stack<Identified> {
    let color = if tinted { icon } else { model.theme.fg_muted };
    navigation::row_slot(&model.style())
        .id(SharedString::from(format!("pinned-{id}")))
        .tooltip(tr!("Pinned"))
        .child(muxy_ui::components::IconGlyph::new(
            Icon::Pin,
            model.metrics.icon_sm(),
            color,
        ))
}

fn close_button(
    id: muxy_app_core::TabId,
    title: &str,
    icon: runtime::Color,
    tinted: bool,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> Stack<Identified> {
    let color = if tinted { icon } else { model.theme.fg_muted };
    navigation::row_button(
        &model.style(),
        format!("close-row-{id}"),
        tr!("Close %@", title),
        Icon::X,
        color,
    )
    .tooltip(model.tooltip(tr!("Close Tab"), ShortcutId::CloseTab))
    .on_accessible_click(cx.listener(move |model, _, window, cx| {
        cx.stop_propagation();
        model.close_tab(id, cx);
        model.focus_active(window, cx);
    }))
}

fn nothing(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    if model.sidebar_filter.active() {
        return filter::no_tabs_match(model, cx);
    }
    let style = &model.style();
    let any = model
        .state
        .projects()
        .iter()
        .any(|project| model.project_shown(project));
    let text = if any {
        tr!("No open tabs")
    } else {
        tr!("No projects")
    };
    Stack::new(style)
        .direction(Direction::Column)
        .align(muxy_ui::Align::Start)
        .test_selector(|| "tab-list-empty".into())
        .padding(Space::S4)
        .gap(Space::S4)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .child(muxy_ui::accessibility::label("tab-list-empty", text))
        .into_any_element()
}
