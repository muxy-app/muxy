use muxy_app_core::settings::TerminalSettings;
use muxy_protocol::{Cursor, CursorShape, Run};
use rune::{El, ImePurpose, Live, el, grid, row, text};

use super::{Cache, Font, Frame, Line};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Hidden,
    Hollow,
    Focused,
}

fn under(cache: &Cache, cursor: Cursor) -> Option<(u16, &Run)> {
    let runs = &cache.rows.0.get(usize::from(cursor.row))?.runs;
    let mut col = 0u16;
    for run in runs.iter() {
        let end = col.saturating_add(run.width);
        if cursor.col < end {
            return Some((cursor.col - col, run));
        }
        col = end;
    }
    None
}

pub(super) fn offset(c: Cursor, font: &Font, shift: f32) -> [f32; 2] {
    [
        f32::from(c.col) * font.width,
        (f32::from(c.row) + shift) * font.height,
    ]
}

pub(super) fn ime(
    cache: &Cache,
    frame: Frame,
    position: &Live<[f32; 2]>,
    preedit: Option<(&str, &str)>,
    settings: &TerminalSettings,
) -> El {
    let a = &cache.appearance;
    let (w, h) = (a.font.width, a.font.height);
    let scale = f32::from_bits(a.scale);
    let layer = el()
        .absolute(frame.x, frame.y)
        .size(w, h)
        .live_offset(position)
        .a11y_hidden();
    let anchor = el()
        .size(scale.recip(), h)
        .ime_cursor()
        .ime_option_as_alt_mode(crate::state::input::option_mode(
            settings.macos_option_as_alt,
        ))
        .ime_purpose(ImePurpose::Terminal);
    if let Some((prefix, suffix)) = preedit {
        let (ink, background) = a.palette.style(muxy_protocol::Style::default());
        let marked = |s: &str| {
            text(s.to_owned())
                .font(a.font.style.tracking(0.0))
                .color(ink)
                .text_decoration(text::TextDecoration::underline(0..s.len()).color(ink))
        };
        let mut line = row().absolute(0.0, 0.0).h(h).fill(background);
        if !prefix.is_empty() {
            line = line.child(marked(prefix));
        }
        line = line.child(anchor.fill(ink));
        if !suffix.is_empty() {
            line = line.child(marked(suffix));
        }
        return layer.child(line);
    }
    layer.child(anchor.absolute(0.0, 0.0))
}

pub(super) fn paint(cache: &Cache, frame: Frame, caret: Cursor, opacity: &Live<f32>) -> El {
    let style = &cache.appearance;
    let (width, height) = (style.font.width, style.font.height);
    let [dx, dy] = offset(caret, &style.font, cache.slide.shift);
    let (x, y) = (frame.x + dx, frame.y + dy);
    let scale = f32::from_bits(style.scale);
    let focused = cache.cursor == Mode::Focused;
    let shape = if focused {
        caret.shape
    } else {
        CursorShape::Hollow
    };
    let natural = if shape == CursorShape::Hollow {
        1.0
    } else {
        scale.recip()
    };
    let stroke = style
        .cursor_thickness
        .apply(natural, scale)
        .min(width)
        .min(height);
    let cell = under(cache, caret);
    let [bg, fg] = style
        .palette
        .caret(cell.map(|(_, run)| run.style).unwrap_or_default());
    let ink = bg.alpha(style.cursor_opacity);
    let cursor = match shape {
        CursorShape::Bar => el().absolute(x, y).size(stroke, height).fill(ink),
        CursorShape::Underline => el()
            .absolute(x, y + height - stroke)
            .size(width, stroke)
            .fill(ink),
        CursorShape::Hollow => el().absolute(x, y).size(width, height).border(stroke, ink),
        _ => {
            let mut block = el()
                .absolute(x, y)
                .size(width, height)
                .clip_rounded(0.0)
                .fill(ink);
            if let Some((offset, run)) = cell
                && !run.style.invisible
            {
                let mut line = Line::default();
                style.font.draw(
                    &mut line,
                    style.cells(),
                    (usize::from(caret.row), 0),
                    run,
                    fg,
                );
                let row = line.finish(&[], style.font.style, false).text;
                block = block.child(
                    grid(run.width, width, height, vec![row])
                        .absolute(-f32::from(offset) * width, 0.0)
                        .size(f32::from(run.width) * width, height),
                );
            }
            block
        }
    };
    let cursor = cursor.a11y_hidden();
    if focused {
        cursor.live_opacity(opacity)
    } else {
        cursor
    }
}
