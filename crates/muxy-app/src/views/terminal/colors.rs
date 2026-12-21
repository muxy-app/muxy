#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Palette {
    pub(crate) background: u32,
    pub(crate) foreground: u32,
    pub(crate) cursor: u32,
    pub(crate) cursor_color: Option<muxy_app_core::settings::TerminalColor>,
    colors: [u32; 256],
    pub(crate) cursor_style: Option<muxy_protocol::CursorShape>,
    pub(crate) cursor_blink: Option<bool>,
    pub(crate) cursor_opacity: f32,
    pub(crate) cursor_text: Option<muxy_app_core::settings::TerminalColor>,
    pub(crate) selection_foreground: Option<muxy_app_core::settings::TerminalColor>,
    pub(crate) selection_background: Option<muxy_app_core::settings::TerminalColor>,
    bold_is_bright: bool,
    minimum_contrast: f32,
}

impl Palette {
    pub(crate) fn terminal_colors(&self) -> muxy_protocol::TerminalColors {
        let rgb = |color: u32| {
            let [_, r, g, b] = color.to_be_bytes();
            [r, g, b]
        };
        muxy_protocol::TerminalColors {
            foreground: rgb(self.foreground),
            background: rgb(self.background),
            cursor: rgb(self.cursor),
            ansi: std::array::from_fn(|index| rgb(self.colors[index])),
            palette: (16..=255)
                .map(|index| (index, rgb(self.colors[usize::from(index)])))
                .collect(),
            cursor_style: self.cursor_style,
            cursor_blink: self.cursor_blink,
        }
    }

    pub(crate) fn from_scheme(scheme: &muxy_ui::theme::ColorScheme, dark: bool) -> Self {
        let mut palette = Self::new(dark);
        if let Some(color) = scheme.background {
            palette.background = u32::from(color) >> 8;
        }
        if let Some(color) = scheme.foreground {
            palette.foreground = u32::from(color) >> 8;
        }
        let color = |color| match color {
            muxy_ui::theme::CellColor::Rgb(value) => {
                muxy_app_core::settings::TerminalColor::Rgb(u32::from(value) >> 8)
            }
            muxy_ui::theme::CellColor::Foreground => {
                muxy_app_core::settings::TerminalColor::CellForeground
            }
            muxy_ui::theme::CellColor::Background => {
                muxy_app_core::settings::TerminalColor::CellBackground
            }
        };
        palette.cursor_color = scheme.cursor_color.map(color);
        palette.cursor = palette.cursor_color.map_or(palette.foreground, |color| {
            color.resolve(palette.foreground, palette.background)
        });
        palette.cursor_text = scheme.cursor_text.map(color);
        palette.selection_foreground = scheme.selection_foreground.map(color);
        palette.selection_background = scheme.selection_background.map(color);
        for (index, color) in palette.colors.iter_mut().enumerate() {
            if let Some(value) = scheme.palette_color(index) {
                *color = u32::from(value) >> 8;
            }
        }
        palette
    }

    pub(crate) const fn new(dark: bool) -> Self {
        let palette = muxy_ui::terminal::TerminalPalette::new(dark);
        Self {
            background: palette.background,
            foreground: palette.foreground,
            cursor: palette.cursor,
            colors: palette.colors,
            cursor_color: None,
            cursor_style: None,
            cursor_blink: None,
            cursor_opacity: palette.cursor_opacity,
            cursor_text: None,
            selection_foreground: None,
            selection_background: None,
            bold_is_bright: false,
            minimum_contrast: 1.0,
        }
    }

    pub(super) fn surface(&self) -> muxy_ui::terminal::TerminalPalette {
        use muxy_app_core::settings::TerminalColor;
        use muxy_ui::terminal::OverlayColor;
        let overlay = |color| match color {
            TerminalColor::Rgb(rgb) => OverlayColor::Rgb(rgb),
            TerminalColor::CellForeground => OverlayColor::CellForeground,
            TerminalColor::CellBackground => OverlayColor::CellBackground,
        };
        muxy_ui::terminal::TerminalPalette {
            background: self.background,
            foreground: self.foreground,
            colors: self.colors,
            cursor: self.cursor,
            cursor_color: self.cursor_color.map(overlay),
            cursor_style: self.cursor_style.map(super::pane::shape),
            cursor_blink: self.cursor_blink,
            cursor_opacity: self.cursor_opacity,
            cursor_text: self.cursor_text.map(overlay),
            selection_foreground: self.selection_foreground.map(overlay),
            selection_background: self.selection_background.map(overlay),
            bold_is_bright: self.bold_is_bright,
            minimum_contrast: self.minimum_contrast,
        }
    }

