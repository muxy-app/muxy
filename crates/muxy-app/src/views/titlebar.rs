use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, Div, ElementId, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Role, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window, div, point, px,
};
use muxy_app_core::settings::AppLayout;
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::theme::Metrics;
use muxy_ui::tr;

use crate::model::AppModel;

#[cfg(target_os = "linux")]
pub(crate) mod frame;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;

pub(crate) fn content_size(window: &Window) -> gpui::Size<Pixels> {
    #[cfg(target_os = "linux")]
    return frame::bounds(window).size;
    #[cfg(not(target_os = "linux"))]
    window.viewport_size()
}

pub(crate) fn overlay(element: impl IntoElement, window: &Window) -> AnyElement {
    #[cfg(target_os = "linux")]
    return frame::overlay(element, window);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        element.into_any_element()
    }
}

pub(super) fn top_corners<T: Styled>(element: T, window: &Window, left: bool, right: bool) -> T {
    #[cfg(target_os = "linux")]
    return frame::top_corners(element, window, left, right);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, left, right);
        element
    }
}

pub(super) fn actions(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> (Div, f32) {
    #[cfg(target_os = "macos")]
    let _ = window;
    let project = model.state.current_project();
    let buttons = model.appearance.top_bar_buttons_visible;
    let available = buttons
        && project
            .is_some_and(|project| project.status() == muxy_app_core::ProjectStatus::Available);
    let existing_count = if available {
        model.existing_terminal_count()
    } else {
        0
    };
    let browser = available && model.browser_enabled();
    let layouts = available && model.has_project_layouts();
    let zoom_tab = project.and_then(|project| {
        project.tabs.iter().find(|tab| {
            available
                && !model.appearance.pane_headers
                && Some(tab.id) == model.active_tab()
                && (tab.zoomed.is_some() || tab.panes.len() > 1)
        })
    });
    let settings = model.settings_button_in_top_bar();
    let rail = super::rail::toggle(model, cx);
    let controls = u8::from(buttons)
        + u8::from(settings)
        + u8::from(rail.is_some())
        + u8::from(existing_count > 0)
        + u8::from(browser)
        + u8::from(zoom_tab.is_some())
        + u8::from(layouts);
    let mut width = f32::from(controls)
        * f32::from(model.metrics.control_medium() + model.metrics.spacing2())
        + model.extension_toolbar_width();
    let project_apps = super::project_apps::control(model, cx).map(|(control, used)| {
        width += used;
        control
    });
    let bar = div()
        .debug_selector(|| "titlebar-actions".into())
        .flex()
        .flex_none()
        .items_center()
        .when(!cfg!(target_os = "macos"), Styled::h_full)
        .children(project_apps)
        .when(existing_count > 0, |bar| {
            bar.child(super::tab_strip::existing_terminals_button(
                existing_count,
                model,
                cx,
            ))
        })
        .when(browser, |bar| {
            bar.child(super::tab_strip::browser_button(model, cx))
        })
        .when_some(zoom_tab, |bar, tab| {
            bar.child(super::tab_strip::zoom_control(
                tab.zoomed.is_some(),
                model,
                cx,
            ))
        })
        .when_some(
            layouts.then(|| project.map(|project| project.id)).flatten(),
            |bar, project| bar.child(super::project_layouts::button(project, model, cx)),
        )
        .child(model.extension_toolbar(cx))
        .when(buttons, |bar| {
            bar.child(super::agent_sessions::button(model, cx))
        })
        .when(settings, |bar| {
            bar.child(super::tab_strip::settings_button(model, cx))
        })
        .children(rail);
    #[cfg(target_os = "linux")]
    if let Some(controls) = linux::controls(
        window,
        &model.theme,
        model.metrics,
        cx.listener(|model, _, _, cx| model.quit(cx)),
    ) {
        return (
            bar.child(controls.border_l_1().border_color(model.theme.border)),
            width + linux::controls_width(window, model.metrics) + 1.0,
        );
    }
    #[cfg(windows)]
    return (
        bar.child(windows::controls(window, &model.theme).ml(model.metrics.spacing2())),
        width + windows::controls_width() + f32::from(model.metrics.spacing2()),
    );
    #[cfg(not(windows))]
    (bar, width)
}

#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = muxy, no_json)]
pub(crate) struct BeginWindowMove;

pub(crate) fn begin_window_move(
    model: &mut AppModel,
    _: &BeginWindowMove,
    window: &mut Window,
    _: &mut Context<AppModel>,
) {
    #[cfg(target_os = "macos")]
    let _ = &window;
    if !model.window_can_move() {
        return;
    }
    #[cfg(test)]
    {
        model.window_moves_begun += 1;
    }
    #[cfg(target_os = "macos")]
    if let Some(drag) = &model.window_drag {
        drag.begin();
    }
    #[cfg(not(target_os = "macos"))]
    start_window_move(window);
}

#[cfg(not(target_os = "macos"))]
fn start_window_move(window: &Window) {
    #[cfg(not(test))]
    window.start_window_move();
    #[cfg(test)]
    let _ = window;
}

#[cfg(windows)]
pub(crate) fn background(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .window_control_area(gpui::WindowControlArea::Drag)
        .occlude()
}

#[cfg(not(windows))]
pub(crate) fn background(id: &'static str) -> Stateful<Div> {
    background_with(id, |_, window, cx| {
        window.dispatch_action(Box::new(BeginWindowMove), cx);
    })
}

pub(crate) fn background_with(
    id: &'static str,
    begin_move: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let background = div()
        .id(id)
        .debug_selector(move || id.into())
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            if event.click_count == 1 {
                begin_move(event, window, cx);
            }
        })
        .on_click(background_click);
    #[cfg(target_os = "linux")]
    let background = background.on_mouse_down(MouseButton::Right, |event, window, cx| {
        cx.stop_propagation();
        if window.window_controls().window_menu {
            window.show_window_menu(event.position);
        }
    });
    background
}

