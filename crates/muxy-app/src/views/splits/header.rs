use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, CursorStyle, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px, svg,
};
use muxy_app_core::{Direction, Pane, PaneContent, PaneId, Tab};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::tr;

use crate::model::AppModel;
use crate::model::tab_windows::Carrier;

#[derive(Clone, Copy)]
enum Perform {
    Pane(fn(&mut AppModel, PaneId, &mut Context<AppModel>)),
    Active(fn(&mut AppModel, &mut Context<AppModel>)),
}

impl Perform {
    fn run(self, model: &mut AppModel, pane: PaneId, cx: &mut Context<AppModel>) {
        match self {
            Self::Pane(run) => run(model, pane, cx),
            Self::Active(run) => {
                model.focus_pane(pane, cx);
                if model.active_pane() == Some(pane) {
                    run(model, cx);
                }
            }
        }
    }
}

struct Action {
    name: &'static str,
    icon: Icon,
    label: SharedString,
    shortcut: Option<ShortcutId>,
    perform: Perform,
}

pub(super) fn colors(pane: PaneId, model: &AppModel, cx: &App) -> (Hsla, Hsla) {
    model.terminal(&pane).map_or_else(
        || (model.theme.bg, model.theme.fg),
        |terminal| terminal.view.read(cx).header_colors(),
    )
}

pub(super) fn header(
    pane: &Pane,
    tab: &Tab,
    group: SharedString,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let id = pane.id;
    let m = model.metrics;
    let (background, foreground) = colors(id, model, cx);
    let active = model.active_pane() == Some(id);
    let bell = model
        .terminal(&id)
        .is_some_and(|terminal| terminal.view.read(cx).bell_flashing);
    let zoomed = tab.zoomed == Some(id);
    let movable = tab.zoomed.is_none();
    let actions = actions(pane, tab, model);
    let count = u16::try_from(actions.len()).unwrap_or(u16::MAX);
    let edges = model.header_edges(id, tab);
    let lone = matches!(edges.carries, Some(Carrier::Tab(_))) && tab.panes.len() == 1;
    let shown = m.spacing4()
        + m.spacing4()
        + edges.trailing
        + m.control_small() * f32::from(count)
        + m.spacing2() * f32::from(count.saturating_sub(1));
    div()
        .id(SharedString::from(format!("pane-header-{id}")))
        .debug_selector(move || format!("pane-header-{id}"))
        .flex()
        .flex_none()
        .items_center()
        .gap(m.spacing3())
        .relative()
        .min_w(px(0.0))
        .overflow_hidden()
        .h(m.title_bar_height())
        .pl(m.spacing6() + edges.leading)
        .pr(if active {
            shown
        } else {
            m.spacing4() + edges.trailing
        })
        .group_hover(group.clone(), move |style| style.pr(shown))
        .bg(background)
        .when(zoomed, |header| {
            header.rounded_t((m.radius_lg() - px(1.0)).max(px(0.0)))
        })
        .text_size(m.font_emphasis())
        .text_color(foreground)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |model, event: &gpui::MouseDownEvent, window, cx| {
                model.focus_pane(id, cx);
                model.focus_active(window, cx);
                if let Some(carried) = edges.carries
                    && event.click_count == 1
                {
                    carry(model, carried, event.position, window, cx);
                }
                if let Some(float) = edges.floats {
                    model.enter_float(float, cx);
                    model.begin_floating_drag(
                        &crate::model::tab_windows::floating::panel(float),
                        None,
                        event.position,
                        window,
                        cx,
                    );
                    window.prevent_default();
                    cx.stop_propagation();
                } else if movable && edges.carries.is_none() {
                    model.begin_pane_handle_drag(id, event, window, cx);
                }
            }),
        )
        .on_mouse_down(MouseButton::Right, open_menu(id, cx))
        .when(edges.carries.is_some(), |header| {
            header.on_click(cx.listener(|_, event: &gpui::ClickEvent, window, _| {
                if event.click_count() == 2 {
                    window.zoom_window();
                }
            }))
        })
        .child(handle(pane, tab, bell, lone, foreground, model, cx))
        .child(
            div()
                .debug_selector(move || format!("pane-header-actions-{id}"))
                .absolute()
                .top(((m.title_bar_height() - m.control_small()) / 2.0).max(px(0.0)))
                .left(m.spacing6() + edges.leading)
                .right(m.spacing4() + edges.trailing)
                .h(m.control_small())
                .overflow_hidden()
                .flex()
                .flex_row_reverse()
                .flex_wrap()
                .gap(m.spacing2())
                .opacity(if active { 1.0 } else { 0.0 })
                .group_hover(group, |style| style.opacity(1.0))
                .children(
                    actions
                        .into_iter()
                        .rev()
                        .map(|action| button(id, action, foreground, model, cx)),
                ),
        )
        .into_any_element()
}

