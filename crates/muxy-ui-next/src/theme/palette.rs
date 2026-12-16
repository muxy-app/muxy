use rune::Color;
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct ColorScheme {
    pub background: Option<Color>,
    pub foreground: Option<Color>,
    pub cursor_color: Option<CellColor>,
    pub cursor_text: Option<CellColor>,
    pub selection_foreground: Option<CellColor>,
    pub selection_background: Option<CellColor>,
    pub palette: HashMap<usize, Color>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CellColor {
    Rgb(Color),
    Foreground,
    Background,
}

impl CellColor {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "cell-foreground" => Some(Self::Foreground),
            "cell-background" => Some(Self::Background),
            _ => parse_hex(value).map(Self::Rgb),
        }
    }
}

impl ColorScheme {
    pub fn named(name: &str, dark: bool) -> Self {
        let source = |name: &str| {
            super::THEMES
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, s)| *s)
        };
        source(name)
            .or_else(|| source(if dark { "Muxy" } else { "Muxy Light" }))
            .map(Self::parse)
            .unwrap_or_default()
    }

    pub fn parse(source: &str) -> Self {
        let mut theme = Self::default();
        for line in source.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "background" => theme.background = parse_hex(value),
                "foreground" => theme.foreground = parse_hex(value),
                "cursor-color" => theme.cursor_color = CellColor::parse(value),
                "cursor-text" => theme.cursor_text = CellColor::parse(value),
                "selection-foreground" => theme.selection_foreground = CellColor::parse(value),
                "selection-background" => theme.selection_background = CellColor::parse(value),
                "palette" => {
                    let Some((index, color)) = value.split_once('=') else {
                        continue;
                    };
                    let (Ok(index), Some(color)) = (index.trim().parse(), parse_hex(color)) else {
                        continue;
                    };
                    theme.palette.insert(index, color);
                }
                _ => {}
            }
        }
        theme
    }

    pub fn palette_color(&self, index: usize) -> Option<Color> {
        self.palette.get(&index).copied()
    }
}

pub fn parse_hex(value: &str) -> Option<Color> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    u32::from_str_radix(value, 16).ok().map(Color::srgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::THEMES;

    #[test]
    fn parses_every_bundled_terminal_palette() {
        assert_ne!(THEMES, []);
        for &(name, source) in THEMES {
            let scheme = ColorScheme::parse(source);
            assert!(
                scheme.background.is_some() && scheme.foreground.is_some(),
                "{name}"
            );
            assert!(
                scheme.cursor_color.is_some() && scheme.cursor_text.is_some(),
                "{name}"
            );
            assert!(
                scheme.selection_background.is_some() && scheme.selection_foreground.is_some(),
                "{name}"
            );
            assert!((0..16).all(|i| scheme.palette_color(i).is_some()), "{name}");
        }
    }

    #[test]
    fn partial_themes_preserve_cell_references_and_previous_valid_entries() {
        let scheme = ColorScheme::parse(
            "cursor-color = cell-foreground\ncursor-text = cell-background\npalette=4=123abc\npalette=4=invalid\nbackground=#bad",
        );
        assert_eq!(scheme.cursor_color, Some(CellColor::Foreground));
        assert_eq!(scheme.cursor_text, Some(CellColor::Background));
        assert!(scheme.palette_color(4).is_some());
        assert!(scheme.background.is_none());
    }
}
