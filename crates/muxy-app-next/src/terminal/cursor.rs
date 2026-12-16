use muxy_app_core::settings::TerminalSettings;
use muxy_client::RunGrid;
use muxy_protocol::{Cursor, CursorShape, Run};
use rune::{El, ImePurpose, Live, el, grid, row, text};

use super::{Cache, Font, Frame, Line};

pub(super) struct Overlay {
    cursor: Option<Cursor>,
    offset: Live<[f32; 2]>,
}

fn under(runs: &[Run], column: u16) -> Option<(u16, &Run)> {
    let mut col = 0u16;
    for run in runs {
        let end = col.saturating_add(run.width);
        if column < end {
            return Some((column - col, run));
        }
        col = end;
    }
    None
}

fn cached(cache: &Cache, cursor: Cursor) -> Option<(u16, &Run)> {
    under(&cache.rows.0.get(usize::from(cursor.row))?.runs, cursor.col)
}

impl Overlay {
    pub(super) fn new() -> Self {
        Self {
            cursor: None,
            offset: Live::new([0.0; 2]),
        }
    }

    fn place(&self, c: Cursor, font: &Font, shift: f32) {
        self.offset.set([
            f32::from(c.col) * font.width,
            (f32::from(c.row) + shift) * font.height,
        ]);
    }

    pub(super) fn update(&mut self, grid: &RunGrid, cache: &Cache) -> bool {
        let mut c = grid.cursor;
        c.visible &= c.col < grid.size.cols && c.row < grid.size.rows;
        self.place(c, &cache.appearance.font, cache.slide.shift);
        let Some(old) = self.cursor.replace(c) else {
            return true;
        };
        old.visible != c.visible
            || (c.visible
                && (old.shape != c.shape
                    || cached(cache, old)
                        != grid
                            .rows
                            .get(usize::from(c.row))
                            .and_then(|runs| under(runs, c.col))))
    }

    pub(super) fn view(
        &self,
        cache: &Cache,
        frame: Frame,
        focus: Option<&Live<f32>>,
        preedit: Option<(&str, &str)>,
        settings: &TerminalSettings,
    ) -> El {
        let Some(c) = self.cursor else { return el() };
        let opts = &settings.options;
        let a = &cache.appearance;
        let (w, h) = (a.font.width, a.font.height);
        let scale = f32::from_bits(a.scale);
        self.place(c, &a.font, cache.slide.shift);
        let mut layer = el()
            .absolute(frame.x, frame.y)
            .size(w, h)
            .live_offset(&self.offset)
            .a11y_hidden();
        if focus.is_some() {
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
            layer = layer.child(anchor.absolute(0.0, 0.0));
        }
        if !c.visible {
            return layer;
        }
        let shape = if focus.is_some() {
            c.shape
        } else {
            CursorShape::Hollow
        };
        let natural = if shape == CursorShape::Hollow {
            1.0
        } else {
            scale.recip()
        };
        let stroke = opts.cursor_thickness.apply(natural, scale).min(w).min(h);
        let cell = cached(cache, c);
        let [bg, fg] = a
            .palette
            .caret(cell.map(|(_, run)| run.style).unwrap_or_default());
        let ink = bg.alpha(opts.cursor_opacity);
        let mut cursor = match shape {
            CursorShape::Bar => el().absolute(0.0, 0.0).size(stroke, h).fill(ink),
            CursorShape::Underline => el().absolute(0.0, h - stroke).size(w, stroke).fill(ink),
            CursorShape::Hollow => el().absolute(0.0, 0.0).size(w, h).border(stroke, ink),
            _ => {
                let mut block = el()
                    .absolute(0.0, 0.0)
                    .size(w, h)
                    .clip_rounded(0.0)
                    .fill(ink);
                if let Some((offset, run)) = cell
                    && !run.style.invisible
                {
                    let mut line = Line::default();
                    a.font
                        .draw(&mut line, a.cells(), (usize::from(c.row), 0), run, fg);
                    let row = line.finish(&[], a.font.style, false).text;
                    block = block.child(
                        grid(run.width, w, h, vec![row])
                            .absolute(-f32::from(offset) * w, 0.0)
                            .size(f32::from(run.width) * w, h),
                    );
                }
                block
            }
        };
        if let Some(opacity) = focus {
            cursor = cursor.live_opacity(opacity);
        }
        layer.child(cursor)
    }
}