fn carry(
    model: &mut AppModel,
    carried: Carrier,
    grab: gpui::Point<gpui::Pixels>,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) {
    match carried {
        Carrier::Tab(carried) => model.begin_carry(carried, grab, window, cx),
        Carrier::Main => super::super::titlebar::begin_window_move(
            model,
            &super::super::titlebar::BeginWindowMove,
            window,
            cx,
        ),
    }
}

fn open_menu(
    id: PaneId,
    cx: &Context<AppModel>,
) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |model, event: &gpui::MouseDownEvent, window, cx| {
        cx.stop_propagation();
        model.focus_pane(id, cx);
        model.focus_active(window, cx);
        if let Some(pane) = model.terminal(&id) {
            let position = event.position;
            pane.view.update(cx, |_, cx| {
                cx.emit(super::super::terminal::pane::PaneEvent::ContextMenu(
                    position,
                ));
            });
        }
    })
}

fn handle(
    pane: &Pane,
    tab: &Tab,
    bell: bool,
    moves_window: bool,
    foreground: Hsla,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let id = pane.id;
    let m = model.metrics;
    let movable = tab.zoomed.is_none();
    let group = SharedString::from(format!("pane-handle-{id}"));
    let size = m.scaled(13.0);
    let hover = foreground.opacity(0.08);
    let title = title(pane, model, cx);
    let directory = directory(pane, &title, model, cx);
    div()
        .id(group.clone())
        .debug_selector(move || format!("pane-handle-{id}"))
        .group(group.clone())
        .flex()
        .flex_shrink()
        .items_center()
        .gap(m.spacing3())
        .min_w(px(0.0))
        .overflow_hidden()
        .h(m.control_medium())
        .ml(-m.spacing3())
        .px(m.spacing3())
        .rounded(m.radius_md())
        .when(movable, |handle| {
            handle
                .cursor(CursorStyle::OpenHand)
                .hover(move |style| style.bg(hover))
                .when(!moves_window, |handle| {
                    handle.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |model, event, window, cx| {
                            model.begin_pane_handle_drag(id, event, window, cx);
                        }),
                    )
                })
        })
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(size)
                .child(
                    div()
                        .flex()
                        .when(movable, |glyph| {
                            glyph.group_hover(group.clone(), |style| style.opacity(0.0))
                        })
                        .child(glyph(pane, bell, foreground, model, cx)),
                )
                .when(movable, |glyph| {
                    glyph.child(
                        svg()
                            .debug_selector(move || format!("pane-move-{id}"))
                            .absolute()
                            .inset_0()
                            .path(Icon::Move.path())
                            .size(size)
                            .text_color(foreground)
                            .opacity(0.0)
                            .group_hover(group, |style| style.opacity(1.0)),
                    )
                }),
        )
        .child({
            let selector = format!("pane-title-{id}-{title}");
            div()
                .debug_selector(move || selector.clone())
                .min_w(px(0.0))
                .truncate()
                .child(title)
        })
        .when_some(directory, |handle, directory| {
            let selector = format!("pane-directory-{id}-{directory}");
            handle.child(
                div()
                    .debug_selector(move || selector.clone())
                    .min_w(px(0.0))
                    .map(|mut path| {
                        path.style().flex_shrink = Some(1000.0);
                        path
                    })
                    .truncate()
                    .text_color(foreground.opacity(0.55))
                    .child(directory),
            )
        })
        .into_any_element()
}

fn directory(pane: &Pane, title: &str, model: &AppModel, cx: &App) -> Option<String> {
    model
        .terminal(&pane.id)?
        .view
        .read(cx)
        .header_directory(model.state.pane_home(pane.id).as_deref())
        .filter(|directory| !title.ends_with(directory.as_str()))
}

fn title(pane: &Pane, model: &AppModel, cx: &App) -> String {
    model
        .terminal(&pane.id)
        .and_then(|terminal| terminal.view.read(cx).header_title())
        .unwrap_or_else(|| model.pane_title(pane, cx).to_owned())
}

fn glyph(pane: &Pane, bell: bool, foreground: Hsla, model: &AppModel, cx: &App) -> AnyElement {
    let size = model.metrics.scaled(13.0);
    if let Some(page) = model.page_glyph(pane, size, foreground, cx) {
        return page;
    }
    let (icon, color) = match pane.content {
        PaneContent::Settings => (Icon::Settings, foreground),
        PaneContent::Servers => (Icon::Network, foreground),
        PaneContent::Browser(_) => (Icon::Globe, foreground),
        PaneContent::Webview(_) => (Icon::Puzzle, foreground),
        PaneContent::Terminal { .. } if bell => (Icon::Bell, model.theme.accent),
        PaneContent::Terminal { .. } if pane.proxy => (Icon::Network, model.theme.accent),
        PaneContent::Terminal { .. } => (Icon::Terminal, foreground),
    };
    super::super::tab_activity::pane_glyph(
        pane,
        model,
        size,
        IconGlyph::new(icon, size, color).into_any_element(),
    )
}

