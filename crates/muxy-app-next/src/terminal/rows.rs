use std::rc::Rc;

use muxy_client::RunGrid;
use muxy_protocol::{Run, Style};
use muxy_ui_next::theme::terminal::BOLD;
use rune::{Color, El, GridRow, Shape, Span, TextStyle, grid};

#[derive(Clone)]
pub(crate) struct Row {
    pub(crate) runs: Rc<[Run]>,
    pub(crate) text: Rc<GridRow>,
    fills: Option<Rc<GridRow>>,
    pub(super) alternating_shade: bool,
}

#[derive(Default)]
pub(crate) struct Line {
    text: String,
    spans: Vec<Span>,
    pins: Vec<(u16, u16, String, TextStyle, Color)>,
    pub(crate) backgrounds: Vec<(u16, u16, Color)>,
    pub(crate) shape: Shape,
    pub(crate) alternating_shade: bool,
}

impl Line {
    pub(crate) fn ascii(&mut self, col: u16, content: &str, fg: Color, style: Style) {
        let content = content.trim_end_matches(' ');
        if content.is_empty() {
            return;
        }
        let start = usize::from(col);
        self.text.extend(std::iter::repeat_n(
            ' ',
            start.saturating_sub(self.text.len()),
        ));
        self.text.push_str(content);
        let mut span = Span::new(start, self.text.len()).color(fg);
        if style.bold {
            span = span.weight(BOLD);
        }
        if style.italic {
            span = span.italic();
        }
        self.spans.push(span);
    }

    pub(crate) fn pin(&mut self, col: u16, width: u16, text: &str, face: TextStyle, fg: Color) {
        if text != " " {
            self.pins
                .push((col, width, text.to_owned(), face.tracking(0.0), fg));
        }
    }

    fn table_digits(&mut self, style: TextStyle) -> Vec<(u16, &'static str, Color)> {
        if !self.pins.is_empty()
            || !style.features.is_empty()
            || self.text.len() < 32
            || self.spans.iter().any(|s| s.weight.is_some() || s.italic)
        {
            return Vec::new();
        }
        let single_span = self.spans.len() == 1;
        if single_span && !self.text.as_bytes()[0].is_ascii_digit() {
            return Vec::new();
        }
        let mut digits = Vec::new();
        let mut fields = 0;
        for span in &self.spans {
            let Some(fg) = span.color else { continue };
            let mut in_number = false;
            for i in span.start..span.end {
                let byte = self.text.as_bytes()[i as usize];
                if byte.is_ascii_digit() {
                    fields += usize::from(!in_number);
                    let Ok(col) = u16::try_from(i) else {
                        return Vec::new();
                    };
                    let index = usize::from(byte - b'0');
                    digits.push((col, &"0123456789"[index..=index], fg));
                    if digits.len() > self.text.len() / 3 {
                        return Vec::new();
                    }
                }
                in_number = byte.is_ascii_digit();
            }
        }
        if fields < 2 && !single_span {
            return Vec::new();
        }
        for &(col, _, _) in &digits {
            let i = usize::from(col);
            self.text.replace_range(i..=i, " ");
        }
        digits
    }

    pub(crate) fn finish(mut self, runs: &[Run], style: TextStyle, split: bool) -> Row {
        let digits = self.table_digits(style);
        let mut row = GridRow::new(self.text, self.spans, style)
            .byte_order(true)
            .shape(self.shape);
        for (col, digit, fg) in digits {
            row = row.cell(col, 1, digit, style.tracking(0.0), fg);
        }
        for (start, width, text, face, fg) in self.pins {
            row = row.cell(start, width, text, face, fg);
        }
        let mut fills = split.then(|| GridRow::new("", vec![], style));
        for (start, end, bg) in self.backgrounds {
            if let Some(layer) = fills {
                fills = Some(layer.fill(start, end, bg));
            } else {
                row = row.fill(start, end, bg);
            }
        }
        Row {
            runs: runs.into(),
            alternating_shade: self.alternating_shade,
            text: Rc::new(row),
            fills: fills.map(Rc::new),
        }
    }
}

#[derive(Default)]
pub(crate) struct Rows(pub(crate) Vec<Row>);

impl Rows {
    pub(crate) fn patch(
        &mut self,
        grid: &RunGrid,
        damage: Option<&[u16]>,
        can_move: impl Fn(usize, usize) -> bool,
        mut build: impl FnMut(usize, &[Run]) -> Row,
    ) {
        let rows = &mut self.0;
        let height = usize::from(grid.size.rows);
        rows.truncate(height);
        let damage = damage.filter(|_| rows.len() == height);
        let shift = grid
            .rows
            .first()
            .filter(|_| damage.is_none_or(|indices| indices.first() == Some(&0)))
            .and_then(|first| rows.iter().position(|row| *row.runs == **first))
            .unwrap_or(0);
        let apply = |i: usize| {
            if i >= height {
                return;
            }
            let runs = grid.rows.get(i).map_or(&[][..], Vec::as_slice);
            if rows.get(i).is_some_and(|row| &*row.runs == runs) {
                return;
            }
            let row = if shift > 0
                && let Some(src) = rows.get(i + shift)
                && &*src.runs == runs
                && (!src.alternating_shade || shift.is_multiple_of(2))
                && can_move(i + shift, i)
            {
                src.clone()
            } else {
                build(i, runs)
            };
            if i == rows.len() {
                rows.push(row);
            } else {
                rows[i] = row;
            }
        };
        if let Some(indices) = damage {
            indices.iter().copied().map(usize::from).for_each(apply);
        } else {
            (0..height).for_each(apply);
        }
    }

    pub(super) fn text(&self, cols: u16, cw: f32, ch: f32) -> El {
        grid(
            cols,
            cw,
            ch,
            self.0.iter().map(|row| row.text.clone()).collect(),
        )
        .a11y_hidden()
    }

    pub(crate) fn draw(
        &self,
        cols: u16,
        cw: f32,
        ch: f32,
        key: Option<String>,
        mut pane: El,
        image: Option<El>,
    ) -> El {
        let layer = |rows| {
            grid(cols, cw, ch, rows)
                .w_full()
                .h_full()
                .absolute(0.0, 0.0)
        };
        if let Some(image) = image {
            pane = pane
                .child(
                    layer(self.0.iter().filter_map(|row| row.fills.clone()).collect())
                        .a11y_hidden(),
                )
                .child(image);
        }
        let mut text = self.text(cols, cw, ch).w_full().h_full().absolute(0.0, 0.0);
        if let Some(key) = key {
            text = text.key(key);
        }
        pane.child(text)
    }
}
