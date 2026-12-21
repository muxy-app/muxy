use muxy_ui::icon::Icon;
use muxy_ui::runtime::{IntoElement, Window, WindowControlArea, px};
use muxy_ui::tabs::caption_button;
use muxy_ui::{Identified, Length, Stack};

const BUTTON_WIDTH: f32 = 46.0;
const CLOSE_HOVER: u32 = 0x00c4_2b1c;

pub(in crate::views) fn controls_width() -> f32 {
    BUTTON_WIDTH * 3.0
}

pub(in crate::views) fn controls(window: &Window, style: &muxy_ui::Style) -> Stack<Identified> {
    let maximize = if window.is_maximized() {
        Icon::WindowRestore
    } else {
        Icon::Square
    };
    Stack::new(style)
        .id("window-controls")
        .test_selector(|| "window-controls".into())
        .occlude(true)
        .fixed()
        .height(Length::FULL)
        .child(button(
            "window-minimize",
            Icon::Minus,
            WindowControlArea::Min,
            None,
            style,
        ))
        .child(button(
            "window-maximize",
            maximize,
            WindowControlArea::Max,
            None,
            style,
        ))
        .child(button(
            "window-close",
            Icon::X,
            WindowControlArea::Close,
            Some(muxy_ui::color::rgb(CLOSE_HOVER)),
            style,
        ))
}

fn button(
    id: &'static str,
    icon: Icon,
    area: WindowControlArea,
    alert: Option<muxy_ui::Color>,
    style: &muxy_ui::Style,
) -> impl IntoElement {
    caption_button(style, id, icon, px(16.0), alert)
        .window_control_area(area)
        .width(Length::px(BUTTON_WIDTH))
        .height(Length::FULL)
}