#[allow(
    clippy::too_many_lines,
    reason = "The pane header's available controls"
)]
fn actions(pane: &Pane, tab: &Tab, model: &AppModel) -> Vec<Action> {
    let mut actions = vec![
        Action {
            name: "split-right",
            icon: Icon::Columns,
            label: tr!("Split Right"),
            shortcut: Some(ShortcutId::SplitRight),
            perform: Perform::Active(|model, cx| model.split_pane(Direction::Right, cx)),
        },
        Action {
            name: "split-down",
            icon: Icon::Rows,
            label: tr!("Split Down"),
            shortcut: Some(ShortcutId::SplitDown),
            perform: Perform::Active(|model, cx| model.split_pane(Direction::Down, cx)),
        },
    ];
    if !tab.floating() && matches!(pane.content, PaneContent::Terminal { .. }) {
        actions.push(Action {
            name: "float",
            icon: Icon::Overlap,
            label: tr!("Float Pane"),
            shortcut: Some(ShortcutId::FloatPane),
            perform: Perform::Pane(|model, pane, cx| {
                model.float_pane(pane, muxy_app_core::FloatScope::Project, cx);
            }),
        });
    }
    if let Some(window) = tab.window.as_ref().filter(|window| window.is_floating()) {
        let everywhere =
            model.float_scope(window.id) == Some(muxy_app_core::FloatScope::AllProjects);
        let project = model
            .tab_project(tab.id)
            .map(|project| project.name.as_str())
            .unwrap_or_default();
        actions.push(Action {
            name: "float-scope",
            icon: if everywhere {
                Icon::Globe
            } else {
                Icon::Folder
            },
            label: if everywhere {
                tr!("Show Only in %@", project)
            } else {
                tr!("Show in All Projects")
            },
            shortcut: Some(if everywhere {
                ShortcutId::ShowFloatingTerminalInItsProject
            } else {
                ShortcutId::ShowFloatingTerminalInAllProjects
            }),
            perform: Perform::Pane(AppModel::toggle_pane_float_scope),
        });
        actions.push(Action {
            name: "minimize",
            icon: Icon::Minimize,
            label: tr!("Minimize"),
            shortcut: None,
            perform: Perform::Pane(AppModel::minimize_pane_float),
        });
    }
    if tab.detached() {
        actions.push(Action {
            name: "return",
            icon: Icon::AppWindow,
            label: if tab.floating() {
                tr!("Dock as Tab")
            } else {
                tr!("Move to Main Window")
            },
            shortcut: Some(if tab.floating() {
                ShortcutId::DockFloatingTerminal
            } else {
                ShortcutId::MoveTabToMainWindow
            }),
            perform: Perform::Pane(AppModel::return_pane_window),
        });
    }
    if tab.zoomed == Some(pane.id) {
        actions.push(Action {
            name: "restore",
            icon: Icon::Restore,
            label: tr!("Restore Pane"),
            shortcut: Some(ShortcutId::ToggleZoomPane),
            perform: Perform::Active(AppModel::toggle_zoom_pane),
        });
    } else if tab.layout.leaves().len() > 1 {
        actions.push(Action {
            name: "maximize",
            icon: Icon::Maximize,
            label: tr!("Maximize Pane"),
            shortcut: Some(ShortcutId::ToggleZoomPane),
            perform: Perform::Active(AppModel::toggle_zoom_pane),
        });
    }
    if !tab.pinned || tab.panes.len() > 1 {
        actions.push(Action {
            name: "close",
            icon: Icon::X,
            label: tr!("Close Pane"),
            shortcut: Some(ShortcutId::ClosePane),
            perform: Perform::Pane(AppModel::close_pane),
        });
    }
    actions
}

fn button(
    id: PaneId,
    action: Action,
    foreground: Hsla,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let tooltip = action.shortcut.map_or_else(
        || action.label.clone(),
        |shortcut| model.tooltip(action.label.clone(), shortcut),
    );
    let name = action.name;
    let perform = action.perform;
    let hover = foreground.opacity(0.12);
    super::super::titlebar::with_tooltip(
        div()
            .id(SharedString::from(format!("pane-{name}-{id}")))
            .debug_selector(move || format!("pane-{name}-{id}"))
            .role(Role::Button)
            .aria_label(action.label)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(m.control_small())
            .rounded(m.radius_sm())
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |model, _, window: &mut Window, cx| {
                cx.stop_propagation();
                perform.run(model, id, cx);
                model.focus_active(window, cx);
            }))
            .child(
                svg()
                    .path(action.icon.path())
                    .size(m.icon_md())
                    .text_color(foreground.opacity(0.55)),
            ),
        tooltip,
        model,
    )
    .into_any_element()
}
