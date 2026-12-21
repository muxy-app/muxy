use muxy_ui::runtime::Pixels;
use muxy_ui::terminal::{
    CellAdjustment, CellStyle, GridSize, GridSource, SearchHighlight, Slide, TerminalFrame,
    TextPoint,
};
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub text: String,
    pub width: u16,
    pub style: CellStyle,
}

impl Run {
    pub(super) fn new(text: &str, width: u16) -> Self {
        Self {
            text: text.into(),
            width,
            style: CellStyle::default(),
        }
    }
}
impl From<&str> for Run {
    fn from(text: &str) -> Self {
        assert!(text.is_ascii());
        Self::new(text, u16::try_from(text.len()).unwrap_or(u16::MAX))
    }
}
impl Clone for Run {
    fn clone(&self) -> Self {
        #[cfg(test)]
        CLONES.set(CLONES.get() + 1);
        Self {
            text: self.text.clone(),
            width: self.width,
            style: self.style,
        }
    }
}
#[cfg(test)]
thread_local! {
    pub(super) static CLONES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static TEXT_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static WIDTH_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static PROJECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) struct Buffer<H = ()> {
    pub rows: Vec<Vec<Run>>,
    pub ghosts: Vec<Vec<Run>>,
    pub selected: Option<(usize, Range<u16>)>,
    pub host: H,
}

impl<H> GridSource for Buffer<H> {
    type Run = Run;

    fn row(&self, index: usize) -> &[Run] {
        &self.rows[index]
    }

    fn ghost_row(&self, index: usize) -> &[Run] {
        &self.ghosts[index]
    }

    fn run_text<'r>(&self, run: &'r Run) -> &'r str {
        #[cfg(test)]
        TEXT_READS.set(TEXT_READS.get() + 1);
        &run.text
    }

    fn run_width(&self, run: &Run) -> u16 {
        #[cfg(test)]
        WIDTH_READS.set(WIDTH_READS.get() + 1);
        run.width
    }

    fn run_style(&self, run: &Run) -> CellStyle {
        #[cfg(test)]
        PROJECTIONS.set(PROJECTIONS.get() + 1);
        run.style
    }

    fn selected_columns(&self, index: usize) -> Option<Range<u16>> {
        let (row, columns) = self.selected.as_ref()?;
        (*row == index).then(|| columns.clone())
    }

    fn search_highlights(&self, _: usize) -> impl Iterator<Item = SearchHighlight> {
        std::iter::empty()
    }
}

impl<H> Buffer<H> {
    pub(super) fn visible(
        &self,
        first_row: usize,
        height: u16,
        remainder: Pixels,
    ) -> TerminalFrame<'_, Self> {
        let grid = GridSize {
            cols: 80,
            rows: height,
        };
        let history_rows = self.rows.len().saturating_sub(usize::from(height));
        let selection = self.selected.as_ref().and_then(|(index, columns)| {
            let row = isize::try_from(*index).ok()? - isize::try_from(history_rows).ok()?;
            let point = |column| TextPoint { row, column };
            Some(point(columns.start)..point(columns.end))
        });
        TerminalFrame {
            source: self,
            grid,
            viewport: grid,
            first_row,
            history_rows,
            content_rows: self.rows.len(),
            pixel_remainder: remainder,
            slide: Slide::default(),
            selection,
            link: &[],
            cursor: None,
            thicken: 0.0,
            cursor_thickness: CellAdjustment::Natural,
            graphics: None,
            live_graphics: None,
            fetch_images: false,
        }
    }
}
