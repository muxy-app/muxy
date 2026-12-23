use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, App, Context, FluentBuilder, IntoElement, MouseButton, Pixels, Point, Window,
    point, px,
};
use muxy_ui::theme::Metrics;
use muxy_ui::{
    Align, BorderWidth, Direction, Identified, Justify, Length, Paint, PressInfo, Sides, Space,
    Stack, StackState, Style, controls::WindowDragArea, tabs,
};

use crate::l10n::tr;
use crate::model::AppModel;
use crate::views::tab_activity::{self, Status};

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
    let over = model.main_top_bar_hidden() && sidebar_width < navigation_width(model);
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
        .background(if model.sidebar_docks_expanded() || over {
            muxy_ui::color::transparent_black()
        } else {
            theme.bg
        })
        .when(!over, |bar| {
            bar.border_width(Sides::RIGHT, BorderWidth::Hairline)
                .border_paint(Paint::Border)
        })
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
                        tabs::title(&model.style(), "Muxy")
                            .flexible()
                            .text_paint(Paint::FgMuted),
                    )
                })
                .when(arrows, |bar| {
                    bar.child(arrow(model, false, cx))
                        .child(arrow(model, true, cx))
                })
                .when(model.tab_view(), |bar| {
                    bar.child(super::new_tab_list::button(model, cx))
                })
            } else {
                bar.justify(Justify::SpaceBetween)
                    .padding_on(Sides::LEFT, Space::px(f32::from(toggle_inset(m))))
                    .child(toggle)
                    .when(arrows || model.tab_view(), |bar| {
                        bar.child(
                            Stack::new(&model.style())
                                .align(Align::Center)
                                .gap(if model.tab_view() {
                                    Space::px(0.0)
                                } else {
                                    Space::S1
                                })
                                .when(arrows, |group| {
                                    group
                                        .child(arrow(model, false, cx))
                                        .child(arrow(model, true, cx))
                                })
                                .when(model.tab_view(), |group| {
                                    group.child(super::new_tab_list::button(model, cx))
                                }),
                        )
                    })
            }
        })
        .into_any_element()
}

fn sidebar_toggle(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let hidden = model.sidebar_width() <= 0.0 && !model.sidebar_peek_open();
    let status = if hidden {
        tab_activity::hidden_tabs_status(model)
    } else {
        Status::None
    };
    let color = match status {
        Status::Blocked => Some(model.theme.warning),
        Status::Progress(_) => Some(model.theme.danger),
        Status::Completed => Some(model.theme.accent),
        _ => None,
    };
    Stack::block(&model.style())
        .relative()
        .test_selector(|| "sidebar-toggle".into())
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            tabs::title_button(
                &model.style(),
                "toggle-sidebar",
                tr!("Toggle Sidebar"),
                Icon::Sidebar,
                Length::ICON_LG,
                true,
            )
            .tooltip(model.tooltip(tr!("Toggle Sidebar"), ShortcutId::ToggleSidebar))
            .when_some(
                tab_activity::activity_description(status),
                Stack::description,
            )
            .expanded(if model.appearance.sidebar_auto_hide {
                model.sidebar_peek_open()
            } else {
                model.sidebar_wide()
            })
            .on_accessible_click(cx.listener(|model, _, window, cx| {
                cx.stop_propagation();
                model.toggle_sidebar(window, cx);
            })),
        )
        .children(color.map(|color| {
            muxy_ui::activity::lamp(
                &model.style(),
                muxy_ui::activity::LampSize::ExtraSmall,
                color,
            )
            .test_selector(|| "sidebar-toggle-dot".into())
            .absolute()
            .top(Length::scaled(2.0))
            .right(Length::scaled(1.0))
        }))
}

pub(crate) fn traffic_light_position(metrics: Metrics, scale_factor: f32) -> Point<Pixels> {
    #[cfg(target_os = "macos")]
    let button_height = muxy_ui::traffic_lights::button_height();
    #[cfg(not(target_os = "macos"))]
    let button_height = 14.0;
    centered_traffic_lights(metrics, scale_factor, button_height)
}

fn centered_traffic_lights(
    metrics: Metrics,
    scale_factor: f32,
    button_height: f32,
) -> Point<Pixels> {
    let y = (f32::from(metrics.title_bar_height()) - button_height) / 2.0;
    point(px(9.0), px((y * scale_factor).round() / scale_factor))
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

pub(crate) fn navigation_width(model: &AppModel) -> f32 {
    let m = model.metrics;
    let arrows = model.appearance.top_bar_buttons_visible;
    let button = m.scaled(22.0);
    let plus = model.tab_view();
    let width = if cfg!(target_os = "linux") {
        m.sidebar_collapsed_width() + m.scaled(52.0) - if arrows { px(0.0) } else { button * 2.0 }
            + if plus { button } else { px(0.0) }
    } else {
        let buttons = match (arrows, plus) {
            (true, true) => m.spacing3() + button * 3.0,
            (true, false) => m.spacing4() + button * 2.0 + m.spacing1(),
            (false, true) => m.spacing3() + button,
            (false, false) => px(0.0),
        };
        toggle_inset(m) + button + buttons + m.spacing4()
    };
    f32::from(width)
}

fn arrow(model: &AppModel, forward: bool, cx: &mut Context<AppModel>) -> AnyElement {
    let enabled = model.can_navigate(forward);
    let (id, name, icon, shortcut) = if forward {
        (
            "nav-forward",
            tr!("Forward"),
            Icon::ChevronRight,
            ShortcutId::NavigateForward,
        )
    } else {
        (
            "nav-back",
            tr!("Back"),
            Icon::ChevronLeft,
            ShortcutId::NavigateBack,
        )
    };
    let tooltip = model.tooltip(name.clone(), shortcut);
    tabs::title_button(&model.style(), id, name, icon, Length::ICON_MD, enabled)
        .tooltip(tooltip)
        .on_click(cx.listener(move |model, _, _, cx| {
            cx.stop_propagation();
            if enabled {
                model.navigate(forward, cx);
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod traffic_light_tests {
    use super::*;
    use muxy_app_core::settings::InterfaceSize;

    #[test]
    fn traffic_lights_stay_centered_as_the_title_bar_grows() {
        for size in [
            InterfaceSize::Regular,
            InterfaceSize::Large,
            InterfaceSize::ExtraLarge,
            InterfaceSize::Huge,
        ] {
            let metrics = Metrics::new(size.multiplier());
            let center = f32::from(metrics.title_bar_height()) / 2.0;
            for button_height in [14.0, 16.0] {
                for scale_factor in [1.0, 2.0] {
                    let position = centered_traffic_lights(metrics, scale_factor, button_height);
                    let top = f32::from(position.y) * scale_factor;
                    assert!((top - top.round()).abs() < 0.001);
                    let lights = f32::from(position.y) + button_height / 2.0;
                    assert!((lights - center).abs() * scale_factor <= 0.501);
                }
            }
        }
    }
}
