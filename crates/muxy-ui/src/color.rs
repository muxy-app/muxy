use crate::Color;

pub use gpui::{black, hsla, transparent_black, white};

pub fn hex(value: &str) -> Option<Color> {
    crate::theme::parse_hex(value).map(Color::from)
}

pub fn rgb(hex: u32) -> Color {
    gpui::rgb(hex).into()
}
