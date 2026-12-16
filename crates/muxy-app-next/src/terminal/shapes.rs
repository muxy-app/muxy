use muxy_protocol::{Color as Ink, Run, Underline};
use rune::{Color, LineCap, Path, Shape};

use super::rows::Line;

#[path = "box_drawing.rs"]
mod box_drawing;

#[derive(Clone, Copy)]
pub(super) struct Cells {
    w: f32,
    h: f32,
    px: f32,
}

impl Cells {
    pub(super) fn new(width: f32, height: f32, scale: f32) -> Self {
        Self {
            w: (width * scale).round(),
            h: (height * scale).round(),
            px: scale.recip(),
        }
    }

    pub(super) fn underline(self, shape: Shape, c: &std::ops::Range<u16>, fg: Color) -> Shape {
        let w = self.w * self.px;
        shape.rect(
            [
                f32::from(c.start) * w,
                (self.h - 2.0).max(0.0) * self.px,
                f32::from(c.end - c.start) * w,
                self.px,
            ],
            fg,
        )
    }

    pub(super) fn decorate(
        self,
        mut shape: Shape,
        col: u16,
        run: &Run,
        fg: Color,
        resolve: impl FnOnce(Ink) -> Color,
    ) -> Shape {
        let style = run.style;
        let left = f32::from(col) * self.w;
        let width = f32::from(run.width) * self.w;
        let px = self.px;
        let line =
            |shape: Shape, y: f32, color| shape.rect([left * px, y * px, width * px, px], color);
        if style.strikethrough {
            shape = line(shape, (self.h / 2.0).round().min(self.h - 1.0), fg);
        }
        if style.overline {
            shape = line(shape, 0.0, fg);
        }
        let ink = || resolve(style.underline_color).alpha(fg.a);
        let bottom = (self.h - 2.0).max(0.0);
        match style.underline {
            Underline::None => shape,
            Underline::Single => {
                self.underline(shape, &(col..col.saturating_add(run.width)), ink())
            }
            Underline::Double => {
                let ink = ink();
                shape = line(shape, bottom, ink);
                line(shape, (bottom - 2.0).max(0.0), ink)
            }
            pattern => {
                let ink = ink();
                let (dash, step): (f32, f32) = match pattern {
                    Underline::Curly => (1.0, 1.0),
                    Underline::Dotted => (1.0, 2.0),
                    _ => (3.0, 4.0),
                };
                let right = left + width;
                let mut x = left;
                while x < right && x + step > x {
                    let y = if pattern == Underline::Curly {
                        (bottom - (x % 4.0 - 2.0).abs()).max(0.0)
                    } else {
                        bottom
                    };
                    shape = shape.rect([x * px, y * px, dash.min(right - x) * px, px], ink);
                    x += step;
                }
                shape
            }
        }
    }

    pub(super) fn symbol(
        self,
        line: &mut Line,
        row: usize,
        col: u16,
        run: &Run,
        fg: Color,
    ) -> bool {
        let Some(ch) = run.text.chars().next() else {
            return false;
        };
        if ch.len_utf8() != run.text.len() {
            return false;
        }
        let glyph = Glyph {
            x: self.w * f32::from(col),
            w: self.w * f32::from(run.width),
            h: self.h,
            px: self.px,
            fg,
        };
        let mut take_shape = || std::mem::take(&mut line.shape);
        line.shape = match u32::from(ch) {
            cp @ 0x2500..=0x257f => glyph.box_drawing(take_shape(), cp),
            cp @ 0x2591..=0x2593 => {
                line.alternating_shade = self.h % 2.0 != 0.0;
                glyph.shade(
                    take_shape(),
                    cp - 0x2590,
                    line.alternating_shade && !row.is_multiple_of(2),
                )
            }
            0x2580..=0x259f => glyph.block(take_shape(), ch),
            cp @ 0x2800..=0x28ff => glyph.braille(take_shape(), cp - 0x2800),
            cp @ 0xe0b0..=0xe0bf => glyph.powerline(take_shape(), cp),
            _ => return false,
        };
        true
    }
}

struct Glyph {
    x: f32,
    w: f32,
    h: f32,
    px: f32,
    fg: Color,
}

impl Glyph {
    fn point(&self, x: f32, y: f32) -> [f32; 2] {
        [(self.x + x) * self.px, y * self.px]
    }

    fn rect(&self, shape: Shape, x: f32, y: f32, w: f32, h: f32) -> Shape {
        let [left, top] = self.point(x, y);
        shape.rect([left, top, w * self.px, h * self.px], self.fg)
    }

