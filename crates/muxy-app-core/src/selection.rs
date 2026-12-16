use std::collections::VecDeque;
use std::ops::Range;

use muxy_protocol::{Row, Run};

#[derive(Clone, Copy, Debug)]
pub struct Grid<'a> {
    pub cols: u16,
    pub history: &'a VecDeque<Row>,
    pub rows: &'a [Vec<Run>],
}

impl<'a> Grid<'a> {
    pub fn runs(self, row: isize) -> Option<&'a [Run]> {
        if row < 0 {
            self.history
                .get(self.history.len().checked_add_signed(row)?)
                .map(|r| r.runs.as_slice())
        } else {
            self.rows.get(usize::try_from(row).ok()?).map(Vec::as_slice)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Point {
    pub row: isize,
    pub column: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Selection {
    pub anchor: Point,
    pub head: Point,
    pub block: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub struct SelectedRow {
    columns: Range<u16>,
    text: String,
}

impl Selection {
    pub fn new(anchor: Point, head: Point) -> Self {
        Self {
            anchor,
            head,
            block: false,
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head || self.block && self.anchor.column == self.head.column
    }

    pub fn normalized(self) -> Range<Point> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn columns(self, row: isize, grid: Grid<'_>) -> Range<u16> {
        let range = self.normalized();
        if self.is_empty() || row < range.start.row || row > range.end.row {
            return 0..0;
        }
        let start = if self.block {
            range.start.column.min(range.end.column)
        } else if row == range.start.row {
            range.start.column
        } else {
            0
        };
        let end = if self.block {
            range.start.column.max(range.end.column)
        } else if row == range.end.row {
            range.end.column
        } else {
            grid.cols
        };
        if start == 0 && end == grid.cols {
            return 0..end;
        }
        let mut columns = start..end;
        for (cell, _) in cells(grid.runs(row).unwrap_or_default()) {
            if cell.start < end && cell.end > start {
                columns.start = columns.start.min(cell.start);
                columns.end = columns.end.max(cell.end);
            }
        }
        columns.start.min(grid.cols)..columns.end.min(grid.cols)
    }

    pub fn text(self, grid: Grid<'_>) -> String {
        if self.is_empty() {
            return String::new();
        }
        let range = self.normalized();
        let mut text = String::new();
        for row in range.start.row..=range.end.row {
            if !self.block && row == range.end.row && range.end.column == 0 {
                break;
            }
            if row != range.start.row {
                text.push('\n');
            }
            if let Some(selected) = self.selected_row(row, grid) {
                text.push_str(selected.text.trim_end_matches(' '));
            }
        }
        text
    }

    pub fn rows(self, grid: Grid<'_>) -> Vec<Option<SelectedRow>> {
        let range = self.normalized();
        (range.start.row..=range.end.row)
            .map(|row| self.selected_row(row, grid))
            .collect()
    }

    pub fn selected_row(self, row: isize, grid: Grid<'_>) -> Option<SelectedRow> {
        let runs = grid.runs(row)?;
        let columns = self.columns(row, grid);
        if columns.is_empty() {
            return None;
        }
        let mut text = String::new();
        let mut end = columns.start;
        for (cell, value) in cells(runs) {
            if cell.start < columns.end && cell.end > columns.start {
                text.push_str(value);
                end = cell.end;
            }
        }
        text.extend(std::iter::repeat_n(
            ' ',
            usize::from(columns.end.saturating_sub(end)),
        ));
        Some(SelectedRow { columns, text })
    }

    pub fn word(point: Point, grid: Grid<'_>, word_chars: &str) -> Self {
        let cells: Vec<_> = cells(grid.runs(point.row).unwrap_or_default()).collect();
        let Some(index) = cells
            .iter()
            .position(|(range, _)| range.contains(&point.column))
        else {
            return Self {
                block: false,
                anchor: point,
                head: Point {
                    column: point.column.saturating_add(1).min(grid.cols),
                    ..point
                },
            };
        };
        let class = word_class(cells[index].1, word_chars);
        let mut start = index;
        let mut end = index + 1;
        if class != 2 {
            while start > 0 && word_class(cells[start - 1].1, word_chars) == class {
                start -= 1;
            }
            while end < cells.len() && word_class(cells[end].1, word_chars) == class {
                end += 1;
            }
        }
        Self {
            block: false,
            anchor: Point {
                column: cells[start].0.start,
                ..point
            },
            head: Point {
                column: cells[end - 1].0.end,
                ..point
            },
        }
    }

    pub fn row(point: Point, grid: Grid<'_>) -> Self {
        Self {
            block: false,
            anchor: Point { column: 0, ..point },
            head: Point {
                column: grid.cols,
                ..point
            },
        }
    }
}

pub fn cells(runs: &[Run]) -> impl Iterator<Item = (Range<u16>, &str)> {
    let mut column = 0_u16;
    runs.iter().flat_map(move |run| {
        let start = column;
        column = column.saturating_add(run.width);
        let ascii = run.text.is_ascii() && run.text.len() == usize::from(run.width);
        (0..if ascii { run.width } else { 1 }).map(move |i| {
            if ascii {
                let col = start.saturating_add(i);
                (
                    col..col.saturating_add(1),
                    &run.text[usize::from(i)..=usize::from(i)],
                )
            } else {
                (start..column, run.text.as_str())
            }
        })
    })
}

fn word_class(text: &str, word_chars: &str) -> u8 {
    match text.chars().next() {
        Some(character) if character.is_whitespace() => 0,
        Some(character) if character.is_alphanumeric() || word_chars.contains(character) => 1,
        _ => 2,
    }
}

#[cfg(test)]
mod tests;