fn background_click(event: &gpui::ClickEvent, window: &mut Window, cx: &mut App) {
    if event.click_count() == 2 {
        cx.stop_propagation();
        window.dispatch_action(Box::new(super::workspace::Zoom), cx);
    }
}

pub(crate) fn action_button(
    id: impl Into<ElementId>,
    tooltip: impl Into<SharedString>,
    model: &AppModel,
) -> Stateful<Div> {
    let m = model.metrics;
    let hover = model.theme.hover;
    let tooltip = tooltip.into();
    with_tooltip(
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(tooltip.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(m.control_medium())
            .mr(m.spacing2())
            .rounded(m.radius_sm())
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
        tooltip,
        model,
    )
}

pub(super) fn with_tooltip(
    element: Stateful<Div>,
    tooltip: impl Into<SharedString>,
    model: &AppModel,
) -> Stateful<Div> {
    element.tooltip(muxy_ui::components::tooltip(tooltip, &model.theme))
}

pub(super) fn icon_button(
    id: impl Into<ElementId>,
    icon: Icon,
    tooltip: impl Into<SharedString>,
    model: &AppModel,
) -> Stateful<Div> {
    action_button(id, tooltip, model).child(IconGlyph::new(
        icon,
        model.metrics.icon_md(),
        model.theme.fg_muted,
    ))
}

pub(crate) fn navigation(
    model: &AppModel,
    sidebar_width: f32,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let toggle = sidebar_toggle(model, cx);
    let arrows = model.appearance.top_bar_buttons_visible;
    let floating = model.main_top_bar_hidden() && sidebar_width < navigation_width(model);
    background("titlebar-navigation")
        .occlude()
        .absolute()
        .top_0()
        .left_0()
        .w(px(sidebar_width.max(navigation_width(model))))
        .h(m.title_bar_height())
        .flex()
        .items_center()
        .justify_end()
        .pr(m.spacing4())
        .bg(if model.sidebar_docks_expanded() || floating {
            gpui::transparent_black()
        } else {
            theme.bg
        })
        .when(!floating, |bar| bar.border_r_1().border_color(theme.border))
        .map(|bar| top_corners(bar, window, true, false))
        .map(|bar| {
            if cfg!(target_os = "linux") {
                bar.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(m.sidebar_collapsed_width())
                        .child(toggle),
                )
                .when(model.sidebar_docks_expanded(), |bar| {
                    bar.child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(m.font_body())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.fg_muted)
                            .child("Muxy"),
                    )
                })
                .when(arrows, |bar| {
                    bar.child(arrow(model, false, cx))
                        .child(arrow(model, true, cx))
                })
                .children(new_project_button(model, cx))
            } else {
                bar.justify_between()
                    .pl(toggle_inset(m))
                    .child(toggle)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(m.spacing1())
                            .when(arrows, |group| {
                                group
                                    .child(arrow(model, false, cx))
                                    .child(arrow(model, true, cx))
                            })
                            .children(new_project_button(model, cx)),
                    )
            }
        })
        .into_any_element()
}

fn new_project_shown(model: &AppModel) -> bool {
    model.appearance.layout == AppLayout::TabFocused
}

fn new_project_button(model: &AppModel, cx: &mut Context<AppModel>) -> Option<Div> {
    if !new_project_shown(model) {
        return None;
    }
    let m = model.metrics;
    let theme = &model.theme;
    Some(
        div()
            .debug_selector(|| "titlebar-new-project".into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                muxy_ui::components::IconButton::new(
                    "titlebar-new-project",
                    tr!("New Project"),
                    Icon::Plus,
                    m.font_body(),
                    m.scaled(22.0),
                    theme.fg_muted,
                    theme.fg,
                )
                .shortcut(model.shortcut_label(ShortcutId::NewHomeTab))
                .tooltip(theme)
                .on_click(cx.listener(|model, _, window, cx| {
                    cx.stop_propagation();
                    if model.new_project_in_home(cx).is_some() {
                        model.focus_active(window, cx);
                    }
                })),
            ),
    )
}

