use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, App, Color, Context, FluentBuilder, IntoElement, MouseButton, Pixels, Point,
    Role, Window, point, px,
};
use muxy_ui::theme::Metrics;
use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, Identified, Justify, Length, Paint, PressInfo, Sides,
    Space, Stack, StackState, Style, TextStyle,
    controls::{Glyph, IconButton, WindowDragArea},
};

use crate::l10n::tr;
use crate::model::AppModel;

#[cfg(target_os = "linux")]
pub(crate) mod frame;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;

pub(crate) fn content_size(window: &Window) -> runtime::Size<Pixels> {
    #[cfg(target_os = "linux")]
    return frame::bounds(window).size;
    #[cfg(not(target_os = "linux"))]
    window.viewport_size()
}

pub(crate) fn overlay(style: &Style, element: impl IntoElement, window: &Window) -> AnyElement {
    #[cfg(target_os = "linux")]
    return frame::overlay(style, element, window);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (style, window);
        element.into_any_element()
    }
}

pub(super) fn top_corners<S: StackState>(
    element: Stack<S>,
    window: &Window,
    left: bool,
    right: bool,
) -> Stack<S> {
    #[cfg(target_os = "linux")]
    return frame::top_corners(element, window, left, right);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, left, right);
        element
    }
}

pub(super) fn actions(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> (Stack, f32) {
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
    let bar = Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(|| "titlebar-actions".into())
        .fixed()
        .when(!cfg!(target_os = "macos"), |row| row.height(Length::FULL))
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
        &model.style(),
        cx.listener(|model, _, _, cx| model.quit(cx)),
    ) {
        return (
            bar.child(
                controls
                    .border_width(Sides::LEFT, BorderWidth::Hairline)
                    .border_paint(Paint::Border),
            ),
            width + linux::controls_width(window, model.metrics) + 1.0,
        );
    }
    #[cfg(windows)]
    return (
        bar.child(windows::controls(window, &model.style()).margin(Sides::LEFT, Space::S2)),
        width + windows::controls_width() + f32::from(model.metrics.spacing2()),
    );
    #[cfg(not(windows))]
    (bar, width)
}

#[derive(Clone, PartialEq, Debug, muxy_ui::Action)]
#[action(namespace = muxy, no_json)]
pub(crate) struct BeginWindowMove;

pub(crate) fn begin_window_move(
    model: &mut AppModel,
    _: &BeginWindowMove,
    window: &mut Window,
    _: &mut Context<AppModel>,
) {
    if let crate::model::tab_windows::Surface::Tab(id) = model.surface_of(window) {
        model.begin_tab_window_move(id, window);
        return;
    }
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
pub(crate) fn start_window_move(window: &Window) {
    #[cfg(not(test))]
    window.start_window_move();
    #[cfg(test)]
    let _ = window;
}

#[cfg(windows)]
pub(crate) fn background(style: &Style, id: &'static str) -> Stack<Identified> {
    Stack::new(style)
        .id(id)
        .test_selector(move || id.into())
        .window_control_area(runtime::WindowControlArea::Drag)
        .occlude(true)
}

#[cfg(not(windows))]
pub(crate) fn background(style: &Style, id: &'static str) -> Stack<Identified> {
    background_with(style, id, |_, window, cx| {
        window.dispatch_action(Box::new(BeginWindowMove), cx);
    })
}

pub(crate) fn background_with(
    style: &Style,
    id: &'static str,
    begin_move: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    WindowDragArea::new(style, id)
        .on_drag(begin_move, super::workspace::Zoom)
        .flex_layout(Direction::Row)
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
    background(&model.style(), "titlebar-navigation")
        .occlude(true)
        .absolute()
        .top(Length::ZERO)
        .left(Length::ZERO)
        .width(px(sidebar_width.max(navigation_width(model))))
        .height(m.title_bar_height())
        .align(Align::Center)
        .justify(Justify::End)
        .padding_on(Sides::RIGHT, Space::S4)
        .background(if model.sidebar_docks_expanded() {
            muxy_ui::color::transparent_black()
        } else {
            theme.bg
        })
        .border_width(Sides::RIGHT, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .map(|bar| top_corners(bar, window, true, false))
        .map(|bar| {
            if cfg!(target_os = "linux") {
                bar.child(
                    Stack::new(&model.style())
                        .align(Align::Center)
                        .fixed()
                        .justify(Justify::Center)
                        .width(m.sidebar_collapsed_width())
                        .child(toggle),
                )
                .when(model.sidebar_docks_expanded(), |bar| {
                    bar.child(
                        Stack::block(&model.style())
                            .flexible()
                            .min_width(Length::ZERO)
                            .truncate()
                            .text_style(TextStyle::BODY.weight(runtime::FontWeight::SEMIBOLD))
                            .text_paint(Paint::FgMuted)
                            .child("Muxy"),
                    )
                })
                .when(arrows, |bar| {
                    bar.child(arrow(model, false, cx))
                        .child(arrow(model, true, cx))
                })
            } else {
                bar.justify(Justify::SpaceBetween)
                    .padding_on(Sides::LEFT, Space::px(f32::from(toggle_inset(m))))
                    .child(toggle)
                    .when(arrows, |bar| {
                        bar.child(
                            Stack::new(&model.style())
                                .align(Align::Center)
                                .gap(Space::S1)
                                .child(arrow(model, false, cx))
                                .child(arrow(model, true, cx)),
                        )
                    })
            }
        })
        .into_any_element()
}

fn sidebar_toggle(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    Stack::block(&model.style())
        .test_selector(|| "sidebar-toggle".into())
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            IconButton::glyph(
                &model.style(),
                "toggle-sidebar",
                tr!("Toggle Sidebar"),
                Glyph::new(Icon::Sidebar, Length::ICON_LG),
                Length::scaled(22.0),
                model.shortcut_label(ShortcutId::ToggleSidebar),
            )
            .expanded(if model.appearance.sidebar_auto_hide {
                model.sidebar_peek_open()
            } else {
                model.appearance.sidebar_expanded
            })
            .on_accessible_click(cx.listener(|model, _, window, cx| {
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
        m.traffic_light_width()
    } else {
        m.spacing4()
    }
}

pub(super) fn navigation_width(model: &AppModel) -> f32 {
    let m = model.metrics;
    let arrows = model.appearance.top_bar_buttons_visible;
    let button = m.scaled(22.0);
    let width = if cfg!(target_os = "linux") {
        m.sidebar_collapsed_width() + m.scaled(52.0) - if arrows { px(0.0) } else { button * 2.0 }
    } else {
        let arrows = if arrows {
            m.spacing4() + button * 2.0 + m.spacing1()
        } else {
            px(0.0)
        };
        toggle_inset(m) + button + arrows + m.spacing4()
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
        Color {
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
        m.icon_md(),
        color,
    );
    let arrow = Stack::new(&model.style())
        .align(Align::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .label(if forward { tr!("Forward") } else { tr!("Back") })
        .disabled(!enabled)
        .test_selector(move || id.into())
        .group(id)
        .fixed()
        .justify(Justify::Center)
        .size(Length::scaled(22.0))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let arrow = arrow.tooltip(if forward {
        model.tooltip(tr!("Forward"), ShortcutId::NavigateForward)
    } else {
        model.tooltip(tr!("Back"), ShortcutId::NavigateBack)
    });
    if enabled {
        arrow
            .cursor(Cursor::PointingHand)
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
