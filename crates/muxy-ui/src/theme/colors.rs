use super::palette::{ColorScheme, luminance, with_alpha};
use gpui::{Hsla, Rgba, rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub bg: Hsla,
    pub fg: Hsla,
    pub fg_muted: Hsla,
    pub fg_dim: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub accent_foreground: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub backdrop: Hsla,
    pub diff_add: Hsla,
    pub diff_remove: Hsla,
    pub diff_hunk: Hsla,
}

const FALLBACK_BACKGROUND: u32 = 0x19_17_1f;
const FALLBACK_FOREGROUND: u32 = 0xc9_c2_d9;
const FALLBACK_ACCENT: u32 = 0xc3_70_d3;

impl Theme {
    pub fn from_scheme(theme: &ColorScheme) -> Self {
        let bg = theme.background.unwrap_or(rgb(FALLBACK_BACKGROUND));
        let fg = theme.foreground.unwrap_or(rgb(FALLBACK_FOREGROUND));
        let accent = theme.palette_color(4).unwrap_or(rgb(FALLBACK_ACCENT));
        let warning = theme.palette_color(3).unwrap_or(rgb(0xe0_af_68));
        let danger = theme.palette_color(1).unwrap_or(rgb(0xec_48_99));
        let diff_add = theme.palette_color(2).unwrap_or(rgb(0x22_c5_5e));
        let diff_hunk = theme.palette_color(6).unwrap_or(accent);

        Self {
            bg: bg.into(),
            fg: fg.into(),
            fg_muted: with_alpha(fg, 0.65).into(),
            fg_dim: with_alpha(fg, 0.4).into(),
            surface: with_alpha(fg, 0.08).into(),
            border: blend(with_alpha(fg, 0.12).into(), bg.into()),
            hover: with_alpha(fg, 0.06).into(),
            accent: accent.into(),
            accent_soft: with_alpha(accent, 0.1).into(),
            accent_foreground: contrasting_foreground(accent).into(),
            warning: warning.into(),
            danger: danger.into(),
            backdrop: gpui::hsla(0.0, 0.0, 0.0, 0.3),
            diff_add: diff_add.into(),
            diff_remove: danger.into(),
            diff_hunk: diff_hunk.into(),
        }
    }

    pub fn raised(&self) -> Hsla {
        blend(self.surface, self.bg)
    }

    pub fn sidebar(&self) -> Hsla {
        let alpha = if self.bg.l > 0.5 { 0.04 } else { 0.25 };
        blend(gpui::hsla(0.0, 0.0, 0.0, alpha), self.bg)
    }

    pub fn sunken(&self) -> Hsla {
        let alpha = if self.bg.l > 0.5 { 0.03 } else { 0.1 };
        blend(gpui::hsla(0.0, 0.0, 0.0, alpha), self.bg)
    }

    pub fn border_solid(&self) -> Hsla {
        self.border
    }

    pub fn fg_alpha(&self, alpha: f32) -> Hsla {
        let mut color = self.fg;
        color.a = alpha;
        color
    }
}

fn blend(top: Hsla, bottom: Hsla) -> Hsla {
    let top: Rgba = top.into();
    let bottom: Rgba = bottom.into();
    let mix = |top_channel: f32, bottom_channel: f32| {
        top_channel * top.a + bottom_channel * (1.0 - top.a)
    };
    Rgba {
        r: mix(top.r, bottom.r),
        g: mix(top.g, bottom.g),
        b: mix(top.b, bottom.b),
        a: 1.0,
    }
    .into()
}

pub fn contrast_ratio(first: Hsla, second: Hsla) -> f32 {
    let relative = |color: Hsla| {
        let color = Rgba::from(color);
        let linear = |channel: f32| {
            if channel <= 0.040_45 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (first, second) = (relative(first), relative(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

pub fn contrasting_foreground(color: Rgba) -> Rgba {
    if luminance(color) > 0.6 {
        rgb(0x00_00_00)
    } else {
        rgb(0xff_ff_ff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn themes() -> [Theme; 3] {
        [
            (0x19_17_1f, 0xc9_c2_d9),
            (0xff_ff_ff, 0x1a_1a_1a),
            (0xfa_f9_f5, 0x3d_39_29),
        ]
        .map(|(background, foreground)| {
            Theme::from_scheme(&ColorScheme {
                background: Some(rgb(background)),
                foreground: Some(rgb(foreground)),
                ..ColorScheme::default()
            })
        })
    }

    #[test]
    fn a_sunken_panel_is_darker_than_the_content() {
        for theme in themes() {
            assert!(theme.sunken().l < theme.bg.l);
        }
    }

    #[test]
    fn a_sunken_panel_stands_apart_from_an_active_tab_and_its_borders() {
        for theme in themes() {
            let sunken = theme.sunken().l;
            let from_tab = (sunken - theme.raised().l).abs();
            let from_border = (sunken - theme.border.l).abs();
            assert!(from_tab > 0.02, "only {from_tab} from an active tab");
            assert!(from_border > 0.04, "only {from_border} from a border");
        }
    }
}
