use crate::{Paint, Style};
use gpui::{Bounds, PathBuilder, Pixels, Point, Window, fill, linear_color_stop, linear_gradient};

#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub color: crate::Color,
    pub offset: Point<Pixels>,
    pub blur: Pixels,
    pub spread: Pixels,
}

#[derive(Clone, Copy, Debug)]
pub struct Gradient {
    pub angle: f32,
    pub from: Paint,
    pub to: Paint,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Segment {
    Line(Point<Pixels>),
    Cubic {
        end: Point<Pixels>,
        first: Point<Pixels>,
        second: Point<Pixels>,
    },
}

pub struct DrawingContext<'a> {
    pub(crate) window: &'a mut Window,
    pub(crate) style: &'a Style,
}

impl std::fmt::Debug for DrawingContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrawingContext").finish_non_exhaustive()
    }
}

impl DrawingContext<'_> {
    pub fn request_animation_frame(&self) {
        self.window.request_animation_frame();
    }

    pub fn outline(
        &mut self,
        bounds: Bounds<Pixels>,
        radius: Pixels,
        width: crate::BorderWidth,
        dashed: bool,
        paint: impl Into<Paint>,
    ) {
        let border = if dashed {
            gpui::BorderStyle::Dashed
        } else {
            gpui::BorderStyle::Solid
        };
        self.window.paint_quad(
            gpui::outline(bounds, self.style.paint(paint), border)
                .border_widths(self.style.border_width(width))
                .corner_radii(radius),
        );
    }

    pub fn rect(&mut self, bounds: Bounds<Pixels>, radius: Pixels, paint: impl Into<Paint>) {
        self.window
            .paint_quad(fill(bounds, self.style.paint(paint)).corner_radii(radius));
    }

    pub fn stroke(
        &mut self,
        points: impl IntoIterator<Item = Point<Pixels>>,
        width: Pixels,
        dash: Option<Pixels>,
        paint: impl Into<Paint>,
    ) {
        let mut points = points.into_iter();
        let Some(first) = points.next() else { return };
        let mut builder = PathBuilder::stroke(width);
        if let Some(dash) = dash {
            builder = builder.dash_array(&[dash, dash]);
        }
        builder.move_to(first);
        for next in points {
            builder.line_to(next);
        }
        if let Ok(path) = builder.build() {
            self.window.paint_path(path, self.style.paint(paint));
        }
    }

    pub fn fill(
        &mut self,
        start: Point<Pixels>,
        segments: impl IntoIterator<Item = Segment>,
        paint: impl Into<Paint>,
    ) {
        let mut builder = PathBuilder::fill();
        builder.move_to(start);
        for segment in segments {
            match segment {
                Segment::Line(end) => builder.line_to(end),
                Segment::Cubic { end, first, second } => {
                    builder.cubic_bezier_to(end, first, second);
                }
            }
        }
        builder.close();
        if let Ok(path) = builder.build() {
            self.window.paint_path(path, self.style.paint(paint));
        }
    }

    pub fn gradient_polygon(&mut self, points: &[Point<Pixels>], gradient: Gradient) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        let mut builder = PathBuilder::fill();
        builder.move_to(*first);
        for point in rest {
            builder.line_to(*point);
        }
        builder.close();
        if let Ok(path) = builder.build() {
            let paint = linear_gradient(
                gradient.angle,
                linear_color_stop(self.style.paint(gradient.from), 0.0),
                linear_color_stop(self.style.paint(gradient.to), 1.0),
            );
            self.window
                .paint_path(path, paint.opacity(gradient.opacity));
        }
    }
}

fn matrix_runs(
    side: usize,
    dark: impl Fn(usize, usize) -> bool,
    mut emit: impl FnMut(usize, usize, usize),
) {
    for y in 0..side {
        let mut x = 0;
        while x < side {
            if !dark(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            x += 1;
            while x < side && dark(x, y) {
                x += 1;
            }
            emit(start, y, x - start);
        }
    }
}

fn units(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

impl crate::Drawing {
    pub fn matrix(
        style: &Style,
        side: usize,
        quiet_zone: usize,
        dark: impl Fn(usize, usize) -> bool + 'static,
    ) -> Self {
        Self::new(style, move |bounds, drawing| {
            drawing.rect(bounds, gpui::px(0.0), crate::color::white());
            let span = units(side.saturating_add(quiet_zone.saturating_mul(2)));
            if span == 0.0 {
                return;
            }
            let module = (bounds.size.width.min(bounds.size.height) / span).floor();
            let inset = |available| (available - module * span) / 2.0;
            let origin =
                bounds.origin + gpui::point(inset(bounds.size.width), inset(bounds.size.height));
            matrix_runs(side, dark, |x, y, length| {
                let at = origin
                    + gpui::point(
                        module * units(x.saturating_add(quiet_zone)),
                        module * units(y.saturating_add(quiet_zone)),
                    );
                let run = gpui::size(module * units(length), module);
                drawing.rect(Bounds::new(at, run), gpui::px(0.0), crate::color::black());
            });
        })
    }
}

#[cfg(test)]
mod tests {
    use super::matrix_runs;

    #[test]
    fn runs_preserve_separate_marks_and_never_read_past_a_dark_edge() {
        let input = [[true, false, true], [false; 3], [true; 3]];
        let mut decoded = [[false; 3]; 3];
        matrix_runs(
            input.len(),
            |x, y| input[y][x],
            |x, y, width| {
                decoded[y][x..x + width].fill(true);
            },
        );
        assert_eq!(decoded, input);
    }
}
