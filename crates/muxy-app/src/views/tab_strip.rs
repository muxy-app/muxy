use muxy_core::shortcuts::ShortcutId;
pub(super) mod drag;

pub(crate) use drag::{TabDragState, TabDrop};

use muxy_app_core::{Tab, TabGroup, TabId, TabSide};
use muxy_ui::runtime::{
    AccessibleAction, AnyElement, Color, Context, FluentBuilder, IntoElement, MouseButton, Role,
    SharedString, Window,
};
use muxy_ui::{
    Align, Identified, Justify, Length, Paint, PressInfo, Sides, Space, Stack, Style, color,
};

use super::titlebar;
use crate::l10n::tr;
use crate::model::AppModel;
use crate::views::move_drag;
use muxy_ui::components::IconGlyph;
use muxy_ui::controls::IconButton;
use muxy_ui::icon::Icon;
use muxy_ui::tabs::{self, TabDrag, TabState};
use muxy_ui::{Measure, Scroll, ScrollAxis};

pub(crate) fn tab_strip(
    model: &AppModel,
    sidebar_width: f32,
    window: &Window,
    actions: (Stack, f32),
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let strip = titlebar::background(&model.style(), "tab-strip")
        .relative()
        .align(Align::Center)
        .height(Length::scaled(32.0))
        .fixed();
    let (actions, actions_width) = actions;
    let Some(project) = model
        .state
        .current_project()
        .filter(|project| project.status() != muxy_app_core::ProjectStatus::Missing)
    else {
        return strip
            .justify(Justify::End)
            .child(actions)
            .into_any_element();
    };
    let leading = (titlebar::navigation_width(model) - sidebar_width).max(0.0);
    let new_button = new_tab_button(None, model, cx);
    let new_tab_width = f32::from(model.metrics.control_medium() + model.metrics.spacing2() * 2.0);
    let available = (f32::from(titlebar::content_size(window).width)
        - sidebar_width
        - leading
        - actions_width
        - new_tab_width)
        .max(0.0);
    let count = u16::try_from(project.listed_tabs().count()).unwrap_or(u16::MAX);
    let ideal_width = available / f32::from(count.max(1));
    let width = ideal_width.clamp(min_tab_width(model), max_tab_width(model));
    let tabs: Vec<_> = project.listed_tabs().collect();
    let mut cells = tab_cells(project.id, &tabs, width, true, model, cx);
    let pinned_button = if ideal_width < min_tab_width(model) {
        Some(new_button)
    } else {
        cells = cells.child(new_button);
        None
    };
    strip
        .padding_on(Sides::LEFT, Space::px(leading))
        .child(
            Scroll::new(&model.style(), "tabs-scroll")
                .axis(ScrollAxis::Horizontal)
                .role(Role::TabList)
                .accessibility_id("tabs-scroll")
                .label(tr!("Tabs"))
                .test_selector(|| "tabs-scroll".into())
                .relative()
                .flexible()
                .min_width(Length::ZERO)
                .height(Length::FULL)
                .child(cells)
                .child(move_drag::zone(
                    &model.style(),
                    &model.move_drag.zones,
                    move_drag::Owner::Strip,
                    move_drag::ZoneKind::Strip(project.id),
                )),
        )
        .children(pinned_button)
        .child(actions)
        .into_any_element()
}

fn min_tab_width(model: &AppModel) -> f32 {
    f32::from(model.metrics.scaled(44.0))
}

fn max_tab_width(model: &AppModel) -> f32 {
    f32::from(model.metrics.scaled(200.0))
}

