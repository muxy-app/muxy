use crate::Color;

pub use gpui::{black, hsla, transparent_black, white};

pub fn rgb(hex: u32) -> Color {
    gpui::rgb(hex).into()
}
