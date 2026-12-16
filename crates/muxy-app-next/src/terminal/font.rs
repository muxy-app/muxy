use std::ops::RangeInclusive;

use muxy_app_core::settings::TerminalSettings;
use muxy_protocol::Run;
use muxy_ui_next::theme::terminal;
use rune::{Color, Family, TextStyle, text};

use super::{rows::Line, shapes::Cells};

#[derive(PartialEq)]
pub(super) struct Font {
    pub width: f32,
    pub height: f32,
    pub style: TextStyle,
    emoji: TextStyle,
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
        let _synchronous_metrics = text::with_families("system-ui", "ui-monospace");
        let advance = text::advance("M", style);
        let width = font.cell_width.apply(advance, scale);
        let extents = text::primary_extents(style);
        let natural = extents.map_or_else(|| style.line_px(), |(a, d)| (a + d) * style.size);
        let height = settings.cell_height.apply(natural, scale);
        let fixed = text::ascii_metrics(style).is_some_and(|(_, _, mono)| mono);
        let line_height = |size: f32, baseline: f32| {
            extents.map_or(height, |(a, d)| {
                let pixels = size * scale;
                let offset = (a * pixels).round() - (d * pixels).round();
                (2.0 * (baseline * scale).round() - offset).max(1.0) / scale
            })
        };
        let baseline = extents.map_or(height, |(a, d)| f32::midpoint(height, (a - d) * style.size));
        let mut emoji = style;
        emoji.size = (2.0 * width)
            .min(height)
            .min((natural * scale).ceil() / scale);
        let bitmap_bottom = emoji.size / 10.0;
        emoji.line_height = line_height(
            emoji.size,
            f32::midpoint(height, emoji.size) - bitmap_bottom,
        );
        Self {
            width,
            height,
            style: style
                .lh(line_height(style.size, baseline))
                .tracking(width - advance),
            emoji,
            faces,
            maps,
            fixed,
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
            } else if cfg!(target_os = "macos")
                && run.width == 2
                && !run.text.contains('\u{fe0e}')
                && run.text.chars().any(|c| {
                    matches!(c, '\u{fe0f}' | '\u{20e3}')
                        || text::engine::unicode::UnicodeData::new().is_emoji_presentation(c)
                })
            {
                font = self.emoji;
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
