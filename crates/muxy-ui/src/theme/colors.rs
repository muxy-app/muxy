use super::palette::{ColorScheme, luminance, with_alpha};
use crate::fills::{HOVER, Strengths};
use crate::terminal::contrast::{ensure, pack};
use gpui::{Hsla, Rgba, rgb};

const TEXT_CONTRAST: f32 = 4.5;
const EDGE_CONTRAST: f32 = 3.0;
const ROUNDING_MARGIN: f32 = 0.05;
const MUTED_PERCENT: u8 = 65;
const EDGE_PERCENT: u8 = 20;
const SELECTION_PERCENT: std::ops::RangeInclusive<u8> = 10..=35;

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

        let mut theme = Self {
            bg: bg.into(),
            fg: fg.into(),
            fg_muted: fg.into(),
            fg_dim: with_alpha(fg, 0.4).into(),
            surface: with_alpha(fg, 0.08).into(),
            border: blend(with_alpha(fg, 0.12).into(), bg.into()),
            hover: with_alpha(fg, HOVER).into(),
            accent: accent.into(),
            accent_soft: with_alpha(accent, 0.1).into(),
            accent_foreground: contrasting_foreground(accent).into(),
            warning: warning.into(),
            danger: danger.into(),
            backdrop: gpui::hsla(0.0, 0.0, 0.0, 0.3),
            diff_add: diff_add.into(),
            diff_remove: danger.into(),
            diff_hunk: diff_hunk.into(),
        };
        theme.fg_muted = theme.muted_over(&theme.text_fills());
        theme
    }

    pub fn popover(&self) -> Hsla {
        if self.bg.l >= 0.5 {
            self.bg.blend(self.fg_alpha(0.04))
        } else if self.is_nearly_black() {
            blend(self.fg_alpha(0.14), self.bg)
        } else {
            self.raised()
        }
    }

    pub fn raised(&self) -> Hsla {
        blend(self.surface, self.bg)
    }

    pub fn sidebar(&self) -> Hsla {
        if self.is_nearly_black() {
            return blend(self.fg_alpha(0.05), self.bg);
        }
        let alpha = if self.bg.l > 0.5 { 0.04 } else { 0.25 };
        blend(gpui::hsla(0.0, 0.0, 0.0, alpha), self.bg)
    }

    pub fn sunken(&self) -> Hsla {
        if self.is_nearly_black() {
            return blend(self.fg_alpha(0.04), self.bg);
        }
        let alpha = if self.bg.l > 0.5 { 0.03 } else { 0.1 };
        blend(gpui::hsla(0.0, 0.0, 0.0, alpha), self.bg)
    }

    pub fn border_solid(&self) -> Hsla {
        self.border
    }

    pub fn readable(&self, color: Hsla) -> Hsla {
        self.adjusted(color, &self.text_fills(), TEXT_CONTRAST)
    }

    pub(crate) fn readable_over(&self, color: Hsla, fill: Hsla) -> Hsla {
        self.adjusted(color, &[fill], TEXT_CONTRAST)
    }

    pub(crate) fn muted_over(&self, fills: &[Hsla]) -> Hsla {
        (MUTED_PERCENT..100)
            .map(|percent| self.fg_alpha(f32::from(percent) / 100.0))
            .find(|text| reaches(*text, fills, TEXT_CONTRAST))
            .unwrap_or(self.fg)
    }

    pub(crate) fn fg_at_least(&self, alpha: f32) -> Hsla {
        self.fg_alpha(self.fg_muted.a.max(alpha))
    }

    pub fn footer(&self) -> Hsla {
        self.popover().blend(self.backdrop.opacity(0.14))
    }

    pub fn selected_fill(&self) -> Hsla {
        self.bg.blend(self.fg_alpha(Strengths::of(self).current))
    }

    pub fn selection_bar_fill(&self) -> Hsla {
        self.bg.blend(self.hover)
    }

    pub fn control_edge(&self) -> Hsla {
        let fills = self.control_fills();
        (EDGE_PERCENT..100)
            .map(|percent| blend(self.fg_alpha(f32::from(percent) / 100.0), self.bg))
            .find(|edge| reaches(*edge, &fills, EDGE_CONTRAST))
            .unwrap_or(self.fg)
    }

    pub fn focus(&self) -> Hsla {
        let mut fills = self.control_fills().to_vec();
        fills.push(self.footer());
        self.adjusted(self.accent, &fills, EDGE_CONTRAST)
    }

    pub(crate) fn readable_on(&self, color: Hsla, fills: &[Hsla]) -> Hsla {
        self.adjusted(color, fills, TEXT_CONTRAST)
    }

    pub fn selection(&self) -> Hsla {
        let fills = self.control_fills();
        let keeps_text_readable = |selection: &Hsla| {
            fills.iter().all(|fill| {
                contrast_ratio(fill.blend(self.fg), fill.blend(*selection)) >= TEXT_CONTRAST
            })
        };
        SELECTION_PERCENT
            .rev()
            .map(|percent| self.accent.opacity(f32::from(percent) / 100.0))
            .find(keeps_text_readable)
            .unwrap_or(self.accent_soft)
    }

    pub fn caret(&self) -> Hsla {
        self.adjusted(self.accent, &self.control_fills(), EDGE_CONTRAST)
    }

    pub fn fg_alpha(&self, alpha: f32) -> Hsla {
        let mut color = self.fg;
        color.a = alpha;
        color
    }

    fn is_nearly_black(&self) -> bool {
        contrast_ratio(self.bg, gpui::black()) < 1.11
    }

    fn control_fills(&self) -> [Hsla; 5] {
        [
            self.bg,
            self.sunken(),
            self.raised(),
            self.popover(),
            self.sidebar(),
        ]
    }

    fn text_fills(&self) -> [Hsla; 8] {
        let [bg, sunken, raised, popover, sidebar] = self.control_fills();
        [
            bg,
            sunken,
            raised,
            popover,
            sidebar,
            self.bg.blend(self.fg_alpha(Strengths::of(self).current)),
            popover.blend(self.hover),
            popover.blend(self.surface),
        ]
    }

    fn adjusted(&self, color: Hsla, fills: &[Hsla], minimum: f32) -> Hsla {
        if reaches(color, fills, minimum) {
            return color;
        }
        let opaque = fills
            .iter()
            .fold(packed(self.bg.blend(color)), |color, fill| {
                ensure(color, packed(*fill), minimum + ROUNDING_MARGIN)
            });
        rgb(opaque).into()
    }
}

fn reaches(color: Hsla, fills: &[Hsla], minimum: f32) -> bool {
    fills
        .iter()
        .all(|fill| contrast_ratio(fill.blend(color), *fill) >= minimum)
}

fn packed(color: Hsla) -> u32 {
    let Rgba { r, g, b, .. } = color.into();
    pack([r, g, b].map(f64::from))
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
    fn surfaces_stay_apart_on_a_black_or_nearly_black_theme() {
        for (background, foreground) in [
            (0x00_00_00, 0xff_ff_ff),
            (0x00_00_00, 0xc0_c0_c0),
            (0x10_10_10, 0xff_ff_ff),
            (0x10_0f_0f, 0xce_cd_c3),
        ] {
            let theme = Theme::from_scheme(&ColorScheme {
                background: Some(rgb(background)),
                foreground: Some(rgb(foreground)),
                ..ColorScheme::default()
            });
            let apart = |surface| contrast_ratio(surface, theme.bg);
            assert!(apart(theme.sidebar()) >= 1.05, "{background:06x} sidebar");
            assert!(apart(theme.sunken()) >= 1.03, "{background:06x} field");
            assert!(apart(theme.popover()) >= 1.2, "{background:06x} dialog");
        }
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
