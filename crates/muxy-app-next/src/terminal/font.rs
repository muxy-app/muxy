use std::ops::RangeInclusive;

use muxy_app_core::settings::TerminalSettings;
use muxy_protocol::{MAX_COLS, MAX_ROWS, Run, Size};
use muxy_ui_next::theme::terminal;
use rune::{Color, Family, TextStyle, text};

use super::{rows::Line, shapes::Cells};

#[derive(PartialEq)]
pub(super) struct Font {
    pub width: f32,
    pub height: f32,
    pub style: TextStyle,
    faces: [Family; 4],
    maps: Vec<(RangeInclusive<u32>, Family)>,
    fixed: bool,
}

fn family(names: &[String]) -> Family {
    match names {
        [] => Family::SystemMono,
        [name] if name == "monospace" => Family::SystemMono,
        [name] if !name.contains(',') => Family::intern(name),
        _ => Family::intern(
            &names
                .iter()
                .map(|name| {
                    if name == "monospace" {
                        "ui-monospace".to_owned()
                    } else {
                        format!("\"{name}\"")
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
        ),
    }
}

impl Font {
    pub(super) fn new(settings: &TerminalSettings, scale: f32) -> Self {
        let font = &settings.font;
        let base = family(&settings.font_families);
        let faces = [
            &settings.font_families,
            &font.bold,
            &font.italic,
            &font.bold_italic,
        ]
        .map(|names| {
            if names.is_empty() {
                base
            } else {
                family(names)
            }
        });
        let maps = font
            .codepoints
            .iter()
            .rev()
            .map(|m| (m.start..=m.end, family(std::slice::from_ref(&m.family))))
            .collect();
        let features = font
            .features
            .iter()
            .map(|(key, value)| format!("'{key}' {value}"))
            .collect::<Vec<_>>()
            .join(", ");
        let style = terminal::text(settings.font_size)
            .family(base)
            .intern_features(&features);
        let advance = text::advance("M", style);
        let width = font.cell_width.apply(advance, scale);
        let natural = text::primary_extents(style)
            .map_or_else(|| style.line_px(), |(a, d)| (a + d) * style.size);
        let height = settings.cell_height.apply(natural, scale);
        let fixed = text::ascii_metrics(style).is_some_and(|(_, _, mono)| mono);
        Self {
            width,
            height,
            style: style.lh(height).tracking(width - advance),
            faces,
            maps,
            fixed,
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn viewport(&self, width: f32, height: f32) -> Size {
        Size {
            cols: (width / self.width).floor().clamp(1.0, f32::from(MAX_COLS)) as u16,
            rows: (height / self.height)
                .floor()
                .clamp(1.0, f32::from(MAX_ROWS)) as u16,
        }
    }

    fn mapped(&self, text: &str) -> Option<Family> {
        self.maps
            .iter()
            .find(|(range, _)| text.chars().any(|ch| range.contains(&u32::from(ch))))
            .map(|(_, family)| *family)
    }

    pub(super) fn draw(
        &self,
        line: &mut Line,
        cells: Cells,
        (row, col): (usize, u16),
        run: &Run,
        fg: Color,
    ) {
        let style = run.style;
        let face = usize::from(style.bold) + 2 * usize::from(style.italic);
        let mut font = self.style.family(self.faces[face]);
        if style.bold {
            font.weight = terminal::BOLD;
        }
        font.italic = style.italic;
        if !run.text.is_ascii() || run.text.len() != usize::from(run.width) {
            if let Some(family) = self.mapped(&run.text) {
                font.family = family;
            } else if cells.symbol(line, row, col, run, fg) {
                return;
            }
            line.pin(col, run.width, &run.text, font, fg);
            return;
        }
        let track = face == 0 && self.fixed;
        let mut start = col;
        if !track || self.maps.iter().any(|(range, _)| *range.start() < 128) {
            for at in col..col.saturating_add(run.width) {
                let i = usize::from(at - col);
                let glyph = &run.text[i..=i];
                let mapped = self.mapped(glyph);
                if track && mapped.is_none() {
                    continue;
                }
                line.ascii(start, &run.text[usize::from(start - col)..i], fg, style);
                line.pin(at, 1, glyph, font.family(mapped.unwrap_or(font.family)), fg);
                start = at + 1;
            }
        }
        line.ascii(start, &run.text[usize::from(start - col)..], fg, style);
    }
}
