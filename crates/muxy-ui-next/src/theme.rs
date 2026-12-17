pub mod art;
mod contrast;
mod metrics;
mod palette;
pub mod terminal;

pub use metrics::Metrics;
pub(crate) use metrics::stroke_scale;
pub use palette::{CellColor, ColorScheme, parse_hex};
use rune::Color;
use rune_kit::{Kit, KitExt, PaletteFocus, PaletteSeed, StateColors, legible_on_all, over};

pub const THEMES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/themes.rs"));
pub const MIN_WINDOW_SIZE: (f32, f32) = (640.0, 400.0);
#[cfg(target_os = "linux")]
pub const INTERFACE_FONTS: &str = "IBM Plex Sans, Lilex, Helvetica, Segoe UI, Ubuntu, Adwaita Sans, Cantarell, Noto Sans, DejaVu Sans, Arial";
pub const DEFAULT_WINDOW_SIZE: (u16, u16) = (1200, 800);

pub(crate) fn claude() -> Color {
    Color::srgb(0xd9_77_57)
}
pub(crate) const TRANSPARENT: Color = Color::TRANSPARENT;
pub fn tinted_surface(base: Color, color: Color, selected: bool) -> Color {
    over(color.alpha(if selected { 0.18 } else { 0.04 }), base)
}

pub fn illustration() -> Color {
    Color::srgb(0x0e_0d_13)
}
pub fn page_scrim() -> Color {
    Color::BLACK.alpha(0.3)
}

pub(crate) fn sheet_scrim() -> Color {
    Color::srgb(0xaa_aa_aa).alpha(0.6)
}

pub fn composer_scrim() -> Color {
    Color::BLACK.alpha(0.62)
}

pub fn modal_scrim() -> Color {
    Color::BLACK.alpha(0.6)
}

pub const BRIDGE_MUTED: f32 = 0.58;
pub const BRIDGE_CONTROL: f32 = 0.1;
pub const PATH_OPACITY: f32 = 0.55;
pub(crate) const WORKSPACE_INK: Color = Color::WHITE;
pub(crate) const SHORTCUT_OPACITY: f32 = 0.72;
pub(crate) fn workspace_primary() -> Color {
    Color::srgb(0x0a_7c_ff)
}
pub const HANDLE_HOVER: f32 = 0.08;
pub const ACTION_HOVER: f32 = 0.12;
pub const NAV_DISABLED: f32 = 0.35;
pub const MISSING_OPACITY: f32 = 0.5;
pub const BUSY_TILE: f32 = 0.6;
pub fn dock_separator(dark: bool) -> Color {
    (if dark { Color::WHITE } else { Color::BLACK }).alpha(0.08)
}
pub const TILE_HOVER: f32 = 0.85;
pub const SYMBOL_WEIGHT: f64 = 0.3;

pub fn project_tile(color: Color, dark: bool) -> (Color, Color) {
    use rune::theme::{srgb_decode, srgb_encode};
    let [r, g, b] = [color.r, color.g, color.b].map(srgb_encode);
    if !dark {
        let light = 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.6;
        return (color, if light { Color::BLACK } else { Color::WHITE });
    }
    let lightness = f32::midpoint(r.min(g).min(b), r.max(g).max(b));
    let mark = |x: f32| {
        if lightness >= 0.75 {
            return srgb_decode(x);
        }
        let chroma = lightness.min(1.0 - lightness);
        let offset = if chroma > 0.0 {
            (x - lightness) * 0.25 / chroma
        } else {
            0.0
        };
        srgb_decode(0.75 + offset)
    };
    (
        color.alpha(0.2),
        Color {
            r: mark(r),
            g: mark(g),
            b: mark(b),
            ..color
        },
    )
}

pub(crate) const LIST_THUMB: f32 = 0.18;
pub(crate) const TERMINAL_THUMB: f32 = 0.4;
pub(crate) const PROGRESS_TRACK: f32 = 0.25;
pub(crate) const HOVER_OPACITY: f32 = 0.85;
pub(crate) const PICKER_LABEL_SHARE: f32 = 0.6;
pub(crate) const PICKER_TRAILING_SHARE: f32 = 0.4;
pub(crate) const PICKER_THUMB: f32 = 0.46;
pub(crate) const PICKER_THUMB_ACTIVE: f32 = 0.72;
pub(crate) const DISABLED_OPACITY: f32 = 0.4;

#[derive(Debug, Clone, Copy)]
pub struct Colors {
    pub accent_soft: Color,
    pub surface: Color,
    pub(crate) button: Color,
    pub(crate) selected: Color,
    pub(crate) danger: Color,
}