fn sidebar_toggle(model: &AppModel, cx: &mut Context<AppModel>) -> Div {
    let m = model.metrics;
    let theme = &model.theme;
    div()
        .debug_selector(|| "sidebar-toggle".into())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            muxy_ui::components::IconButton::new(
                "toggle-sidebar",
                tr!("Toggle Sidebar"),
                Icon::PanelLeft,
                m.font_body(),
                m.scaled(22.0),
                theme.fg_muted,
                theme.fg,
            )
            .expanded(if model.appearance.sidebar_auto_hide {
                model.sidebar_peek_open()
            } else {
                model.appearance.sidebar_expanded
            })
            .tooltip(theme)
            .shortcut(model.shortcut_label(ShortcutId::ToggleSidebar))
            .on_click(cx.listener(|model, _, window, cx| {
                cx.stop_propagation();
                model.toggle_sidebar(window, cx);
            })),
        )
}

pub(crate) fn traffic_light_position(metrics: Metrics, scale_factor: f32) -> Point<Pixels> {
    const INSET: f32 = 9.0;
    let growth = metrics.title_bar_height() - Metrics::new(1.0).title_bar_height();
    let y = INSET + f32::from(growth) / 2.0;
    point(px(INSET), px((y * scale_factor).round() / scale_factor))
}

pub(crate) fn initial_traffic_lights(
    appearance: &muxy_app_core::settings::Appearance,
) -> Point<Pixels> {
    traffic_light_position(Metrics::new(appearance.interface_size.multiplier()), 1.0)
}

fn toggle_inset(m: Metrics) -> Pixels {
    if cfg!(target_os = "macos") {
        m.traffic_light_width() + m.spacing4()
    } else {
        m.spacing4()
    }
}

pub(crate) fn navigation_width(model: &AppModel) -> f32 {
    let m = model.metrics;
    let arrows = model.appearance.top_bar_buttons_visible;
    let button = m.scaled(22.0);
    let plus = if new_project_shown(model) {
        button + m.spacing1()
    } else {
        px(0.0)
    };
    let width = if cfg!(target_os = "linux") {
        m.sidebar_collapsed_width() + m.scaled(52.0) + plus
            - if arrows { px(0.0) } else { button * 2.0 }
    } else {
        let arrows = if arrows {
            m.spacing4() + button * 2.0 + m.spacing1()
        } else if new_project_shown(model) {
            m.spacing4() - m.spacing1()
        } else {
            px(0.0)
        };
        toggle_inset(m) + button + arrows + plus + m.spacing4()
    };
    f32::from(width)
}

fn arrow(model: &AppModel, forward: bool, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let enabled = model.can_navigate(forward);
    let id = if forward { "nav-forward" } else { "nav-back" };
    let color = if enabled {
        theme.fg_muted
    } else {
        gpui::Hsla {
            a: theme.fg_muted.a * 0.35,
            ..theme.fg_muted
        }
    };
    let glyph = IconGlyph::new(
        if forward {
            Icon::ChevronRight
        } else {
            Icon::ChevronLeft
        },
        m.font_body(),
        color,
    );
    let arrow = div()
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(if forward { tr!("Forward") } else { tr!("Back") })
        .aria_disabled(!enabled)
        .debug_selector(move || id.into())
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(m.scaled(22.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let arrow = with_tooltip(
        arrow,
        if forward {
            model.tooltip(tr!("Forward"), ShortcutId::NavigateForward)
        } else {
            model.tooltip(tr!("Back"), ShortcutId::NavigateBack)
        },
        model,
    );
    if enabled {
        arrow
            .cursor_pointer()
            .on_click(cx.listener(move |model, _, _, cx| {
                cx.stop_propagation();
                model.navigate(forward, cx);
            }))
            .child(glyph.hover_in_group(id, theme.fg))
            .into_any_element()
    } else {
        arrow
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(glyph)
            .into_any_element()
    }
}

#[cfg(test)]
mod traffic_light_tests {
    use super::*;

    #[test]
    fn traffic_lights_stay_centered_as_the_title_bar_grows() {
        for (multiplier, scale_factor, y) in [
            (1.0, 2.0, 9.0),
            (1.12, 2.0, 11.0),
            (1.24, 2.0, 13.0),
            (1.40, 2.0, 15.5),
            (1.40, 1.0, 15.0),
        ] {
            assert_eq!(
                traffic_light_position(Metrics::new(multiplier), scale_factor),
                point(px(9.0), px(y)),
            );
        }
    }
}
