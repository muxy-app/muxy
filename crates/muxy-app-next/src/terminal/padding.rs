use muxy_app_core::settings::{PaddingColor, TerminalOptions};
use muxy_protocol::{CellSize, MAX_COLS, MAX_ROWS, Run, Size};
use rune::{Color, El, Shape, canvas, el};

use super::{Appearance, Palette, Rows};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub size: Size,
    pub cell: CellSize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    color: PaddingColor,
}

impl Frame {
    pub(crate) fn fitting(size: Size, cell: [f32; 2], scale: f32, opts: &TerminalOptions) -> Self {
        let w = cell[0] * f32::from(size.cols) + opts.padding_x.iter().sum::<f32>();
        let h = cell[1] * f32::from(size.rows) + opts.padding_y.iter().sum::<f32>();
        Self {
            size,
            ..Self::new([0.0, 0.0, w, h], cell, scale, opts)
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn new(
        [left, top, width, height]: [f32; 4],
        [cw, ch]: [f32; 2],
        scale: f32,
        options: &TerminalOptions,
    ) -> Self {
        let axis = |origin: f32, space: f32, [start, end]: [f32; 2], cell: f32, limit| {
            let available = (space - start - end).max(0.0);
            let count = (available / cell).floor().clamp(1.0, f32::from(limit)) as u16;
            let spare = if options.padding_balance {
                (available - cell * f32::from(count)).max(0.0) / 2.0
            } else {
                0.0
            };
            let pos = ((origin + start + spare) * scale).round() / scale - origin;
            (pos, count, (cell * scale).round().clamp(1.0, 4096.0) as u16)
        };
        let (x, cols, w) = axis(left, width, options.padding_x, cw, MAX_COLS);
        let (y, rows, h) = axis(top, height, options.padding_y, ch, MAX_ROWS);
        Self {
            size: Size { cols, rows },
            cell: CellSize {
                width: w,
                height: h,
            },
            x,
            y,
            width,
            height,
            color: options.padding_color,
        }
    }

    pub(super) fn draw(
        self,
        rows: &Rows,
        style: &Appearance,
        key: String,
        shift: f32,
        pictures: &[super::Picture],
    ) -> El {
        let (cw, ch) = (style.font.width, style.font.height);
        let bounds = |el: El| {
            el.absolute(self.x, self.y)
                .size(
                    cw * f32::from(self.size.cols),
                    ch * f32::from(self.size.rows),
                )
                .clip_rounded(0.0)
        };
        let padding = (self.color != PaddingColor::Background)
            .then(|| self.padding(rows, style, shift))
            .filter(|shape| !shape.is_empty());
        let pane = padding
            .map_or_else(el, canvas)
            .size(self.width, self.height);
        if shift == 0.0 && pictures.is_empty() {
            return pane.child(bounds(rows.text(self.size.cols, cw, ch).key(key)));
        }
        let grid = bounds(el());
        if shift == 0.0 {
            pane.child(rows.composite(grid, self.size.cols, [cw, ch], key, pictures))
        } else {
            let visible = f32::from(self.size.rows) + 1.0;
            let layer = el().absolute(0.0, shift * ch).w_full().h(visible * ch);
            pane.child(grid.child(rows.composite(layer, self.size.cols, [cw, ch], key, pictures)))
        }
    }

    fn padding(self, rows: &Rows, style: &Appearance, shift: f32) -> Shape {
        let palette = &style.palette;
        let (cw, ch) = (style.font.width, style.font.height);
        let Size { cols, rows: height } = self.size;
        let right = self.x + cw * f32::from(cols);
        let bottom = self.y + ch * f32::from(height);
        let mut shape = Shape::default();
        let count = height + u16::from(shift != 0.0);
        for (i, row) in (0..count).zip(&rows.0) {
            let vertical = (i == 0 || i + 1 == count)
                && (self.color == PaddingColor::ExtendAlways || extend(&row.runs, cols, palette));
            let (mut col, y) = (0u16, self.y + ch * (f32::from(i) + shift));
            let edge = y.max(self.y);
            let extent = (y + ch).min(bottom) - edge;
            for run in &*row.runs {
                let start = col;
                col = col.saturating_add(run.width).min(cols);
                if col == start || (!vertical && start != 0 && col != cols) {
                    continue;
                }
                let (fg, bg) = palette.style(run.style);
                let ink = if run.text.starts_with('█') { fg } else { bg };
                if ink == palette.background {
                    continue;
                }
                let mut fill = |rect: [f32; 4]| {
                    if rect[2] > 0.0 && rect[3] > 0.0 {
                        shape =
                            std::mem::take(&mut shape).rect(rect, ink.alpha(palette.cell_alpha));
                    }
                };
                if start == 0 {
                    fill([0.0, edge, self.x, extent]);
                }
                if col == cols {
                    fill([right, edge, self.width - right, extent]);
                }
                if vertical {
                    let x = if start == 0 {
                        0.0
                    } else {
                        self.x + cw * f32::from(start)
                    };
                    let end = if col == cols {
                        self.width
                    } else {
                        self.x + cw * f32::from(col)
                    };
                    if i == 0 {
                        fill([x, 0.0, end - x, self.y]);
                    }
                    if i + 1 == count {
                        fill([x, bottom, end - x, self.height - bottom]);
                    }
                }
            }
        }
        shape
    }
}

fn extend(runs: &[Run], cols: u16, palette: &Palette) -> bool {
    let mut width = 0u16;
    for run in runs.iter().filter(|r| r.width != 0) {
        if palette.resolve(run.style.bg, palette.background) == palette.background
            || run.text.chars().any(|c| matches!(c, '\u{e0b0}'..='\u{e0c8}' | '\u{e0ca}' | '\u{e0cc}'..='\u{e0d2}' | '\u{e0d4}'))
        {
            return false;
        }
        width = width.saturating_add(run.width);
        if width >= cols {
            return true;
        }
    }
    false
}

impl Rows {
    pub(super) fn header_background(&self, size: Size, palette: &Palette) -> Option<Color> {
        let rows = &self.0[..self.0.len().min(usize::from(size.rows))];
        if rows.iter().all(|row| {
            row.runs.first().is_none_or(|r| {
                r.width > 0 && !r.style.inverse && r.style.bg == muxy_protocol::Color::Default
            })
        }) {
            return None;
        }
        let mut counts = Vec::new();
        for row in rows {
            for col in [0, size.cols.saturating_sub(1)] {
                let mut end = 0u16;
                let ink = row
                    .runs
                    .iter()
                    .find(|r| {
                        end = end.saturating_add(r.width);
                        end > col
                    })
                    .map_or(palette.background, |r| palette.style(r.style).1);
                if let Some((_, n)) = counts.iter_mut().find(|(color, _)| *color == ink) {
                    *n += 1;
                } else {
                    counts.push((ink, 1));
                }
            }
        }
        counts
            .into_iter()
            .find(|&(c, n)| n > rows.len() && c != palette.background)
            .map(|(c, _)| c)
    }
}
