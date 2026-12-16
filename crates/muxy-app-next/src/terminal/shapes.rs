use muxy_protocol::{Color as Ink, Run, Underline};
use rune::{Color, Shape};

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
            Underline::Single => line(shape, bottom, ink()),
            Underline::Double => {
                let ink = ink();
                shape = line(shape, bottom, ink);
                line(shape, (bottom - 2.0).max(0.0), ink)
            }
            pattern => {
                let ink = ink();
                let (dash, step) = match pattern {
                    Underline::Curly => (1.0, 1.0),
                    Underline::Dotted => (1.0, 2.0),
                    _ => (3.0, 4.0),
                };
                let right = left + width;
                let mut x = left - left % step;
                while x < right && x + step > x {
                    let y = if pattern == Underline::Curly {
                        (bottom - (x % 4.0 - 2.0).abs()).max(0.0)
                    } else {
                        bottom
                    };
                    let start = x.max(left);
                    let end = (x + dash).min(right);
                    shape = shape.rect([start * px, y * px, (end - start) * px, px], ink);
                    x += step;
                }
                shape
            }
        }
    }
}
