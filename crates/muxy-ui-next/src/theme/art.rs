use rune::{
    Color, El, Family, LineCap, Path, Shadow, Shape, StrokeStyle, TextStyle, canvas, col, row, text,
};

macro_rules! pigments {
    ($($name:ident = $hex:literal;)*) => {
        $(pub fn $name() -> Color { Color::srgb($hex) })*
    };
}

pigments! {
    cyan = 0x22_d3_ee;
    blue = 0x4f_8e_f7;
    indigo = 0x63_66_f1;
    violet = 0xa7_8b_fa;
    orchid = 0xc7_7d_db;
    pink = 0xec_48_99;
    green = 0x34_d3_99;
    amber = 0xfb_bf_24;
    ink = 0x0b_0b_11;
    panel = 0x16_15_1d;
    raised = 0x20_1e_29;
    shell = 0x05_05_08;
    paper = 0xf2_f0_f7;
}

pub const W: f32 = 492.;
pub const H: f32 = 568.;
pub const WHITE: Color = Color::WHITE;
pub const BLACK: Color = Color::BLACK;
pub const LINE: Color = Color { a: 0.1, ..WHITE };
pub const DIM: Color = Color { a: 0.38, ..WHITE };
pub const MUTED: Color = Color { a: 0.62, ..WHITE };
pub const EDGE: f32 = 1.;
pub fn lights() -> [Color; 3] {
    [0xff_5f_57, 0xfe_bc_2e, 0x28_c8_40].map(|c| Color::srgb(c).alpha(0.9))
}

pub fn tint(c: Color, a: f32) -> Color {
    c.alpha(a)
}
pub fn label(pt: f32, c: Color, s: impl Into<String>) -> El {
    text(s.into()).font(face(pt)).color(c)
}
pub fn mono(pt: f32, c: Color, s: impl Into<String>) -> El {
    label(pt, c, s).font(face(pt).family(Family::SystemMono))
}
pub fn bold(pt: f32, s: impl Into<String>) -> El {
    label(pt, paper().alpha(0.96), s).font(super::Metrics::semibold(face(pt)))
}
pub fn face(pt: f32) -> TextStyle {
    TextStyle::new(pt, 400.).lh(pt * 1.4)
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> El {
    col().absolute(x, y).size(w, h)
}
pub fn band(x: f32, y: f32, w: f32, h: f32) -> El {
    row().absolute(x, y).size(w, h).center_y()
}
pub fn tile(w: f32, h: f32, r: f32, c: Color) -> El {
    col().size(w, h).radius(r).center().fill(c)
}
pub fn dot(d: f32, c: Color) -> El {
    tile(d, d, d / 2., c)
}
pub fn shadow(y: f32, blur: f32, spread: f32, color: Color) -> Shadow {
    Shadow {
        y,
        blur,
        spread,
        color,
        ..Shadow::default()
    }
}
pub fn card(x: f32, y: f32, w: f32, h: f32) -> El {
    rect(x, y, w, h)
        .fill(panel())
        .radius(10.)
        .border(EDGE, LINE)
        .border_layout()
        .box_shadow(shadow(18., 38., -6., BLACK.alpha(0.55)))
        .box_shadow(shadow(2., 6., 0., BLACK.alpha(0.35)))
}

pub fn link(
    from: [f32; 2],
    to: [f32; 2],
    bend: f32,
    color: Color,
    stroke: f32,
    dash: f32,
    reach: f32,
) -> (El, impl Fn(f32) -> [f32; 2]) {
    let prefix = move |t: f32| {
        let lerp = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let a = [from[0] + bend, from[1]];
        let b = [to[0] - bend, to[1]];
        let first = lerp(from, a);
        let middle = lerp(a, b);
        let second = lerp(first, middle);
        let end = lerp(second, lerp(middle, lerp(b, to)));
        (first, second, end)
    };
    let (a, b, end) = prefix(reach);
    let path = Path::new().move_to(from).cubic_to(a, b, end);
    let mut style = StrokeStyle::new().with_cap(LineCap::Butt);
    if dash > 0. {
        style = style.with_dash_array([dash, dash]);
    }
    let shape = Shape::new().stroke_path_styled(&path, stroke, &style, color);
    (drawing(shape), move |t| prefix(t).2)
}
pub fn drawing(shape: Shape) -> El {
    canvas(shape).absolute(0., 0.).size(W, H)
}
pub fn strip(gap: f32) -> El {
    row().center_y().gap(gap)
}
pub fn stack(gap: f32) -> El {
    col().gap(gap)
}
pub fn chip(h: f32, p: f32, r: f32, c: Color) -> El {
    row().center().h(h).px(p).radius(r).fill(c)
}
pub fn rule(x: f32, y: f32, w: f32, h: f32) -> El {
    rect(x, y, w, h).fill(LINE)
}
pub fn selected(active: bool) -> Color {
    WHITE.alpha(if active { 0.08 } else { 0. })
}
pub fn fg(a: f32) -> Color {
    paper().alpha(a)
}