impl KitExt for Colors {
    fn derive(kit: &Kit) -> Self {
        let c = kit.c;
        let accent_soft = kit.alpha(c.bg_accent, 0.1);
        let surface = c.text_faint.alpha(0.08);
        let ink = |text, fill| {
            let backgrounds = [c.bg_base, c.layer_01, c.layer_02, c.layer_03];
            let fills = [fill, c.hover, c.pressed, c.danger.bg]
                .map(|f| backgrounds.map(|base| over(f, base)));
            legible_on_all(text, fills.as_flattened(), 4.6)
        };
        Self {
            accent_soft,
            surface,
            button: ink(c.text_base, surface),
            selected: ink(c.text_accent, accent_soft),
            danger: ink(c.danger.icon, surface),
        }
    }
}

impl ColorScheme {
    pub fn kit(&self, metrics: Metrics) -> Kit {
        let bg = self.background.unwrap_or_else(|| Color::srgb(0x19_17_1f));
        let fg = self.foreground.unwrap_or_else(|| Color::srgb(0xc9_c2_d9));
        let accent = self
            .palette_color(4)
            .unwrap_or_else(|| Color::srgb(0xc3_70_d3));
        let seed = PaletteSeed { bg, fg, accent };
        let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Accent);
        let c = &mut kit.c;
        let raised = over(fg.alpha(0.08), bg);
        let sunken = over(Color::BLACK.alpha(if kit.dark { 0.1 } else { 0.03 }), bg);
        let sidebar = over(Color::BLACK.alpha(if kit.dark { 0.25 } else { 0.04 }), bg);
        c.layer_01 = raised;
        c.layer_02 = sunken;
        c.layer_03 = sidebar;
        c.layer_04 = sidebar;
        c.bg_deep = sunken;
        c.bg_button_neutral = raised;
        c.surface_base = bg;
        c.surface_weak = sunken;
        c.surface_raised = raised;
        c.surface_raised_base = raised;
        c.surface_disabled = sunken;
        c.hover = fg.alpha(0.06);
        c.surface_hover = c.hover;
        c.surface_raised_hover = c.hover;
        c.border_base = over(fg.alpha(0.12), bg);
        c.border_muted = c.border_base;
        c.border_strong = over(c.border_strong, bg);

        let surfaces = [bg, raised, sunken, sidebar];
        c.text_base = legible_on_all(fg, &surfaces, 4.5);
        c.text_strong = c.text_base;
        c.std_text = c.text_base;
        c.text_muted = contrast::muted(c.text_base, &surfaces);
        c.text_weak = c.text_muted;
        c.icon_muted = c.text_muted;
        c.text_faint = fg.alpha(0.4);
        c.icon_faint = c.text_faint;
        c.text_accent = legible_on_all(accent, &surfaces, 4.5);
        let [r, g, b] = [accent.r, accent.g, accent.b].map(rune::theme::srgb_encode);
        c.text_contrast = if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.6 {
            Color::BLACK
        } else {
            Color::WHITE
        };
        c.bg_contrast = legible_on_all(accent, &[c.text_contrast], 4.6);
        c.icon_contrast = c.text_contrast;
        c.knob_on = c.text_contrast;
        let shade = if c.text_contrast == Color::BLACK {
            Color::WHITE
        } else {
            Color::BLACK
        };
        c.contrast_hover = shade.alpha(c.contrast_hover.a);
        c.contrast_pressed = shade.alpha(c.contrast_pressed.a);

        let state = |index, fallback| {
            let icon = self.palette_color(index).unwrap_or(fallback);
            let tint = over(icon.alpha(0.1), bg);
            StateColors {
                bg: tint,
                fg: legible_on_all(icon, &[bg, raised, sunken, sidebar, tint], 4.5),
                border: over(icon.alpha(0.35), bg),
                icon,
            }
        };
        c.success = state(2, Color::srgb(0x22_c5_5e));
        c.warning = state(3, Color::srgb(0xe0_af_68));
        if !kit.dark {
            c.warning.fg = contrast::light_warning(
                c.warning.icon,
                &[bg, raised, sunken, sidebar, c.warning.bg],
            );
        }
        c.danger = state(1, Color::srgb(0xec_48_99));
        c.info = state(6, accent);
        metrics.apply(&mut kit);
        kit.motion = crate::motion::KIT;
        kit.set_ext(Colors::derive(&kit));
        kit
    }
}

pub fn tile_ink(color: Color) -> Color {
    legible_on_all(Color::BLACK, &[color], 4.5)
}
