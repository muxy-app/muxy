mod palette;

pub use palette::{CellColor, ColorScheme, parse_hex};

pub const THEMES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/themes.rs"));
