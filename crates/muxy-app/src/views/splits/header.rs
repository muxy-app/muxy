use muxy_app_core::{Direction, Pane, PaneContent, PaneId, Tab};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::panel::PaneHeader;
use muxy_ui::runtime::{
    AnyElement, App, Color, Context, FluentBuilder, IntoElement, MouseButton, Pixels, SharedString,
    Window, px,
};
use muxy_ui::{
    Align, ClickInfo, Identified, Justify, Length, PressInfo, Radius, Responsive, Sides, Space,
    Stack, TextStyle,
};

use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::tab_windows::{Carrier, HeaderEdges};
use crate::views::menu::{Command, Item, MenuIcon};

const NAME_ROOM: f32 = 90.0;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Perform {
    Pane(fn(&mut AppModel, PaneId, &mut Context<AppModel>)),
    Active(fn(&mut AppModel, &mut Context<AppModel>)),
}

impl Perform {
    pub(crate) fn run(self, model: &mut AppModel, pane: PaneId, cx: &mut Context<AppModel>) {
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

pub(super) fn surface(pane: PaneId, model: &AppModel, cx: &App) -> PaneHeader {
    let (background, foreground) = model.terminal(&pane).map_or_else(
        || (model.theme.bg, model.theme.fg),
        |terminal| terminal.view.read(cx).header_colors(),
    );
    PaneHeader {
        background,
        foreground,
    }
}

pub(super) fn header(
    pane: &Pane,
    group: SharedString,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let id = pane.id;
    let window = model.surface();
    let owner = cx.entity();
    Stack::block(&model.style())
        .fixed()
        .width(Length::FULL)
        .height(model.metrics.title_bar_height())
        .child(Responsive::new(
            &model.style(),
            move |size, cx| {
                owner.update(cx, |model, cx| {
                    model.drawing(window, |model| fitted(id, size.width, group, model, cx))
                })
            },
            || (),
        ))
        .into_any_element()
}

fn fitted(
    id: PaneId,
    width: Pixels,
    group: SharedString,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let Some((tab, pane)) = model
        .state
        .pane_tab(id)
        .and_then(|tab| model.tab(tab))
        .and_then(|tab| Some((tab, tab.panes.iter().find(|pane| pane.id == id)?)))
    else {
        return Stack::block(&model.style()).into_any_element();
    };
    let m = model.metrics;
    let surface = surface(id, model, cx);
    let active = model.active_pane() == Some(id);
    let bell = model
        .terminal(&id)
        .is_some_and(|terminal| terminal.view.read(cx).bell_flashing);
    let zoomed = tab.zoomed == Some(id);
    let edges = model.header_edges(id, tab);
    let narrows = matches!(edges.carries, Some(Carrier::Main));
    let Fit {
        actions,
        hidden,
        start,
        covers_handle,
    } = fit(actions(pane, tab, model), width, edges, model);
    let count = u16::try_from(actions.len() + usize::from(!hidden.is_empty())).unwrap_or(u16::MAX);
    let shown = m.spacing4()
        + m.spacing4()
        + edges.trailing
        + m.control_small() * f32::from(count)
        + m.spacing2() * f32::from(count.saturating_sub(1));
    Stack::new(&model.style())
        .align(Align::Center)
        .id(SharedString::from(format!("pane-header-{id}")))
        .test_selector(move || format!("pane-header-{id}"))
        .gap(Space::S3)
        .relative()
        .width(Length::FULL)
        .clip(true)
        .height(m.title_bar_height())
        .padding_on(
            Sides::LEFT,
            Space::px(f32::from(m.spacing6() + edges.leading)),
        )
        .padding_on(
            Sides::RIGHT,
            Space::px(f32::from(if active && !narrows && !covers_handle {
                shown
            } else {
                m.spacing4() + edges.trailing
            })),
        )
        .when(!active && !covers_handle, |header| {
            header.group_hover(group.clone(), move |style| {
                style.padding_on(Sides::RIGHT, Space::px(f32::from(shown)))
            })
        })
        .background(surface.background)
        .when(zoomed && !narrows, |header| {
            header.radius_on(
                Sides::TOP,
                Radius::px(f32::from((m.radius_lg() - px(1.0)).max(px(0.0)))),
            )
        })
        .text_style(TextStyle::BODY)
        .text_paint(surface.foreground)
        .on_press(MouseButton::Left, press_header(id, edges, cx))
        .on_press(MouseButton::Right, open_menu(id, cx))
        .when(edges.carries.is_some(), |header| {
            header.on_click(cx.listener(|_, event: &ClickInfo, window, _| {
                if event.click_count == 2 {
                    window.zoom_window();
                }
            }))
        })
        .when(!(covers_handle && active), |header| {
            let handle = handle(pane, tab, bell, narrows, surface, model, cx);
            header.child(if covers_handle {
                handle.group_hover(group.clone(), |style| style.opacity(0.0))
            } else {
                handle
            })
        })
        .when(active && narrows, |header| {
            header.child(
                Stack::block(&model.style())
                    .width(shown - m.spacing4() - edges.trailing - m.spacing3())
                    .min_width(Length::ZERO)
                    .shrink(1.0),
            )
        })
        .child(
            action_row(id, start, edges, model)
                .opacity(if active { 1.0 } else { 0.0 })
                .group_hover(group, |style| style.opacity(1.0))
                .children(buttons(id, actions, hidden, surface, model, cx)),
        )
        .into_any_element()
}

fn action_row(id: PaneId, start: Pixels, edges: HeaderEdges, model: &AppModel) -> Stack {
    let m = model.metrics;
    Stack::new(&model.style())
        .test_selector(move || format!("pane-header-actions-{id}"))
        .absolute()
        .top(((m.title_bar_height() - m.control_small()) / 2.0).max(px(0.0)))
        .left(start)
        .right(m.spacing4() + edges.trailing)
        .height(m.control_small())
        .clip(true)
        .direction(muxy_ui::Direction::RowReverse)
        .wrap(true)
        .gap(Space::S2)
}

fn buttons(
    id: PaneId,
    actions: Vec<Action>,
    hidden: Vec<Action>,
    surface: PaneHeader,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> Vec<AnyElement> {
    let mut buttons: Vec<_> = actions
        .into_iter()
        .rev()
        .map(|action| button(id, action, surface, model, cx))
        .collect();
    if !hidden.is_empty() {
        buttons.push(more_button(id, hidden, surface, model, cx));
    }
    buttons
}

struct Fit {
    actions: Vec<Action>,
    hidden: Vec<Action>,
    start: Pixels,
    covers_handle: bool,
}

fn fit(mut actions: Vec<Action>, width: Pixels, edges: HeaderEdges, model: &AppModel) -> Fit {
    let m = model.metrics;
    let glyph_room = m.scaled(19.0);
    let glyph_end = if matches!(edges.carries, Some(Carrier::Main)) {
        glyph_room
    } else {
        px(0.0)
    };
    let beside_controls = edges.leading + edges.trailing > px(0.0);
    let room = width - m.spacing6() - m.spacing4() - edges.leading - edges.trailing;
    let one_button = beside_controls && room - glyph_end < m.control_small() * 2.0 + m.spacing2();
    let covers_handle = one_button && room - glyph_room < m.control_small();
    let hidden = if one_button {
        std::mem::take(&mut actions)
    } else {
        overflow(&mut actions, room, model)
    };
    let start = if covers_handle {
        edges.leading.max(m.spacing4())
    } else {
        m.spacing6() + edges.leading + glyph_end
    };
    Fit {
        actions,
        hidden,
        start,
        covers_handle,
    }
}

fn overflow(actions: &mut Vec<Action>, room: Pixels, model: &AppModel) -> Vec<Action> {
    let m = model.metrics;
    let room = room - m.scaled(NAME_ROOM);
    let button = m.control_small();
    let stride = button + m.spacing2();
    let mut slots = 2;
    let mut used = stride * 2.0 + button;
    while used <= room && slots < actions.len() {
        slots += 1;
        used += stride;
    }
    if actions.len() <= slots {
        return Vec::new();
    }
    actions.drain(..=actions.len() - slots).collect()
}

fn more_button(
    id: PaneId,
    hidden: Vec<Action>,
    surface: PaneHeader,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let source = SharedString::from(format!("pane-more-{id}"));
    let open = model.menu_opened_from(&source);
    surface
        .action(
            &model.style(),
            source.clone(),
            tr!("More Actions"),
            Icon::MoreVertical,
            open,
        )
        .test_selector(move || format!("pane-more-{id}"))
        .size(Length::CONTROL_SMALL)
        .on_click(cx.listener(move |model, event: &ClickInfo, window, cx| {
            cx.stop_propagation();
            model.focus_pane(id, cx);
            model.focus_active(window, cx);
            let items = hidden
                .iter()
                .map(|action| {
                    let command = Command::PaneAction(id, action.perform, action.shortcut);
                    Item::action(action.label.clone(), command).icon(MenuIcon::Glyph(action.icon))
                })
                .collect();
            model.open_menu_from(&source, items, event.position, window, cx);
        }))
        .tooltip(tr!("More Actions"))
        .into_any_element()
}

fn press_header(
    id: PaneId,
    edges: HeaderEdges,
    cx: &Context<AppModel>,
) -> impl Fn(&PressInfo, &mut Window, &mut App) + 'static {
    cx.listener(move |model, event: &PressInfo, window, cx| {
        model.focus_pane(id, cx);
        model.focus_active(window, cx);
        if let Some(carried) = edges.carries
            && event.click_count == 1
        {
            carry(model, carried, window, cx);
        } else if let Some(float) = edges.floats {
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
        }
    })
}

fn carry(model: &mut AppModel, carried: Carrier, window: &mut Window, cx: &mut Context<AppModel>) {
    match carried {
        Carrier::Tab(carried) => model.begin_tab_window_move(carried, window),
        Carrier::Main => {
            let start = super::super::titlebar::BeginWindowMove;
            super::super::titlebar::begin_window_move(model, &start, window, cx);
        }
    }
}

fn open_menu(
    id: PaneId,
    cx: &Context<AppModel>,
) -> impl Fn(&PressInfo, &mut Window, &mut App) + 'static {
    cx.listener(move |model, event: &PressInfo, window, cx| {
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
    narrows: bool,
    surface: PaneHeader,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> Stack<Identified> {
    let id = pane.id;
    let m = model.metrics;
    let foreground = surface.foreground;
    let movable = tab.zoomed.is_none();
    let group = SharedString::from(format!("pane-handle-{id}"));
    let size = m.scaled(13.0);
    let title = title(pane, model, cx);
    let directory = directory(pane, &title, model, cx);
    surface
        .handle(&model.style(), group.clone(), movable)
        .test_selector(move || format!("pane-handle-{id}"))
        .group(group.clone())
        .shrink(if narrows { 1000. } else { 1. })
        .gap(Space::S3)
        .min_width(if narrows {
            Length::from(size + m.spacing3() * 2.0)
        } else {
            Length::ZERO
        })
        .clip(true)
        .margin(Sides::LEFT, -m.spacing3())
        .when(movable, |handle| {
            handle.on_press(
                MouseButton::Left,
                cx.listener(move |model, event, window, cx| {
                    model.begin_pane_handle_drag(id, event, window, cx);
                }),
            )
        })
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .relative()
                .fixed()
                .justify(Justify::Center)
                .size(size)
                .child(
                    Stack::new(&model.style())
                        .when(movable, |glyph| {
                            glyph.group_hover(group.clone(), |style| style.opacity(0.0))
                        })
                        .child(glyph(pane, bell, foreground, model, cx)),
                )
                .when(movable, |glyph| {
                    glyph.child(
                        muxy_ui::Image::icon(&model.style(), Icon::Move, foreground)
                            .size(size)
                            .into_element()
                            .test_selector(move || format!("pane-move-{id}"))
                            .absolute()
                            .inset(Sides::ALL, Length::ZERO)
                            .opacity(0.0)
                            .group_hover(group, |style| style.opacity(1.0)),
                    )
                }),
        )
        .child({
            let selector = format!("pane-title-{id}-{title}");
            readable(format!("pane-title-{id}"), title, model, cx)
                .test_selector(move || selector.clone())
        })
        .when_some(directory, |handle, directory| {
            let selector = format!("pane-directory-{id}-{directory}");
            handle.child(
                readable(format!("pane-directory-{id}"), directory, model, cx)
                    .test_selector(move || selector.clone())
                    .shrink(1000.0)
                    .text_paint(surface.muted(&model.theme)),
            )
        })
}

fn readable(id: String, text: String, model: &AppModel, cx: &App) -> Stack<Identified> {
    let style = &model.style();
    let truncation = model.truncations.of(id.clone());
    let tooltip =
        (!model.hides_name_tooltips(cx)).then(|| truncation.tooltip(text.clone().into(), style));
    Stack::block(style)
        .id(SharedString::from(id))
        .relative()
        .min_width(Length::ZERO)
        .truncate()
        .when_some(tooltip, Stack::tooltip_view)
        .child(text.clone())
        .child(truncation.watch(style, text))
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

fn glyph(pane: &Pane, bell: bool, foreground: Color, model: &AppModel, cx: &App) -> AnyElement {
    let size = model.metrics.scaled(13.0);
    if let Some(page) = model.page_glyph(pane, size, foreground, cx) {
        return page;
    }
    let (icon, color) = match pane.content {
        PaneContent::Settings => (Icon::Settings, foreground),
        PaneContent::Servers => (Icon::Servers, foreground),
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
            icon: Icon::Layers,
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
            .map_or_default(|project| project.name.as_str());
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
            icon: Icon::Minus,
            label: tr!("Minimize"),
            shortcut: None,
            perform: Perform::Pane(AppModel::minimize_pane_float),
        });
    }
    if tab.detached() {
        actions.push(Action {
            name: "return",
            icon: Icon::Window,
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
            icon: Icon::Minimize,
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
    surface: PaneHeader,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let tooltip = action.shortcut.map_or_else(
        || action.label.clone(),
        |shortcut| model.tooltip(action.label.clone(), shortcut),
    );
    let name = action.name;
    let perform = action.perform;
    let element = SharedString::from(format!("pane-{name}-{id}"));
    surface
        .action(&model.style(), element, action.label, action.icon, false)
        .test_selector(move || format!("pane-{name}-{id}"))
        .size(Length::CONTROL_SMALL)
        .on_click(cx.listener(move |model, _, window: &mut Window, cx| {
            cx.stop_propagation();
            perform.run(model, id, cx);
            model.focus_active(window, cx);
        }))
        .tooltip(tooltip)
        .into_any_element()
}
