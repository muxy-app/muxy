use muxy_app_core::settings::{TerminalColor, TerminalOptions};
use muxy_protocol::{Color as Ink, Run, Style};
use muxy_ui_next::theme::{CellColor, ColorScheme, terminal};
use rune::Color;

#[derive(PartialEq)]
pub(super) struct Palette {
    pub background: Color,
    pub foreground: Color,
    pub cell_alpha: f32,
    cursor: CellColor,
    text: CellColor,
    selection: [CellColor; 2],
    tint_selection: bool,
    colors: [Color; 256],
    bold_is_bright: bool,
    minimum: f32,
}

impl Palette {
    pub(super) fn new(scheme: &ColorScheme, options: &TerminalOptions) -> Self {
        let color = |setting: Option<u32>, theme: Option<Color>| {
            setting.map(Color::srgb).or(theme).unwrap_or_default()
        };
        let mut colors = std::array::from_fn(|i| {
            scheme
                .palette_color(i)
                .unwrap_or_else(|| terminal::extended(u8::try_from(i).unwrap_or_default()))
        });
        for (&index, &value) in &options.palette {
            colors[usize::from(index)] = Color::srgb(value);
        }
        let foreground = color(options.foreground, scheme.foreground);
        let background = color(options.background, scheme.background);
        let cell = |setting: Option<TerminalColor>, theme, fallback| {
            setting
                .map(|value| match value {
                    TerminalColor::Rgb(rgb) => CellColor::Rgb(Color::srgb(rgb)),
                    TerminalColor::CellForeground => CellColor::Foreground,
                    TerminalColor::CellBackground => CellColor::Background,
                })
                .or(theme)
                .unwrap_or(fallback)
        };
        Self {
            foreground,
            background,
            cell_alpha: options
                .background_opacity
                .filter(|_| options.background_opacity_cells)
                .unwrap_or(1.0),
            cursor: cell(
                options.cursor_color,
                scheme.cursor_color,
                CellColor::Rgb(foreground),
            ),
            text: cell(
                options.cursor_text,
                scheme.cursor_text,
                CellColor::Rgb(background),
            ),
            tint_selection: options.selection_background.is_none()
                && scheme.selection_background.is_none(),
            selection: [
                cell(
                    options.selection_foreground,
                    scheme.selection_foreground,
                    CellColor::Foreground,
                ),
                cell(
                    options.selection_background,
                    scheme.selection_background,
                    CellColor::Background,
                ),
            ],
            colors,
            bold_is_bright: options.bold_is_bright,
            minimum: options.minimum_contrast,
        }
    }

    pub(super) fn caret(&self, style: Style) -> [Color; 2] {
        self.pair(style, [self.cursor, self.text])
    }

    pub(super) fn selected(&self, style: Style) -> [Color; 2] {
        let [fg, mut bg] = self.pair(style, self.selection);
        if self.tint_selection {
            bg = terminal::selection(bg, self.colors[4]);
        }
        [fg, bg]
    }

    fn pair(&self, style: Style, pair: [CellColor; 2]) -> [Color; 2] {
        let (fg, bg) = self.style(style);
        pair.map(|color| match color {
            CellColor::Rgb(rgb) => rgb,
            CellColor::Foreground => fg,
            CellColor::Background => bg,
        })
    }

    pub(super) fn resolve(&self, ink: Ink, default: Color) -> Color {
        match ink {
            Ink::Default => default,
            Ink::Indexed(index) => self.colors[usize::from(index)],
            Ink::Rgb(r, g, b) => Color::srgb_u8(r, g, b),
        }
    }

    pub(super) fn style(&self, style: Style) -> (Color, Color) {
        let fg = match style.fg {
            Ink::Indexed(i @ 0..=7) if style.bold && self.bold_is_bright => Ink::Indexed(i + 8),
            ink => ink,
        };
        let foreground = self.resolve(fg, self.foreground);
        let background = self.resolve(style.bg, self.background);
        if style.inverse {
            (background, foreground)
        } else {
            (foreground, background)
        }
    }

    pub(super) fn readable(&self, run: &Run, fg: Color, bg: Color) -> Color {
        let exempt = run.text.chars().all(|ch| {
            ch == ' '
                || matches!(u32::from(ch),
            0x2500..=0x259f | 0xe0b0..=0xe0d7 | 0x1_fb00..=0x1_fbff | 0x1_cc00..=0x1_cebf)
        });
        let fg = if exempt {
            fg
        } else {
            terminal::ensure(fg, bg, self.minimum)
        };
        if run.style.faint {
            fg.alpha(terminal::FAINT)
        } else {
            fg
        }
    }
}

pub(crate) fn server_colors(model: &super::S, dark: bool) -> muxy_protocol::TerminalColors {
    window_colors(model, dark, crate::state::window::Win::Main)
}
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Normalized color to RGB bytes"
)]
pub(crate) fn window_colors(
    model: &super::S,
    dark: bool,
    win: crate::state::window::Win,
) -> muxy_protocol::TerminalColors {
    let opts = &model.terminal.options;
    let theme = if win == crate::state::window::Win::Main {
        model.settings.appearance.theme(dark)
    } else {
        model.theme(win, dark)
    };
    let scheme = model.scheme(theme, dark);
    let p = Palette::new(&scheme, opts);
    let rgb =
        |c: Color| [c.r, c.g, c.b].map(|v| (rune::theme::srgb_encode(v) * 255.0).round() as u8);
    muxy_protocol::TerminalColors {
        foreground: rgb(p.foreground),
        background: rgb(p.background),
        cursor: rgb(p.caret(Style::default())[0]),
        ansi: std::array::from_fn(|i| rgb(p.colors[i])),
        palette: (16..=255)
            .map(|i| (i, rgb(p.colors[usize::from(i)])))
            .collect(),
        cursor_style: opts.cursor_style,
        cursor_blink: opts.cursor_blink,
    }
}
