use muxy_ui::runtime::{
    self, AnyElement, Color, IntoElement, Pixels, Point, SharedString, point, px, size,
};
use muxy_ui::theme::Metrics;
use muxy_ui::{
    Align, BorderWidth, Direction, FontFamily, Justify, Length, Radius, Sides, Space, Stack,
    TextStyle,
};

use super::timeline::wave;
use crate::model::AppModel;

pub(super) const W: f32 = 492.0;
pub(super) const H: f32 = 568.0;

pub(super) const CYAN: u32 = 0x22_d3_ee;
pub(super) const BLUE: u32 = 0x4f_8e_f7;
pub(super) const INDIGO: u32 = 0x63_66_f1;
pub(super) const VIOLET: u32 = 0xa7_8b_fa;
pub(super) const ORCHID: u32 = 0xc7_7d_db;
pub(super) const PINK: u32 = 0xec_48_99;
pub(super) const GREEN: u32 = 0x34_d3_99;
pub(super) const AMBER: u32 = 0xfb_bf_24;
pub(super) const WHITE: u32 = 0xff_ff_ff;
pub(super) const BLACK: u32 = 0x00_00_00;
pub(super) const BACKDROP: u32 = 0x0e_0d_13;
pub(super) const INK: u32 = 0x0b_0b_11;
pub(super) const PANEL: u32 = 0x16_15_1d;
pub(super) const RAISED: u32 = 0x20_1e_29;
pub(super) const TEXT: u32 = 0xf2_f0_f7;

pub(super) fn tint(hex: u32, alpha: f32) -> Color {
    let mut color: Color = muxy_ui::color::rgb(hex);
    color.a = alpha;
    color
}

pub(super) fn solid(hex: u32) -> Color {
    muxy_ui::color::rgb(hex)
}

pub(super) fn muted() -> Color {
    tint(WHITE, 0.62)
}

pub(super) fn dim() -> Color {
    tint(WHITE, 0.38)
}

pub(super) fn line() -> Color {
    tint(WHITE, 0.1)
}

pub(crate) fn units(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

pub(super) struct Frame<'a> {
    pub(super) t: f32,
    pub(super) m: Metrics,
    pub(super) style: &'a muxy_ui::Style,
    pub(super) model: &'a AppModel,
}

impl Frame<'_> {
    pub(super) fn px(&self, value: f32) -> Pixels {
        self.m.scaled(value)
    }
}

pub(super) fn place(frame: &Frame, x: f32, y: f32, width: f32, height: f32) -> Stack {
    Stack::block(frame.style)
        .absolute()
        .left(Length::scaled(x))
        .top(Length::scaled(y))
        .width(Length::scaled(width))
        .height(Length::scaled(height))
}

pub(super) fn text(
    frame: &Frame,
    points: f32,
    color: Color,
    content: impl Into<SharedString>,
) -> Stack {
    Stack::block(frame.style)
        .fixed()
        .text_style(TextStyle::default().size(Length::scaled(points)))
        .text_style(TextStyle::default().line_height(Length::scaled(points * 1.4)))
        .text_paint(color)
        .no_wrap()
        .child(content.into())
}

pub(super) fn mono(
    frame: &Frame,
    points: f32,
    color: Color,
    content: impl Into<SharedString>,
) -> Stack {
    text(frame, points, color, content)
        .text_style(TextStyle::default().family(FontFamily::Monospace))
}

fn window_shadow(frame: &Frame) -> Vec<muxy_ui::Shadow> {
    vec![
        muxy_ui::Shadow {
            color: tint(BLACK, 0.55),
            offset: point(px(0.0), frame.px(18.0)),
            blur: frame.px(38.0),
            spread: frame.px(-6.0),
        },
        muxy_ui::Shadow {
            color: tint(BLACK, 0.35),
            offset: point(px(0.0), frame.px(2.0)),
            blur: frame.px(6.0),
            spread: px(0.0),
        },
    ]
}

pub(super) fn card(frame: &Frame, x: f32, y: f32, width: f32, height: f32) -> Stack {
    place(frame, x, y, width, height)
        .radius(Radius::XL)
        .background(solid(PANEL))
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(line())
        .shadows(window_shadow(frame))
}

pub(super) fn app_window(frame: &Frame, x: f32, y: f32, width: f32, height: f32) -> Stack {
    card(frame, x, y, width, height)
        .clip(true)
        .child(traffic_lights(frame, 10.0, 9.0))
}

fn traffic_lights(frame: &Frame, x: f32, y: f32) -> Stack {
    let light = |offset: f32, hex: u32| {
        place(frame, x + offset, y, 7.0, 7.0)
            .radius(Radius::FULL)
            .background(tint(hex, 0.9))
    };
    Stack::block(frame.style)
        .child(light(0.0, 0xff_5f_57))
        .child(light(11.0, 0xfe_bc_2e))
        .child(light(22.0, 0x28_c8_40))
}

pub(super) fn letter_icon(frame: &Frame, side: f32, color: Color, letter: &str) -> Stack {
    Stack::new(frame.style)
        .align(Align::Center)
        .fixed()
        .justify(Justify::Center)
        .size(Length::scaled(side))
        .radius(Radius::scaled(side * 0.26))
        .background(color)
        .text_style(TextStyle::default().size(Length::scaled(side * 0.58)))
        .text_paint(solid(WHITE))
        .child(letter.to_owned())
}

