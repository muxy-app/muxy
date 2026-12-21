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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl Rgb {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim().trim_start_matches('#');
        if value.len() != 6 {
            return None;
        }
        u32::from_str_radix(value, 16).ok().map(Self)
    }
}

impl From<Rgb> for Color {
    fn from(value: Rgb) -> Self {
        rgb(value.0)
    }
}

pub fn contrasting_foreground(value: Rgb) -> Rgb {
    Rgb(u32::from(crate::theme::contrasting_foreground(gpui::rgb(value.0))) >> 8)
}

pub fn channels(value: Color) -> [f32; 4] {
    let gpui::Rgba { r, g, b, a } = value.into();
    [r, g, b, a]
}

pub fn css_hex(value: Color) -> String {
    let rgba = gpui::Rgba::from(value);
    let hex = u32::from(rgba);
    if rgba.a >= 0.999 {
        format!("#{:06x}", hex >> 8)
    } else {
        format!("#{hex:08x}")
    }
}