pub(crate) fn group_strip(
    group: &TabGroup,
    width: f32,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let Some(project) = model.state.current_project() else {
        return muxy_ui::empty();
    };
    let tabs: Vec<_> = group
        .tabs()
        .iter()
        .filter_map(|id| project.tabs.iter().find(|tab| tab.id == *id))
        .collect();
    let focused = model
        .active_tab()
        .is_some_and(|tab| group.tabs().contains(&tab));
    let count = u16::try_from(tabs.len()).unwrap_or(u16::MAX).max(1);
    let control_width = f32::from(model.metrics.control_medium() + model.metrics.spacing2() * 2.0);
    let cell_width = ((width - control_width) / f32::from(count))
        .clamp(min_tab_width(model), max_tab_width(model));
    let cells = tab_cells(project.id, &tabs, cell_width, focused, model, cx).child(new_tab_button(
        group.tabs().last().copied(),
        model,
        cx,
    ));
    let shown = group.selected();
    let strips = model.tab_drag.strips.clone();
    Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(move || format!("group-strip-{shown}"))
        .relative()
        .height(Length::scaled(32.0))
        .fixed()
        .background(Paint::Bg)
        .child(
            Scroll::new(
                &model.style(),
                SharedString::from(format!("group-tabs-{}", group.id())),
            )
            .axis(ScrollAxis::Horizontal)
            .role(Role::TabList)
            .label(tr!("Tabs"))
            .flexible()
            .min_width(Length::ZERO)
            .height(Length::FULL)
            .child(cells),
        )
        .child(move_drag::zone(
            &model.style(),
            &model.move_drag.zones,
            move_drag::Owner::Strip,
            move_drag::ZoneKind::Strip(project.id),
        ))
        .child(Measure::new(&model.style(), move |bounds| {
            strips.borrow_mut().push((shown, bounds));
        }))
        .into_any_element()
}

fn tab_cells(
    project: muxy_app_core::ProjectId,
    tabs: &[&Tab],
    width: f32,
    shortcuts: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack {
    let mut cells = Stack::new(&model.style())
        .align(Align::Center)
        .fixed()
        .height(Length::FULL);
    for (index, tab) in tabs.iter().enumerate() {
        cells = cells.child(
            Stack::block(&model.style())
                .relative()
                .fixed()
                .height(Length::FULL)
                .child(
                    Stack::block(&model.style())
                        .relative()
                        .left(model.tab_drag.slides.offset(tab.id))
                        .height(Length::FULL)
                        .child(tab_cell(tab, index, width, shortcuts, model, cx)),
                )
                .child(move_drag::zone(
                    &model.style(),
                    &model.move_drag.zones,
                    move_drag::Owner::Strip,
                    move_drag::ZoneKind::Tab {
                        project,
                        tab: tab.id,
                    },
                )),
        );
    }
    drag::measure_tabs(
        cells,
        tabs.iter().map(|tab| tab.id).collect(),
        model.tab_drag.cells.clone(),
        model.tab_drag.slides.clone(),
    )
}

pub(super) fn new_tab_button(
    anchor: Option<TabId>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let id = anchor.map_or_else(
        || SharedString::from("new-tab"),
        |anchor| SharedString::from(format!("new-tab-{anchor}")),
    );
    let tooltip = model.tooltip(tr!("New Tab"), ShortcutId::NewTab);
    IconButton::toolbar(&model.style(), id, tooltip, Icon::Plus)
        .label(tr!("New Tab"))
        .accessibility_id(if anchor.is_some() {
            "group-new-tab-button"
        } else {
            "new-tab-button"
        })
        .margin(Sides::LEFT, Space::S2)
        .test_selector(move || {
            if anchor.is_some() {
                "group-new-tab-button"
            } else {
                "new-tab-button"
            }
            .into()
        })
        .on_click(cx.listener(move |model, _, _, cx| {
            cx.stop_propagation();
            match anchor {
                Some(anchor) => model.new_tab_adjacent(anchor, TabSide::Right, cx),
                None => model.new_tab(cx),
            }
        }))
}

pub(super) fn existing_terminals_button(
    count: usize,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let Some(project) = model.state.current_project_id() else {
        return muxy_ui::empty();
    };
    let name = if count == 1 {
        tr!("1 Existing Terminal")
    } else {
        tr!("%lld Existing Terminals", count)
    };
    let tooltip = model.tooltip(name.clone(), ShortcutId::ExistingTerminals);
    IconButton::toolbar(
        &model.style(),
        "existing-terminals",
        tooltip,
        Icon::TerminalStack,
    )
    .label(name)
    .accessibility_id("existing-terminals-button")
    .test_selector(|| "existing-terminals-button".into())
    .on_click(cx.listener(move |model, _, _, cx| {
        cx.stop_propagation();
        model.open_session_picker(project, cx);
    }))
    .into_any_element()
}

pub(super) fn browser_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let name = tr!("Open Browser Tab");
    let tooltip = model.tooltip(name.clone(), ShortcutId::NewBrowserTab);
    IconButton::toolbar(&model.style(), "new-browser-tab", tooltip, Icon::Globe)
        .label(name)
        .accessibility_id("browser-button")
        .test_selector(|| "browser-button".into())
        .on_click(cx.listener(|model, _, _, cx| {
            cx.stop_propagation();
            model.new_browser_tab(cx);
        }))
        .into_any_element()
}

