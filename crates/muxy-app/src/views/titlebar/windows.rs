use muxy_ui::icon::Icon;
use muxy_ui::runtime::{IntoElement, Window, WindowControlArea, px};
use muxy_ui::{Align, Identified, Justify, Length, Stack};

const BUTTON_WIDTH: f32 = 46.0;
const CLOSE_HOVER: u32 = 0x00c4_2b1c;

pub(in crate::views) fn controls_width() -> f32 {
    BUTTON_WIDTH * 3.0
}

pub(in crate::views) fn controls(window: &Window, style: &muxy_ui::Style) -> Stack<Identified> {
    let theme = &style.theme;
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
            theme.hover,
            style,
        ))
        .child(button(
            "window-maximize",
            maximize,
            WindowControlArea::Max,
            theme.hover,
            style,
        ))
        .child(button(
            "window-close",
            Icon::X,
            WindowControlArea::Close,
            muxy_ui::color::rgb(CLOSE_HOVER),
            style,
        ))
}

fn button(
    id: &'static str,
    icon: Icon,
    area: WindowControlArea,
    hover: muxy_ui::Color,
    style: &muxy_ui::Style,
) -> impl IntoElement {
    let theme = &style.theme;
    let foreground = theme.fg;
    let hover_foreground = if area == WindowControlArea::Close {
        muxy_ui::color::white()
    } else {
        foreground
    };
    Stack::new(style)
        .align(Align::Center)
        .id(id)
        .group(id)
        .test_selector(move || id.into())
        .window_control_area(area)
        .fixed()
        .justify(Justify::Center)
        .width(Length::px(BUTTON_WIDTH))
        .height(Length::FULL)
        .hover(move |style| style.background(hover))
        .child(
            muxy_ui::components::IconGlyph::new(icon, px(16.0), theme.fg_muted)
                .hover_in_group(id, hover_foreground),
        )
}
