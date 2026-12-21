use crate::l10n::tr;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    AnyElement, App, Decorations, FluentBuilder, IntoElement, MouseButton, Role, SharedString,
    Window,
};
use muxy_ui::theme::Metrics;
use muxy_ui::{
    Align, ClickInfo, Cursor, Identified, Justify, Length, Paint, Radius, Sides, Space, Stack,
};

const BUTTON_SIZE: f32 = 24.0;
const BUTTON_GAP: f32 = 4.0;
const GROUP_PADDING: f32 = 8.0;
const GROUP_MARGIN: f32 = 4.0;

pub(in crate::views) fn controls_width(window: &Window, metrics: Metrics) -> f32 {
    if !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return 0.0;
    }
    let capabilities = window.window_controls();
    let count = 1 + u8::from(capabilities.minimize) + u8::from(capabilities.maximize);
    f32::from(metrics.scaled(
        BUTTON_SIZE * f32::from(count)
            + BUTTON_GAP * f32::from(count - 1)
            + GROUP_PADDING * 2.0
            + GROUP_MARGIN,
    ))
}

pub(in crate::views) fn controls(
    window: &Window,
    style: &muxy_ui::Style,
    close: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Option<Stack<Identified>> {
    if !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return None;
    }
    let capabilities = window.window_controls();
    Some(
        Stack::new(style)
            .align(Align::Center)
            .id("window-controls")
            .test_selector(|| "window-controls".into())
            .fixed()
            .height(Length::FULL)
            .gap(Space::scaled(BUTTON_GAP))
            .margin(Sides::LEFT, Length::scaled(GROUP_MARGIN))
            .padding_on(Sides::HORIZONTAL, Space::scaled(GROUP_PADDING))
            .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_press(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when(capabilities.minimize, |controls| {
                controls.child(button(
                    "window-minimize",
                    tr!("Minimize"),
                    Icon::Minus,
                    style,
                    |_, window, _| window.minimize_window(),
                ))
            })
            .when(capabilities.maximize, |controls| {
                controls.child(button(
                    "window-maximize",
                    if window.is_maximized() {
                        tr!("Restore Window")
                    } else {
                        tr!("Maximize")
                    },
                    if window.is_maximized() {
                        Icon::WindowRestore
                    } else {
                        Icon::Square
                    },
                    style,
                    |_, window, _| window.zoom_window(),
                ))
            })
            .child(button(
                "window-close",
                tr!("Close Window"),
                Icon::X,
                style,
                close,
            )),
    )
}

fn button(
    id: &'static str,
    label: SharedString,
    icon: Icon,
    style: &muxy_ui::Style,
    action: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = &style.theme;
    let foreground = theme.fg;
    Stack::new(style)
        .align(Align::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .label(label.clone())
        .group(id)
        .test_selector(move || id.into())
        .fixed()
        .justify(Justify::Center)
        .size(Length::scaled(BUTTON_SIZE))
        .radius(Radius::FULL)
        .hover(|style| style.background(Paint::Hover))
        .cursor(Cursor::PointingHand)
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_press(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            action(event, window, cx);
        })
        .tooltip(label)
        .child(
            muxy_ui::components::IconGlyph::new(icon, style.metrics.scaled(16.0), theme.fg_muted)
                .hover_in_group(id, foreground),
        )
        .into_any_element()
}