pub(super) fn settings_tooltip(model: &AppModel) -> SharedString {
    model.tooltip(tr!("Settings"), ShortcutId::OpenSettings)
}

pub(super) fn settings_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    IconButton::toolbar(
        &model.style(),
        "open-settings",
        settings_tooltip(model),
        Icon::Settings,
    )
    .label(tr!("Settings"))
    .accessibility_id("settings-button")
    .test_selector(|| "settings-button".into())
    .on_click(cx.listener(|model, _, window, cx| {
        cx.stop_propagation();
        model.open_settings(window, cx);
    }))
    .into_any_element()
}

pub(super) fn zoom_control(
    zoomed: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let label = if zoomed {
        tr!("Restore Pane")
    } else {
        tr!("Maximize Pane")
    };
    let tooltip = model.tooltip(label.clone(), ShortcutId::ToggleZoomPane);
    IconButton::toolbar(
        &model.style(),
        "toggle-zoom-pane",
        tooltip,
        if zoomed {
            Icon::Minimize
        } else {
            Icon::Maximize
        },
    )
    .label(label)
    .accessibility_id("toggle-zoom-pane")
    .test_selector(move || {
        if zoomed {
            "restore-pane"
        } else {
            "maximize-pane"
        }
        .into()
    })
    .on_click(cx.listener(|model, _, window, cx| {
        cx.stop_propagation();
        model.toggle_zoom_pane(cx);
        model.focus_active(window, cx);
    }))
    .into_any_element()
}

fn close_control(
    id: TabId,
    group: SharedString,
    titled: bool,
    shown: bool,
    style: &Style,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    tabs::close_button(style, format!("close-{id}"), group, titled, shown)
        .test_selector(|| "close-tab-button".into())
        .on_click(cx.listener(move |model, _, window, cx| {
            cx.stop_propagation();
            model.close_tab(id, cx);
            model.focus_active(window, cx);
        }))
}

