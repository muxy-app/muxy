use std::rc::Rc;

use muxy_client::RunGrid;
use muxy_protocol::{Color as Ink, Cursor, Run, Size, Style, Underline};
use rune::{
    Color, Cx, El, Family, GridRow, Pixels, RetainedRegion, Shape, Span, TextStyle, el, grid,
};

const BACKGROUND: u32 = 0x10_17_24;
const FOREGROUND: u32 = 0xcb_d8_e9;
const PALETTE: [u32; 8] = [
    BACKGROUND, 0xff_85_81, 0x74_e2_ac, 0xf6_ce_74, 0x44_73_cc, 0x76_3b_7d, 0x62_dc_dc, 0xff_ff_ff,
];

fn color(ink: Ink, default: u32) -> Color {
    match ink {
        Ink::Default => Color::srgb(default),
        Ink::Indexed(i) => Color::srgb(PALETTE[usize::from(i) % PALETTE.len()]),
        Ink::Rgb(r, g, b) => Color::srgb_u8(r, g, b),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Cell {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) scale: f32,
    pub(crate) style: TextStyle,
}

impl Cell {
    pub(crate) fn new(size: f32, scale: f32, extra_px: f32) -> Self {
        let style = TextStyle::new(size, 400.0).family(Family::Named("Menlo"));
        let advance = rune::text::advance("M", style);
        let width = ((advance * scale).round() + extra_px) / scale;
        let height = (style.line_px() * scale).round() / scale;
        Self {
            width,
            height,
            scale,
            style: style.lh(height).tracking(width - advance),
        }
    }

    fn underline(self, mut shape: Shape, col: u16, run: &Run, fg: Color) -> Shape {
        let left = f32::from(col) * self.width;
        let width = f32::from(run.width) * self.width;
        let px = self.scale.recip();
        let bottom = self.height - 2.0 * px;
        if run.style.strikethrough {
            shape = shape.rect([left, self.height / 2.0, width, px], fg);
        }
        let ink = match run.style.underline_color {
            Ink::Default => fg,
            c => color(c, FOREGROUND),
        };
        match run.style.underline {
            Underline::None => shape,
            Underline::Single => shape.rect([left, bottom, width, px], ink),
            Underline::Double => shape
                .rect([left, bottom, width, px], ink)
                .rect([left, bottom - 2.0 * px, width, px], ink),
            pattern => {
                let dash = if pattern == Underline::Dashed {
                    3.0 * px
                } else {
                    px
                };
                let mut x = left;
                while x < left + width {
                    let curly = pattern == Underline::Curly;
                    let offset = if curly {
                        ((x * self.scale) % 4.0 - 2.0).abs() * px
                    } else {
                        0.0
                    };
                    shape = shape.rect([x, bottom - offset, dash.min(left + width - x), px], ink);
                    x += if curly { px } else { dash + px };
                }
                shape
            }
        }
    }

    fn symbol(self, shape: &mut Shape, col: u16, text: &str, fg: Color) -> bool {
        let x = f32::from(col) * self.width;
        let (w, h) = (self.width, self.height);
        let mut draw = std::mem::take(shape);
        match text {
            "\u{e0b0}" => draw = draw.fill([[x, 0.0], [x + w, h / 2.0], [x, h]], fg),
            "░" | "▒" | "▓" => {
                let density = match text {
                    "░" => 1,
                    "▒" => 2,
                    _ => 3,
                };
                let px = self.scale.recip();
                let mut y = 0.0;
                while y < h {
                    let mut dx = 0.0;
                    while dx < w {
                        let rank = match ((x + dx) % (2.0 * px) < px, y % (2.0 * px) < px) {
                            (true, true) => 0,
                            (false, false) => 1,
                            (true, false) => 2,
                            (false, true) => 3,
                        };
                        if rank < density {
                            draw = draw.rect([x + dx, y, px, px], fg);
                        }
                        dx += px;
                    }
                    y += px;
                }
            }
            "┌" | "┬" | "┐" | "├" | "┼" | "┤" | "└" | "┴" | "┘" | "─" | "│" =>
            {
                let mid_x = (w / 2.0).floor();
                let mid_y = (h / 2.0).floor();
                if text != "│" {
                    let left = if "┌├└".contains(text) {
                        mid_x
                    } else {
                        0.0
                    };
                    let right = if "┐┤┘".contains(text) {
                        mid_x + 1.0
                    } else {
                        w
                    };
                    draw = draw.rect([x + left, mid_y, right - left, 1.0], fg);
                }
                if text != "─" {
                    let top = if "┌┬┐".contains(text) {
                        mid_y
                    } else {
                        0.0
                    };
                    let end = if "└┴┘".contains(text) {
                        mid_y + 1.0
                    } else {
                        h
                    };
                    draw = draw.rect([x + mid_x, top, 1.0, end - top], fg);
                }
            }
            _ => {
                *shape = draw;
                return false;
            }
        }
        *shape = draw;
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placement {
    Natural,
    Tracked,
    Pinned,
    Spans,
}

struct Row {
    runs: Vec<Run>,
    text: Rc<GridRow>,
    fills: Option<Rc<GridRow>>,
}

impl Row {
    fn new(runs: &[Run], cell: Cell, placement: Placement, split: bool) -> Self {
        let style = if placement == Placement::Natural {
            cell.style.tracking(0.0)
        } else {
            cell.style
        };
        let mut text = String::new();
        let mut spans = Vec::new();
        let mut shape = Shape::new();
        let mut cells = Vec::new();
        let mut backgrounds = Vec::new();
        let mut col = 0;
        for (index, run) in runs.iter().enumerate() {
            let Style {
                bold,
                italic,
                inverse,
                ..
            } = run.style;
            let mut fg = color(run.style.fg, FOREGROUND);
            let mut bg = color(run.style.bg, BACKGROUND);
            if inverse {
                std::mem::swap(&mut fg, &mut bg);
            }
            let end = col + run.width;
            if inverse || run.style.bg != Ink::Default {
                backgrounds.push((col, end, bg));
            }
            shape = cell.underline(shape, col, run, fg);
            let ascii = run.text.is_ascii() && run.text.len() == usize::from(run.width);
            let pin = placement == Placement::Pinned
                || ((bold || italic) && placement != Placement::Spans);
            if ascii && !pin {
                let mut content = run.text.as_str();
                if index + 1 == runs.len() {
                    content = content.trim_end_matches(' ');
                    if content.is_empty() {
                        break;
                    }
                }
                let mut span = Span::new(text.len(), text.len() + content.len()).color(fg);
                if bold {
                    span = span.weight(700.0);
                }
                if italic {
                    span = span.italic();
                }
                spans.push(span);
                text.push_str(content);
            } else {
                text.extend(std::iter::repeat_n(' ', usize::from(run.width)));
                let mut face = TextStyle {
                    weight: if bold { 700.0 } else { 400.0 },
                    italic,
                    tracking: 0.0,
                    ..style
                };
                if ascii {
                    for (at, ch) in (col..end).zip(run.text.chars()) {
                        if ch != ' ' {
                            cells.push((at, 1, ch.to_string(), face, fg));
                        }
                    }
                } else if !cell.symbol(&mut shape, col, &run.text, fg) {
                    if matches!(run.text.chars().next(), Some('\u{e000}'..='\u{f8ff}')) {
                        face.family = Family::Named("Agave Nerd Font Mono");
                    }
                    cells.push((col, run.width, run.text.clone(), face, fg));
                }
            }
            col = end;
        }
        let mut row = GridRow::new(text, spans, style)
            .byte_order(true)
            .shape(shape);
        for (start, width, text, face, fg) in cells {
            row = row.cell(start, width, text, face, fg);
        }
        let mut fills = split.then(|| GridRow::new("", vec![], style));
        for (start, end, bg) in backgrounds {
            if let Some(layer) = fills {
                fills = Some(layer.fill(start, end, bg));
            } else {
                row = row.fill(start, end, bg);
            }
        }
        Self {
            runs: runs.to_vec(),
            text: Rc::new(row),
            fills: fills.map(Rc::new),
        }
    }
}

pub(crate) struct Pane {
    pub(crate) region: RetainedRegion,
    rows: Vec<Row>,
    size: Size,
    cursor: Cursor,
    cell: Cell,
    image: Option<(u16, Pixels)>,
    placement: fn(usize) -> Placement,
}

impl Pane {
    pub(crate) fn new(
        grid: &RunGrid,
        cell: Cell,
        image: Option<(u16, Pixels)>,
        placement: fn(usize) -> Placement,
    ) -> Self {
        let mut pane = Self {
            region: RetainedRegion::new(),
            rows: Vec::new(),
            size: grid.size,
            cursor: grid.cursor,
            cell,
            image,
            placement,
        };
        pane.update(grid);
        pane
    }

    pub(crate) fn update(&mut self, grid: &RunGrid) {
        self.size = grid.size;
        self.cursor = grid.cursor;
        self.rows.truncate(grid.rows.len());
        if let Some(first) = grid.rows.first()
            && let Some(shift) = self.rows.iter().position(|row| row.runs == *first)
            && shift > 0
            && (shift..self.rows.len()).all(|i| (self.placement)(i) == (self.placement)(i - shift))
        {
            self.rows.drain(..shift);
        }
        for (index, runs) in grid.rows.iter().enumerate() {
            if self.rows.get(index).is_some_and(|row| row.runs == *runs) {
                continue;
            }
            let row = Row::new(
                runs,
                self.cell,
                (self.placement)(index),
                self.image.is_some(),
            );
            if let Some(old) = self.rows.get_mut(index) {
                *old = row;
            } else {
                self.rows.push(row);
            }
        }
        self.region.invalidate();
    }

    pub(crate) fn size(&self) -> (f32, f32) {
        (
            f32::from(self.size.cols) * self.cell.width,
            f32::from(self.size.rows) * self.cell.height,
        )
    }

    pub(crate) fn view(&self, _: &mut Cx<Self>) -> El {
        let (w, h) = self.size();
        self.region
            .view("pane", |pane: &Self, _| pane.draw())
            .size(w, h)
            .instant_changes()
    }

    pub(crate) fn draw(&self) -> El {
        let (w, h) = self.size();
        let (cw, ch) = (self.cell.width, self.cell.height);
        let layer = |rows| {
            grid(self.size.cols, cw, ch, rows)
                .size(w, h)
                .absolute(0.0, 0.0)
        };
        let mut pane = el().size(w, h).fill(Color::srgb(BACKGROUND));
        if let Some((row, pixels)) = &self.image {
            pane = pane
                .child(layer(
                    self.rows
                        .iter()
                        .filter_map(|row| row.fills.clone())
                        .collect(),
                ))
                .child(
                    el().absolute(23.0 * cw, f32::from(*row) * ch)
                        .size(22.0 * cw, ch)
                        .pixels(pixels),
                );
        }
        pane = pane.child(layer(
            self.rows.iter().map(|row| row.text.clone()).collect(),
        ));
        if self.cursor.visible {
            pane = pane.child(
                el().absolute(
                    f32::from(self.cursor.col) * cw,
                    f32::from(self.cursor.row) * ch,
                )
                .size(2.0 / self.cell.scale, ch)
                .fill(Color::srgb(0xf6_ce_74)),
            );
        }
        pane
    }
}
