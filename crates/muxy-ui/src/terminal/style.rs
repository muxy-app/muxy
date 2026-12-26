use crate::runtime::Pixels;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PaletteColor {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u32),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent terminal text attributes"
)]
pub struct CellStyle {
    pub fg: PaletteColor,
    pub bg: PaletteColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub underline_color: PaletteColor,
    pub invisible: bool,
    pub overline: bool,
    pub inverse: bool,
    pub strikethrough: bool,
    pub faint: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CursorShape {
    #[default]
    Block,
    Bar,
    Underline,
    Hollow,
    Unrecognized(u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OverlayColor {
    Rgb(u32),
    CellForeground,
    CellBackground,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalPalette {
    pub background: u32,
    pub foreground: u32,
    pub colors: [u32; 256],
    pub cursor: u32,
    pub cursor_color: Option<OverlayColor>,
    pub cursor_style: Option<CursorShape>,
    pub cursor_blink: Option<bool>,
    pub cursor_opacity: f32,
    pub cursor_text: Option<OverlayColor>,
    pub selection_foreground: Option<OverlayColor>,
    pub selection_background: Option<OverlayColor>,
    pub bold_is_bright: bool,
    pub minimum_contrast: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CellAdjustment {
    #[default]
    Natural,
    Pixels(i16),
    Percent(f32),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FontMap {
    pub start: u32,
    pub end: u32,
    pub family: crate::runtime::SharedString,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontOptions {
    pub bold: Vec<String>,
    pub italic: Vec<String>,
    pub bold_italic: Vec<String>,
    pub features: Vec<(String, u32)>,
    pub codepoints: Vec<FontMap>,
    pub cell_width: CellAdjustment,
    pub thicken: bool,
    pub thicken_strength: u8,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PaddingColor {
    #[default]
    Background,
    Extend,
    ExtendAlways,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalStyle {
    pub palette: TerminalPalette,
    pub font_families: Vec<String>,
    pub font_size: Pixels,
    pub cell_height: CellAdjustment,
    pub font: FontOptions,
    pub padding_x: [Pixels; 2],
    pub padding_y: [Pixels; 2],
    pub padding_balance: bool,
    pub padding_color: PaddingColor,
    pub background_opacity_cells: bool,
}

impl Default for TerminalPalette {
    fn default() -> Self {
        Self::new(true)
    }
}
impl TerminalPalette {
    pub(crate) fn resolve(&self, color: PaletteColor, default: u32) -> u32 {
        match color {
            PaletteColor::Default => default,
            PaletteColor::Indexed(index) => self.indexed(index),
            PaletteColor::Rgb(value) => value,
        }
    }

    pub fn style(&self, style: CellStyle) -> (u32, u32) {
        let fg = match style.fg {
            PaletteColor::Indexed(index @ 0..=7) if style.bold && self.bold_is_bright => {
                PaletteColor::Indexed(index + 8)
            }
            other => other,
        };
        let foreground = self.resolve(fg, self.foreground);
        let background = self.resolve(style.bg, self.background);
        if style.inverse {
            (background, foreground)
        } else {
            (foreground, background)
        }
    }

    pub fn readable(&self, foreground: u32, background: u32, text: &str) -> u32 {
        if super::contrast::exempt(text) {
            foreground
        } else {
            super::contrast::ensure(foreground, background, self.minimum_contrast)
        }
    }

    pub const fn new(dark: bool) -> Self {
        if dark {
            Self {
                background: 0x19_17_1f,
                foreground: 0xc9_c2_d9,
                cursor: 0xc9_c2_d9,
                colors: default_colors([
                    0x46_40_56, 0xec_48_99, 0x34_d3_99, 0xe0_af_68, 0xc3_70_d3, 0x6b_70_fc,
                    0x22_d3_ee, 0xa9_b1_d6, 0x7c_73_93, 0xf4_72_b6, 0x6e_e7_b7, 0xfb_bf_24,
                    0xd9_9b_e5, 0x81_8c_f8, 0x67_e8_f9, 0xc9_c2_d9,
                ]),
                cursor_color: None,
                cursor_style: None,
                cursor_blink: None,
                cursor_opacity: 1.0,
                cursor_text: None,
                selection_foreground: None,
                selection_background: None,
                bold_is_bright: false,
                minimum_contrast: 1.0,
            }
        } else {
            Self {
                background: 0xf0_f0_f5,
                foreground: 0x1e_1e_2e,
                cursor: 0x1e_1e_2e,
                colors: default_colors([
                    0xd5_d6_db, 0xa3_2d_68, 0x1a_7a_4e, 0x9a_70_24, 0x3d_8d_e6, 0x7c_3a_ed,
                    0x0b_71_89, 0x3b_3f_5c, 0x7a_7e_94, 0xec_48_99, 0x0b_9e_6f, 0xb1_82_3a,
                    0x4e_8d_d5, 0x95_78_e5, 0x1a_98_ab, 0x1e_1e_2e,
                ]),
                cursor_color: None,
                cursor_style: None,
                cursor_blink: None,
                cursor_opacity: 1.0,
                cursor_text: None,
                selection_foreground: None,
                selection_background: None,
                bold_is_bright: false,
                minimum_contrast: 1.0,
            }
        }
    }

    pub(crate) fn indexed(&self, index: u8) -> u32 {
        self.colors[usize::from(index)]
    }
}
const fn default_colors(ansi: [u32; 16]) -> [u32; 256] {
    let mut colors = [0; 256];
    let mut index = 0;
    while index < 16 {
        colors[index] = ansi[index];
        index += 1;
    }
    let mut cube = 0u32;
    while cube < 216 {
        let r = cube / 36;
        let g = (cube / 6) % 6;
        let b = cube % 6;
        let r = if r == 0 { 0 } else { 55 + 40 * r };
        let g = if g == 0 { 0 } else { 55 + 40 * g };
        let b = if b == 0 { 0 } else { 55 + 40 * b };
        colors[index] = (r << 16) | (g << 8) | b;
        index += 1;
        cube += 1;
    }
    let mut level = 8;
    while index < 256 {
        colors[index] = (level << 16) | (level << 8) | level;
        level += 10;
        index += 1;
    }
    colors
}

impl OverlayColor {
    pub(super) fn resolve(self, fg: u32, bg: u32) -> u32 {
        match self {
            Self::Rgb(value) => value,
            Self::CellForeground => fg,
            Self::CellBackground => bg,
        }
    }
}

impl CellAdjustment {
    pub fn apply(self, natural: f32, scale: f32) -> f32 {
        let physical = natural * scale;
        let adjusted = match self {
            Self::Natural => physical,
            Self::Pixels(amount) => physical.round() + f32::from(amount),
            Self::Percent(amount) => physical * (1.0 + amount / 100.0),
        };
        adjusted.round().max(1.0) / scale
    }
}
