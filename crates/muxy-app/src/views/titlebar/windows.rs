use gpui::{Div, InteractiveElement, ParentElement, Rgba, Stateful, Styled, div, rgb, svg};
use muxy_ui::components::h_flex;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{IntoElement, Window, WindowControlArea, px};
use muxy_ui::theme::Theme;

const BUTTON_WIDTH: f32 = 46.0;
const CLOSE_HOVER: u32 = 0x00c4_2b1c;

pub(in crate::views) fn controls_width() -> f32 {
    BUTTON_WIDTH * 3.0
}

pub(in crate::views) fn controls(window: &Window, theme: &Theme) -> Stateful<Div> {
    let maximize = if window.is_maximized() {
        Icon::WindowRestore
    } else {
        Icon::Square
    };
    div()
        .id("window-controls")
        .debug_selector(|| "window-controls".into())
        .occlude()
        .flex()
        .flex_none()
        .h_full()
        .child(button(
            "window-minimize",
            Icon::Minus,
            WindowControlArea::Min,
            theme.hover.into(),
            theme,
        ))
        .child(button(
            "window-maximize",
            maximize,
            WindowControlArea::Max,
            theme.hover.into(),
            theme,
        ))
        .child(button(
            "window-close",
            Icon::X,
            WindowControlArea::Close,
            rgb(CLOSE_HOVER),
            theme,
        ))
}

fn button(
    id: &'static str,
    icon: Icon,
    area: WindowControlArea,
    hover: Rgba,
    theme: &Theme,
) -> impl IntoElement {
    let foreground = theme.fg;
    let hover_foreground = if area == WindowControlArea::Close {
        muxy_ui::color::white()
    } else {
        foreground
    };
    h_flex()
        .id(id)
        .group(id)
        .debug_selector(move || id.into())
        .window_control_area(area)
        .flex_none()
        .justify_center()
        .w(px(BUTTON_WIDTH))
        .h_full()
        .hover(move |style| style.bg(hover))
        .child(
            svg()
                .path(icon.path())
                .size(px(16.0))
                .flex_none()
                .text_color(theme.fg_muted)
                .group_hover(id, move |style| style.text_color(hover_foreground)),
        )
}