pub(super) fn caption(
    frame: &Frame,
    y: f32,
    opacity: f32,
    color: Color,
    content: impl Into<SharedString>,
) -> Stack {
    place(frame, 0.0, y, W, 28.0)
        .flex_layout(Direction::Row)
        .justify(Justify::Center)
        .opacity(opacity)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .fixed()
                .height(Length::scaled(28.0))
                .padding_on(Sides::HORIZONTAL, Space::scaled(13.0))
                .radius(Radius::FULL)
                .background(tint(INK, 0.72))
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(line())
                .child(text(frame, 11.0, color, content)),
        )
}

pub(super) fn keycap(frame: &Frame, side: f32, pressed: f32, cap: String) -> Stack {
    let depth = (1.0 - pressed) * 3.0;
    Stack::new(frame.style)
        .align(Align::Center)
        .fixed()
        .justify(Justify::Center)
        .min_width(Length::scaled(side))
        .height(Length::scaled(side))
        .padding_on(Sides::HORIZONTAL, Space::scaled(side * 0.22))
        .margin(Sides::TOP, Length::scaled(3.0 - depth))
        .radius(Radius::scaled(side * 0.2))
        .background(tint(RAISED, 1.0))
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(tint(WHITE, 0.14 + pressed * 0.4))
        .shadows(vec![
            muxy_ui::Shadow {
                color: tint(BLACK, 0.7),
                offset: point(px(0.0), frame.px(depth)),
                blur: px(0.0),
                spread: px(0.0),
            },
            muxy_ui::Shadow {
                color: tint(VIOLET, pressed * 0.45),
                offset: point(px(0.0), px(0.0)),
                blur: frame.px(18.0),
                spread: px(0.0),
            },
        ])
        .text_style(TextStyle::default().size(Length::scaled(side * 0.42)))
        .text_paint(tint(TEXT, 0.82 + pressed * 0.18))
        .child(cap)
}

pub(super) enum Mark {
    Line {
        points: Vec<(f32, f32)>,
        width: f32,
        color: Color,
        dash: Option<f32>,
    },
    Dot {
        x: f32,
        y: f32,
        r: f32,
        color: Color,
    },
}

#[derive(Clone, Copy)]
pub(super) struct Curve {
    pub(super) from: (f32, f32),
    pub(super) a: (f32, f32),
    pub(super) b: (f32, f32),
    pub(super) to: (f32, f32),
}

impl Curve {
    pub(super) fn at(self, x: f32) -> (f32, f32) {
        let inverse = 1.0 - x;
        let blend = |p: f32, q: f32, r: f32, s: f32| {
            inverse * inverse * inverse * p
                + 3.0 * inverse * inverse * x * q
                + 3.0 * inverse * x * x * r
                + x * x * x * s
        };
        (
            blend(self.from.0, self.a.0, self.b.0, self.to.0),
            blend(self.from.1, self.a.1, self.b.1, self.to.1),
        )
    }

    pub(super) fn points(self, reach: f32) -> Vec<(f32, f32)> {
        const SEGMENTS: usize = 28;
        (0..=SEGMENTS)
            .map(|index| self.at(units(index) / units(SEGMENTS) * reach))
            .collect()
    }
}

pub(super) fn paint_marks(frame: &Frame, marks: Vec<Mark>) -> AnyElement {
    let m = frame.m;
    muxy_ui::Drawing::new(frame.style, move |bounds, drawing| {
        let at = |(x, y): (f32, f32)| -> Point<Pixels> {
            bounds.origin + point(m.scaled(x), m.scaled(y))
        };
        for mark in marks {
            match mark {
                Mark::Line {
                    points,
                    width,
                    color,
                    dash,
                } => {
                    drawing.stroke(
                        points.into_iter().map(at),
                        m.scaled(width),
                        dash.map(|value| m.scaled(value)),
                        color,
                    );
                }
                Mark::Dot { x, y, r, color } => {
                    let center = at((x, y));
                    let radius = m.scaled(r);
                    let side = radius * 2.0;
                    drawing.rect(
                        runtime::Bounds::new(center - point(radius, radius), size(side, side)),
                        radius,
                        color,
                    );
                }
            }
        }
    })
    .absolute()
    .top(Length::ZERO)
    .left(Length::ZERO)
    .fill()
    .into_any_element()
}

pub(super) fn packet(marks: &mut Vec<Mark>, curve: Curve, x: f32, r: f32, hex: u32, alpha: f32) {
    let (px_, py) = curve.at(x);
    marks.push(Mark::Dot {
        x: px_,
        y: py,
        r: r * 2.4,
        color: tint(hex, alpha * 0.22),
    });
    marks.push(Mark::Dot {
        x: px_,
        y: py,
        r,
        color: tint(hex, alpha),
    });
}

pub(super) fn spinner(t: f32, x: f32, y: f32, r: f32, color: Color) -> Mark {
    const SEGMENTS: usize = 18;
    let start = t * std::f32::consts::TAU * 1.1;
    let sweep = std::f32::consts::TAU * 0.72;
    let points = (0..=SEGMENTS)
        .map(|index| {
            let angle = start + sweep * units(index) / units(SEGMENTS);
            (x + r * angle.cos(), y + r * angle.sin())
        })
        .collect();
    Mark::Line {
        points,
        width: 1.6,
        color,
        dash: None,
    }
}

pub(super) fn cursor(frame: &Frame, points: f32, color: Color) -> Stack {
    let blink = if wave(frame.t, 1.1) > 0.5 { 1.0 } else { 0.25 };
    Stack::block(frame.style)
        .fixed()
        .width(Length::scaled(points * 0.6))
        .height(Length::scaled(points * 1.2))
        .background(color)
        .opacity(blink)
}