    fn block(&self, mut shape: Shape, ch: char) -> Shape {
        let eighths: &[[u8; 4]] = match ch {
            '▀' => &[[0, 0, 8, 4]],
            '▁' => &[[0, 7, 8, 8]],
            '▂' => &[[0, 6, 8, 8]],
            '▃' => &[[0, 5, 8, 8]],
            '▄' => &[[0, 4, 8, 8]],
            '▅' => &[[0, 3, 8, 8]],
            '▆' => &[[0, 2, 8, 8]],
            '▇' => &[[0, 1, 8, 8]],
            '█' => &[[0, 0, 8, 8]],
            '▉' => &[[0, 0, 7, 8]],
            '▊' => &[[0, 0, 6, 8]],
            '▋' => &[[0, 0, 5, 8]],
            '▌' => &[[0, 0, 4, 8]],
            '▍' => &[[0, 0, 3, 8]],
            '▎' => &[[0, 0, 2, 8]],
            '▏' => &[[0, 0, 1, 8]],
            '▐' => &[[4, 0, 8, 8]],
            '▔' => &[[0, 0, 8, 1]],
            '▕' => &[[7, 0, 8, 8]],
            '▖' => &[[0, 4, 4, 8]],
            '▗' => &[[4, 4, 8, 8]],
            '▘' => &[[0, 0, 4, 4]],
            '▙' => &[[0, 0, 4, 4], [0, 4, 8, 8]],
            '▚' => &[[0, 0, 4, 4], [4, 4, 8, 8]],
            '▛' => &[[0, 0, 8, 4], [0, 4, 4, 8]],
            '▜' => &[[0, 0, 8, 4], [4, 4, 8, 8]],
            '▝' => &[[4, 0, 8, 4]],
            '▞' => &[[4, 0, 8, 4], [0, 4, 4, 8]],
            '▟' => &[[4, 0, 8, 4], [0, 4, 8, 8]],
            _ => return shape,
        };

        let x = |n: u8| (self.w * f32::from(n) / 8.0).round();
        let y = |n: u8| (self.h * f32::from(n) / 8.0).round();
        for &[l, t, r, b] in eighths {
            shape = self.rect(shape, x(l), y(t), x(r) - x(l), y(b) - y(t));
        }
        shape
    }

    fn shade(&self, mut shape: Shape, density: u32, mut odd: bool) -> Shape {
        let mut y = 0.0;
        while y < self.h {
            if odd && density == 3 {
                shape = self.rect(shape, 0.0, y, self.w, 1.0);
            } else if !odd || density >= 2 {
                let mut x = (self.x + f32::from(odd)) % 2.0;
                while x < self.w {
                    shape = self.rect(shape, x, y, 1.0, 1.0);
                    x += 2.0;
                }
            }
            odd = !odd;
            y += 1.0;
        }
        shape
    }

    fn braille(&self, mut shape: Shape, mask: u32) -> Shape {
        let r = (self.w / 8.0).max(0.5) * self.px;
        for (row, bits) in [[0, 3], [1, 4], [2, 5], [6, 7]].into_iter().enumerate() {
            for (col, bit) in bits.into_iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    let [x, y] = self.point(
                        self.w * [0.25, 0.75][col],
                        self.h * [0.125, 0.375, 0.625, 0.875][row],
                    );
                    shape = shape.rounded_rect([x - r, y - r, 2.0 * r, 2.0 * r], r, self.fg);
                }
            }
        }
        shape
    }

    fn powerline(&self, shape: Shape, cp: u32) -> Shape {
        let (w, h) = (self.w, self.h);
        let right = matches!(
            cp,
            0xe0b0 | 0xe0b1 | 0xe0b4 | 0xe0b5 | 0xe0b8 | 0xe0b9 | 0xe0bc | 0xe0bd
        );
        let (edge, tip) = if right { (0.0, w) } else { (w, 0.0) };
        let top = self.point(edge, 0.0);
        let bottom = self.point(edge, h);
        let filled = cp.is_multiple_of(2);
        if cp < 0xe0b4 {
            let arrow = [top, self.point(tip, h / 2.0), bottom];
            return if filled {
                shape.fill(arrow, self.fg)
            } else {
                shape.stroke_with(arrow, false, self.px, LineCap::Butt, self.fg)
            };
        }
        let path = if cp < 0xe0b8 {
            let r = w.min(h / 2.0);
            let dx = if right { r } else { -r };
            let side = edge + dx;
            let control = edge + dx * QUARTER_CIRCLE_CONTROL;
            Path::new()
                .move_to(top)
                .cubic_to(
                    self.point(control, 0.0),
                    self.point(side, r * (1.0 - QUARTER_CIRCLE_CONTROL)),
                    self.point(side, r),
                )
                .line_to(self.point(side, h - r))
                .cubic_to(
                    self.point(side, h - r * (1.0 - QUARTER_CIRCLE_CONTROL)),
                    self.point(control, h),
                    bottom,
                )
        } else {
            let (start, end) = if cp < 0xe0bc {
                (top, self.point(tip, h))
            } else {
                (bottom, self.point(tip, 0.0))
            };
            if !filled {
                return shape.segment(start, end, self.px, LineCap::Butt, self.fg);
            }
            let corner = if cp < 0xe0bc { bottom } else { top };
            return shape.fill([start, corner, end], self.fg);
        };
        if filled {
            shape.fill_path(&path, self.fg)
        } else {
            shape.stroke_path(&path, self.px, LineCap::Butt, self.fg)
        }
    }
}

const QUARTER_CIRCLE_CONTROL: f32 = 0.552_284_8;