#[allow(
    clippy::too_many_lines,
    reason = "Declarative tab cell and interaction layout"
)]
fn tab_cell(
    tab: &Tab,
    index: usize,
    width: f32,
    shortcuts: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let style = model.style();
    let pane = tab.displayed_pane(model.state.shown_pane(tab));
    let visible = model.visible_tabs();
    let active = visible.contains(&tab.id);
    let inactive_group = active
        && model.active_pane().is_some_and(|active| {
            visible
                .iter()
                .filter(|other| **other != tab.id)
                .filter_map(|other| model.tab(*other))
                .any(|other| other.panes.iter().any(|pane| pane.id == active))
        });
    let grouped = model
        .state
        .current_project()
        .is_some_and(|project| project.groups().is_some());
    let bell = tab.panes.iter().any(|pane| {
        model
            .terminal(&pane.id)
            .is_some_and(|pane| pane.view.read(cx).bell_flashing)
    });
    let title = model.webview_title(tab, cx).to_owned();
    let spoken = if title.is_empty() {
        tr!("Terminal").to_string()
    } else {
        title.clone()
    };
    let settings = pane.is_some_and(|pane| pane.content == muxy_app_core::PaneContent::Settings);
    let shows_title = width >= f32::from(style.metrics.scaled(80.0));
    let id = tab.id;
    let group = SharedString::from(format!("tab-{id}"));
    let close = close_control(
        id,
        group.clone(),
        shows_title,
        active && shows_title,
        &style,
        cx,
    );
    let status = super::tab_activity::tab_status(tab, model);
    let description = tab_description(tab.pinned, status, bell);
    let state = TabState {
        current: active,
        inactive_group,
        open: model.menu_opened_from(&group),
        drag: match model.tab_drag.lifted() {
            None => TabDrag::Idle,
            Some(lifted) if lifted == id => TabDrag::Lifted,
            Some(_) => TabDrag::Other,
        },
        tint: tint(tab),
    };
    let shortcut = ShortcutId::TABS
        .get(index)
        .filter(|_| shortcuts)
        .and_then(|id| model.shortcut_hints.label(*id, &model.settings.keymap));
    let size = style.metrics.icon_md();
    let glyph = if let Some(label) = shortcut {
        Stack::new(&style)
            .test_selector(move || format!("tab-shortcut-{index}"))
            .child(muxy_ui::shortcuts::KeyHint::new(&style, label, size))
            .into_any_element()
    } else {
        let glyph = if bell {
            Glyph::Bell
        } else if tab.pinned {
            Glyph::Pin
        } else if settings {
            Glyph::Settings
        } else if tab.uses_proxy() {
            Glyph::Proxy
        } else {
            Glyph::Terminal
        };
        let icon = tabs::tab_glyph(&style, group.clone(), state.emphasized(), |foreground| {
            model
                .webview_glyph(tab, size, foreground, cx)
                .unwrap_or_else(|| tab_glyph(glyph, foreground, model))
        });
        super::tab_activity::glyph(tab, model, size, icon)
    };
    tabs::tab(&style, group.clone(), spoken.clone(), width, state)
        .when_some(description, Stack::description)
        .on_accessible_action(
            AccessibleAction::Click,
            muxy_ui::accessibility::press(cx, move |model, window, cx| {
                model.select_tab(id, cx);
                model.focus_active(window, cx);
            }),
        )
        .test_selector(move || {
            if grouped {
                format!("group-tab-{id}")
            } else {
                format!("tab-cell-{index}")
            }
        })
        .occlude(cfg!(windows))
        .on_press(
            MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                cx.stop_propagation();
                model.open_tab_menu(id, event.position, window, cx);
            }),
        )
        .on_press(
            MouseButton::Left,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                cx.stop_propagation();
                model.begin_tab_drag(id, event.position, cx);
                model.select_tab(id, cx);
                model.focus_active(window, cx);
            }),
        )
        .on_click(cx.listener(move |model, _, window, cx| {
            cx.stop_propagation();
            model.select_tab(id, cx);
            model.focus_active(window, cx);
        }))
        .on_press(
            MouseButton::Middle,
            cx.listener(move |model, _, window, cx| {
                cx.stop_propagation();
                model.close_tab(id, cx);
                model.focus_active(window, cx);
            }),
        )
        .child(muxy_ui::accessibility::action(
            &style,
            SharedString::from(format!("tab-actions-{id}")),
            tr!("Actions for %@", &spoken),
            cx.listener(move |model, position, window, cx| {
                model.open_tab_menu(id, *position, window, cx);
            }),
        ))
        .when(!tab.pinned, |cell| {
            cell.child(muxy_ui::accessibility::action(
                &style,
                SharedString::from(format!("close-tab-{id}")),
                tr!("Close %@", &spoken),
                cx.listener(move |model, _, window, cx| {
                    model.close_tab(id, cx);
                    model.focus_active(window, cx);
                }),
            ))
        })
        .child(tabs::tab_label(
            &style,
            group,
            glyph,
            shows_title.then(|| title.into()),
            active,
            !tab.pinned,
        ))
        .when(!tab.pinned, |cell| cell.child(close))
}

pub(super) fn tint(tab: &Tab) -> Option<Color> {
    color::hex(tab.color.as_ref()?.as_str())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Glyph {
    Bell,
    Pin,
    Settings,
    Proxy,
    Terminal,
}

fn tab_glyph(glyph: Glyph, foreground: Color, model: &AppModel) -> AnyElement {
    let (icon, selector) = match glyph {
        Glyph::Bell => (Icon::Bell, "tab-bell"),
        Glyph::Pin => (Icon::Pin, "tab-pin"),
        Glyph::Settings => (Icon::Settings, "tab-settings"),
        Glyph::Proxy => (Icon::Network, "tab-proxy"),
        Glyph::Terminal => (Icon::Terminal, "tab-terminal"),
    };
    Stack::block(&model.style())
        .test_selector(move || selector.into())
        .child(IconGlyph::new(
            icon,
            model.metrics.scaled(14.0),
            if matches!(glyph, Glyph::Bell | Glyph::Proxy) {
                model.theme.accent
            } else {
                foreground
            },
        ))
        .into_any_element()
}

fn tab_description(
    pinned: bool,
    status: super::tab_activity::Status,
    bell: bool,
) -> Option<SharedString> {
    super::sidebar::describe([
        pinned.then(|| tr!("Pinned")),
        super::tab_activity::activity_description(status),
        bell.then(|| tr!("Bell")),
    ])
}
