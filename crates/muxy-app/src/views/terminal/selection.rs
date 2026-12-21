use std::ops::Range;

use muxy_client::RunGrid;
use muxy_protocol::Run;

pub(crate) use muxy_ui::terminal::TextPoint as Point;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Selection {
    pub(crate) anchor: Point,
    pub(crate) head: Point,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct SelectedRow {
    columns: Range<u16>,
    text: String,
}

#[cfg(test)]
thread_local! {
    pub(super) static ROW_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Selection {
    pub(crate) fn normalized(self) -> Range<Point> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub(crate) fn columns(self, row: isize, grid: &RunGrid) -> Range<u16> {
        let range = self.normalized();
        if range.is_empty() || row < range.start.row || row > range.end.row {
            return 0..0;
        }
        let start = if row == range.start.row {
            range.start.column
        } else {
            0
        };
        let end = if row == range.end.row {
            range.end.column
        } else {
            grid.size.cols
        };
        let mut columns = start..end;
        for (cell, _) in iter_cells(row_runs(grid, row).unwrap_or_default()) {
            if cell.start < end && cell.end > start {
                columns.start = columns.start.min(cell.start);
                columns.end = columns.end.max(cell.end);
            }
        }
        columns.start.min(grid.size.cols)..columns.end.min(grid.size.cols)
    }

    pub(crate) fn text(self, grid: &RunGrid) -> String {
        if self.normalized().is_empty() {
            return String::new();
        }
        let range = self.normalized();
        (range.start.row..=range.end.row)
            .filter(|row| *row != range.end.row || range.end.column > 0)
            .map(|row| {
                let columns = self.columns(row, grid);
                let mut text = String::new();
                for (cell, value) in iter_cells(row_runs(grid, row).unwrap_or_default()) {
                    if cell.start < columns.end && cell.end > columns.start {
                        text.push_str(value);
                    }
                }
                text.trim_end_matches(' ').to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(crate) fn rows(self, grid: &RunGrid) -> Vec<Option<SelectedRow>> {
        #[cfg(test)]
        ROW_SCANS.set(ROW_SCANS.get() + 1);
        let range = self.normalized();
        (range.start.row..=range.end.row)
            .map(|row| (row, self.columns(row, grid)))
            .filter(|(_, columns)| !columns.is_empty())
            .map(|(row, columns)| {
                let runs = row_runs(grid, row)?;
                let mut text = String::new();
                let mut end = columns.start;
                for (cell, value) in iter_cells(runs) {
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
            })
            .collect()
    }

    pub(crate) fn word(point: Point, grid: &RunGrid, word_chars: &str) -> Self {
        let cells = cells(row_runs(grid, point.row).unwrap_or_default());
        let Some(index) = cells
            .iter()
            .position(|(range, _)| range.contains(&point.column))
        else {
            return Self {
                anchor: point,
                head: Point {
                    column: point.column.saturating_add(1).min(grid.size.cols),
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

    pub(crate) fn row(point: Point, grid: &RunGrid) -> Self {
        Self {
            anchor: Point { column: 0, ..point },
            head: Point {
                column: grid.size.cols,
                ..point
            },
        }
    }
}

fn row_runs(grid: &RunGrid, row: isize) -> Option<&[Run]> {
    grid.content_row(grid.history.len().checked_add_signed(row)?)
}

pub(super) fn cells(runs: &[Run]) -> Vec<(Range<u16>, &str)> {
    iter_cells(runs).collect()
}

fn iter_cells(runs: &[Run]) -> impl Iterator<Item = (Range<u16>, &str)> {
    let mut column = 0u16;
    runs.iter().flat_map(move |run| {
        let first = column;
        column = column.saturating_add(run.width);
        let end = column;
        let ascii = run.text.is_ascii() && run.text.len() == usize::from(run.width);
        (0..if ascii { run.width } else { 1 }).map(move |i| {
            if ascii {
                let col = first.saturating_add(i);
                (
                    col..col.saturating_add(1),
                    &run.text[usize::from(i)..=usize::from(i)],
                )
            } else {
                (first..end, run.text.as_str())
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
