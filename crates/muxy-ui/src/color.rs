use crate::Color;

pub use gpui::{black, hsla, transparent_black, white};

pub fn hex(value: &str) -> Option<Color> {
    crate::theme::parse_hex(value).map(Color::from)
}

pub fn rgb(hex: u32) -> Color {
    gpui::rgb(hex).into()
}

pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    gpui::Rgba { r, g, b, a }.into()
}
