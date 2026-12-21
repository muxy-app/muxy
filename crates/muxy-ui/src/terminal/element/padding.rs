use super::{GridLimits, Size, TerminalStyle, cache::Raw as Run};
use crate::color::rgb;
use crate::runtime::{self, Bounds, Color, Pixels, point, px, size};

use super::{Palette, push_quad, viewport_size};

#[derive(Clone, Copy)]
pub(super) struct Frame {
    outer: Bounds<Pixels>,
    pub(super) content: Bounds<Pixels>,
    pub(super) grid: Bounds<Pixels>,
    pub(super) viewport: Size,
    cell: runtime::Size<Pixels>,
    color: super::super::PaddingColor,
}

impl Frame {
    pub(super) fn configured(
        outer: Bounds<Pixels>,
        cell: runtime::Size<Pixels>,
        options: &TerminalStyle,
        limits: GridLimits,
        scale: f32,
    ) -> Self {
        let mut content = Bounds::new(
            outer.origin + point(options.padding_x[0], options.padding_y[0]),
            size(
                (outer.size.width - (options.padding_x[0] + options.padding_x[1])).max(px(0.0)),
                (outer.size.height - (options.padding_y[0] + options.padding_y[1])).max(px(0.0)),
            ),
        );
        let viewport = viewport_size(content.size, cell, limits);
        if options.padding_balance {
            let remainder = size(
                (content.size.width - cell.width * f32::from(viewport.cols)).max(px(0.0)),
                (content.size.height - cell.height * f32::from(viewport.rows)).max(px(0.0)),
            );
            content.origin += point(remainder.width / 2.0, remainder.height / 2.0);
            content.size = content.size - remainder;
        }
        content.origin = content.origin.map(|value| super::block::snap(value, scale));
        Self {
            color: options.padding_color,
            outer,
            content,
            grid: Bounds::new(
                content.origin,
                size(
                    cell.width * f32::from(viewport.cols),
                    cell.height * f32::from(viewport.rows),
                ),
            ),
            viewport,
            cell,
        }
    }

    pub(super) fn extend_row(
        self,
        runs: &[Run],
        row: u16,
        remainder: f32,
        palette: &Palette,
        quads: &mut Vec<(Bounds<Pixels>, Color)>,
    ) {
        if self.color == super::super::PaddingColor::Background {
            return;
        }
        let top = self.grid.top() + self.cell.height * f32::from(row) + px(remainder);
        let bottom = top + self.cell.height;
        if top >= self.grid.bottom() || bottom <= self.grid.top() {
            return;
        }
        let vertical = (top <= self.grid.top() || bottom >= self.grid.bottom())
            && (self.color == super::super::PaddingColor::ExtendAlways
                || extend_vertical(runs, self.viewport.cols, palette));
        let mut column = 0_u16;
        for run in runs {
            let end = column.saturating_add(run.width).min(self.viewport.cols);
            if end <= column {
                continue;
            }
            let (foreground, background) = palette.style(run.style);
            let color = if run.block { foreground } else { background };
            if color != palette.background && (vertical || column == 0 || end == self.viewport.cols)
            {
                let left = if column == 0 {
                    self.outer.left()
                } else {
                    self.grid.left() + self.cell.width * f32::from(column)
                };
                let right = if end == self.viewport.cols {
                    self.outer.right()
                } else {
                    self.grid.left() + self.cell.width * f32::from(end)
                };
                let row_top = top.max(self.grid.top());
                let row_bottom = bottom.min(self.grid.bottom());
                for bounds in [
                    rect(left, row_top, self.grid.left().min(right), row_bottom),
                    rect(self.grid.right().max(left), row_top, right, row_bottom),
                    rect(
                        left,
                        self.outer.top(),
                        right,
                        if vertical && top <= self.grid.top() {
                            self.grid.top()
                        } else {
                            self.outer.top()
                        },
                    ),
                    rect(
                        left,
                        if vertical && bottom >= self.grid.bottom() {
                            self.grid.bottom()
                        } else {
                            self.outer.bottom()
                        },
                        right,
                        self.outer.bottom(),
                    ),
                ] {
                    let bounds = bounds.intersect(&self.outer);
                    if bounds.size.width > px(0.0) && bounds.size.height > px(0.0) {
                        push_quad(quads, bounds, rgb(color));
                    }
                }
            }
            column = end;
            if column == self.viewport.cols {
                break;
            }
        }
    }
}

fn rect(left: Pixels, top: Pixels, right: Pixels, bottom: Pixels) -> Bounds<Pixels> {
    Bounds::new(point(left, top), size(right - left, bottom - top))
}

