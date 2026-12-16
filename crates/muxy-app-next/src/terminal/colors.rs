use muxy_app_core::settings::TerminalOptions;
use muxy_protocol::{Color as Ink, Run, Style};
use muxy_ui_next::theme::{ColorScheme, terminal};
use rune::Color;

#[derive(PartialEq)]
pub(super) struct Palette {
    pub background: Color,
    foreground: Color,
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
        Self {
            foreground: color(options.foreground, scheme.foreground),
            background: color(options.background, scheme.background),
            colors,
            bold_is_bright: options.bold_is_bright,
            minimum: options.minimum_contrast,
        }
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
