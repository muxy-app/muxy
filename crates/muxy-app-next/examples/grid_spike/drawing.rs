#[path = "../../src/terminal/rows.rs"]
mod rows;
#[path = "../../src/terminal/shapes.rs"]
mod shapes;
use rows::{Line, Row, Rows};

use muxy_client::RunGrid;
use muxy_protocol::{Color as Ink, Cursor, Run, Size, Style};
use rune::{Color, Cx, El, Family, Pixels, RetainedRegion, TextStyle, el};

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
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placement {
    Natural,
    Tracked,
    Pinned,
    Spans,
}

fn draw_row(row: usize, runs: &[Run], cell: Cell, placement: Placement, split: bool) -> Row {
    let style = if placement == Placement::Natural {
        cell.style.tracking(0.0)
    } else {
        cell.style
    };
    let cells = shapes::Cells::new(cell.width, cell.height, cell.scale);
    let mut line = Line::default();
    let mut col = 0;
    for run in runs {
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
            line.backgrounds.push((col, end, bg));
        }
        line.shape = cells.decorate(line.shape, col, run, fg, |c| match c {
            Ink::Default => fg,
            _ => color(c, FOREGROUND),
        });
        let ascii = run.text.is_ascii() && run.text.len() == usize::from(run.width);
        let pin =
            placement == Placement::Pinned || ((bold || italic) && placement != Placement::Spans);
        if ascii && !pin {
            line.ascii(col, &run.text, fg, run.style);
        } else {
            let mut face = TextStyle {
                weight: if bold { 700.0 } else { 400.0 },
                italic,
                tracking: 0.0,
                ..style
            };
            if ascii {
                for (at, ch) in (col..end).zip(run.text.chars()) {
                    line.pin(at, 1, ch.encode_utf8(&mut [0; 4]), face, fg);
                }
            } else if !cells.symbol(&mut line, row, col, run, fg) {
                if matches!(run.text.chars().next(), Some('\u{e000}'..='\u{f8ff}')) {
                    face.family = Family::Named("Agave Nerd Font Mono");
                }
                line.pin(col, run.width, &run.text, face, fg);
            }
        }
        col = end;
    }
    line.finish(runs, style, split)
}

pub(crate) struct Pane {
    pub(crate) region: RetainedRegion,
    rows: Rows,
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
            rows: Rows::default(),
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
        self.rows.patch(
            grid,
            None,
            |from, to| (self.placement)(from) == (self.placement)(to),
            |index, runs| {
                draw_row(
                    index,
                    runs,
                    self.cell,
                    (self.placement)(index),
                    self.image.is_some(),
                )
            },
        );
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
        let image = self.image.as_ref().map(|(row, pixels)| {
            el().absolute(23.0 * cw, f32::from(*row) * ch)
                .size(22.0 * cw, ch)
                .pixels(pixels)
        });
        let mut pane = self.rows.draw(
            self.size.cols,
            cw,
            ch,
            None,
            el().size(w, h).fill(Color::srgb(BACKGROUND)),
            image,
        );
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