fn extend_vertical(runs: &[Run], cols: u16, palette: &Palette) -> bool {
    let mut width = 0_u16;
    for run in runs {
        if run.width == 0 {
            continue;
        }
        if palette.resolve(run.style.bg, palette.background) == palette.background || run.powerline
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

pub(super) fn has_powerline(text: &str) -> bool {
    !text.is_ascii() && text.chars().any(|character| {
        matches!(character, '\u{e0b0}'..='\u{e0c8}' | '\u{e0ca}' | '\u{e0cc}'..='\u{e0d2}' | '\u{e0d4}')
    })
}

#[derive(Default)]
pub(super) struct Header {
    edges: Vec<(u32, u32)>,
    samples: u32,
}
impl Header {
    pub(super) fn sample(&mut self, runs: &[Run], cols: u16, palette: &Palette) {
        for column in [0, cols.saturating_sub(1)] {
            let color = background_at(runs, column, palette);
            match self
                .edges
                .iter_mut()
                .find(|(candidate, _)| *candidate == color)
            {
                Some((_, count)) => *count += 1,
                None => self.edges.push((color, 1)),
            }
            self.samples += 1;
        }
    }
    pub(super) fn finish(self, palette: &Palette) -> Option<u32> {
        self.edges
            .into_iter()
            .find(|&(color, count)| count * 2 > self.samples && color != palette.background)
            .map(|(color, _)| color)
    }
}

fn background_at(runs: &[Run], column: u16, palette: &Palette) -> u32 {
    let mut start = 0_u16;
    for run in runs {
        let end = start.saturating_add(run.width);
        if column < end {
            return palette.style(run.style).1;
        }
        start = end;
    }
    palette.background
}

#[cfg(test)]
mod tests {
    use super::super::{PaletteColor as Color, Style};

    use super::*;

    fn run(text: &str, style: Style) -> Run {
        Run {
            block: text.starts_with('█'),
            powerline: has_powerline(text),
            width: u16::try_from(text.chars().count()).unwrap_or(u16::MAX),
            style,
        }
    }

    fn on(bg: Color) -> Style {
        Style {
            bg,
            ..Style::default()
        }
    }

    fn background(rows: &[Vec<Run>], cols: u16) -> Option<u32> {
        let mut header = Header::default();
        let palette = Palette::new(true);
        for row in rows {
            header.sample(row, cols, &palette);
        }
        header.finish(&palette)
    }

    #[test]
    fn a_full_screen_app_gives_the_color_its_rows_start_and_end_in() {
        let main = on(Color::Rgb(0x26_26_24));
        let panel = on(Color::Rgb(0x1e_1e_1e));
        let rows = [
            vec![run(" ", main), run(" Greeting     ", panel), run(" ", main)],
            vec![run(" ", main), run("  Hi! a long  ", panel), run(" ", main)],
            vec![run(" ", main), run("  message box ", panel), run(" ", main)],
            vec![run("                ", main)],
        ];
        assert_eq!(background(&rows, 16), Some(0x26_26_24));
    }

    #[test]
    fn inverse_text_counts_its_foreground_as_the_background() {
        let inverse = Style {
            fg: Color::Rgb(0xaa_bb_cc),
            inverse: true,
            ..Style::default()
        };
        assert_eq!(background(&[vec![run("  ", inverse)]], 2), Some(0xaa_bb_cc));
        assert_eq!(
            background(&[vec![run("    ", on(Color::Indexed(4)))]], 4),
            Some(Palette::new(true).indexed(4))
        );
    }

    #[test]
    fn a_screen_whose_edges_are_the_terminal_background_keeps_it() {
        let blue = on(Color::Rgb(0x10_20_30));
        let red = on(Color::Rgb(0x90_10_10));
        for rows in [
            vec![vec![run("$ ls", Style::default())], Vec::new()],
            vec![vec![run("    ", blue)], Vec::new()],
            vec![vec![run("  ", blue), run("  ", Style::default())]],
            vec![vec![run("  ", blue), run("  ", red)]],
            vec![vec![
                run(" ", Style::default()),
                run("  ", blue),
                run(" ", Style::default()),
            ]],
            Vec::new(),
        ] {
            assert_eq!(background(&rows, 4), None, "{rows:?}");
        }
    }

    #[test]
    fn runs_wider_than_the_screen_count_only_what_shows() {
        let blue = on(Color::Rgb(0x10_20_30));
        let red = on(Color::Rgb(0x90_10_10));
        let rows = [vec![run("  ", blue), run("  ", red)]];
        assert_eq!(background(&rows, 2), Some(0x10_20_30));
    }
}