    #[cfg(test)]
    pub(crate) fn indexed(&self, index: u8) -> u32 {
        self.colors[usize::from(index)]
    }

    pub(crate) fn with_options(
        mut self,
        options: &muxy_app_core::settings::TerminalOptions,
    ) -> Self {
        if let Some(value) = options.background {
            self.background = value;
        }
        if let Some(value) = options.foreground {
            self.foreground = value;
        }
        self.cursor_color = options.cursor_color.or(self.cursor_color);
        if let Some(value) = self.cursor_color {
            self.cursor = value.resolve(self.foreground, self.background);
        }
        for (&index, &color) in &options.palette {
            self.colors[usize::from(index)] = color;
        }
        self.cursor_style = options.cursor_style;
        self.cursor_blink = options.cursor_blink;
        self.cursor_opacity = options.cursor_opacity;
        self.cursor_text = options.cursor_text.or(self.cursor_text);
        self.selection_foreground = options.selection_foreground.or(self.selection_foreground);
        self.selection_background = options.selection_background.or(self.selection_background);
        self.bold_is_bright = options.bold_is_bright;
        self.minimum_contrast = options.minimum_contrast;
        self
    }
}

pub(crate) fn readable_on(background: u32, candidates: [u32; 2]) -> u32 {
    let luma = |color: u32| {
        let [_, r, g, b] = color.to_be_bytes();
        u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114
    };
    let [first, second] = candidates;
    if luma(first).abs_diff(luma(background)) >= luma(second).abs_diff(luma(background)) {
        first
    } else {
        second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_text_is_whichever_candidate_stands_out_more() {
        let candidates = [0xee_ee_ee, 0x11_11_11];
        assert_eq!(readable_on(0x10_10_10, candidates), 0xee_ee_ee);
        assert_eq!(readable_on(0xf0_f0_f0, candidates), 0x11_11_11);
        assert_eq!(readable_on(0x20_60_e0, candidates), 0xee_ee_ee);
    }

    #[test]
    fn cell_text_meets_the_configured_minimum_contrast() {
        let dim = muxy_protocol::Style {
            fg: muxy_protocol::Color::Rgb(0x30, 0x30, 0x40),
            ..muxy_protocol::Style::default()
        };
        let hidden = muxy_protocol::Style {
            fg: muxy_protocol::Color::Rgb(0x50, 0x50, 0x50),
            bg: muxy_protocol::Color::Rgb(0x50, 0x50, 0x50),
            ..muxy_protocol::Style::default()
        };
        let mut options = muxy_app_core::settings::TerminalOptions::default();
        let palette = Palette::new(true).with_options(&options);
        let readable = |palette: &Palette, style, text| {
            let palette = palette.surface();
            let (foreground, background) = palette.style(super::super::pane::cell_style(style));
            (palette.readable(foreground, background, text), background)
        };
        let (lifted, background) = readable(&palette, dim, "text");
        assert_ne!(lifted, 0x30_30_40);
        assert_eq!(background, palette.background);
        assert!(luminance_ratio(lifted, background) >= 3.0);
        assert_ne!(readable(&palette, dim, "│ name │").0, 0x30_30_40);
        assert_eq!(readable(&palette, hidden, "text").0, 0x50_50_50);
        for art in ["\u{e0b0}", "▀▄█", "─┼─", "\u{1fb00}"] {
            assert_eq!(readable(&palette, dim, art).0, 0x30_30_40, "{art}");
        }
        options.minimum_contrast = 1.0;
        let off = Palette::new(true).with_options(&options);
        assert_eq!(readable(&off, dim, "text").0, 0x30_30_40);
    }

    fn luminance_ratio(first: u32, second: u32) -> f32 {
        let luminance = |color: u32| {
            let [_, r, g, b] = color.to_be_bytes();
            let linear = |channel: u8| {
                let value = f32::from(channel) / 255.0;
                if value <= 0.040_45 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        let (a, b) = (luminance(first), luminance(second));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}
