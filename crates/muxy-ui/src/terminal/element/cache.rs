use super::{
    Counter, FontOptions, FrameRow, GridSource, Palette, Pixels, PlacedRow, Point, Rc, RowPainting,
    RowRenderer, Run, Style, TerminalProfiler,
};
use crate::runtime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Raw {
    pub width: u16,
    pub style: Style,
    pub block: bool,
    pub powerline: bool,
}

impl Raw {
    fn from_run(run: Run<'_>) -> Self {
        Self {
            width: run.width,
            style: run.style,
            block: run.text.starts_with('█'),
            powerline: super::padding::has_powerline(run.text),
        }
    }
}

fn project<'a, S: GridSource>(
    source: &'a S,
    runs: &'a [S::Run],
    raw: &'a mut Vec<Raw>,
) -> impl Iterator<Item = Run<'a>> {
    raw.clear();
    raw.reserve(runs.len());
    runs.iter().map(move |run| {
        let run = Run {
            text: source.run_text(run),
            width: source.run_width(run),
            style: source.run_style(run),
        };
        raw.push(Raw::from_run(run));
        run
    })
}

fn effective<'a>(
    runs: impl Iterator<Item = Run<'a>>,
    selected: Option<&'a std::ops::Range<u16>>,
    palette: &'a Palette,
) -> impl Iterator<Item = Run<'a>> {
    let mut column = 0;
    runs.flat_map(move |run| {
        let start = column;
        column += run.width;
        super::segments(run, start, selected, palette)
            .into_iter()
            .flatten()
    })
}

pub(crate) struct Rows<R> {
    configuration: Option<Configuration>,
    entries: Vec<Option<Row<R>>>,
    visible: usize,
    previous: Vec<Option<Row<R>>>,
    previous_visible: usize,
    shift: isize,
    searches: usize,
    scratch: Vec<Raw>,
    words: Option<Rc<super::words::Words>>,
}

impl<R> Default for Rows<R> {
    fn default() -> Self {
        Self {
            configuration: None,
            entries: Vec::new(),
            visible: 0,
            previous: Vec::new(),
            previous_visible: 0,
            shift: 0,
            searches: 0,
            scratch: Vec::new(),
            words: None,
        }
    }
}

const MAX_SEARCHES: usize = 8;

fn slot(offset: isize, visible: usize) -> Option<usize> {
    if offset < 0 {
        visible.checked_add(offset.unsigned_abs() - 1)
    } else {
        usize::try_from(offset).ok().filter(|slot| *slot < visible)
    }
}

struct Configuration {
    settings: FontOptions,
    cell: runtime::Size<Pixels>,
    palette: Palette,
    font: gpui::Font,
    font_size: Pixels,
    metrics: (Pixels, Pixels),
    scale: f32,
}

struct Row<R> {
    raw: Vec<Raw>,
    current: Vec<Raw>,
    equivalent: Option<(u64, usize)>,
    runs: Vec<R>,
    selected: Option<std::ops::Range<u16>>,
    position: Point<Pixels>,
    painting: Rc<RowPainting>,
}

impl<R: PartialEq> Row<R> {
    fn paints(&self, row: &FrameRow<'_, R>, position: Point<Pixels>) -> bool {
        self.selected == row.selected
            && self.position.x == position.x
            && (self.position.y == position.y || self.painting.paths.movable())
    }
}

impl Configuration {
    fn matches(&self, renderer: &RowRenderer<'_>) -> bool {
        self.settings == *renderer.settings
            && self.cell == renderer.cell
            && self.palette == *renderer.palette
            && self.font == *renderer.base_font
            && self.font_size == renderer.font_size
            && self.metrics == renderer.metrics
            && self.scale.to_bits() == renderer.window.scale_factor().to_bits()
    }
}

impl<R: PartialEq + Clone> Rows<R> {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn begin(&mut self, renderer: &RowRenderer<'_>, visible: usize, ghosts: usize) {
        if !self
            .configuration
            .as_ref()
            .is_some_and(|key| key.matches(renderer))
        {
            self.entries.clear();
            self.words = None;
            self.configuration = Some(Configuration {
                settings: renderer.settings.clone(),
                cell: renderer.cell,
                palette: *renderer.palette,
                font: renderer.base_font.clone(),
                font_size: renderer.font_size,
                metrics: renderer.metrics,
                scale: renderer.window.scale_factor(),
            });
        }
        std::mem::swap(&mut self.previous, &mut self.entries);
        self.previous_visible = std::mem::replace(&mut self.visible, visible);
        self.entries.clear();
        self.entries.resize_with(visible + ghosts, || None);
        self.shift = 0;
        self.searches = 0;
    }

    pub(super) fn finish(&mut self) {
        self.previous.clear();
    }

    fn cached(
        &mut self,
        row: &FrameRow<'_, R>,
        revision: u64,
        position: Point<Pixels>,
    ) -> Option<Row<R>> {
        let offset = isize::try_from(row.offset).ok()?;
        let equivalent = |old: &Row<R>| {
            row.index
                .is_some_and(|index| old.equivalent == Some((revision, index)))
        };
        if let Some(entry) =
            slot(offset, self.previous_visible).and_then(|slot| self.previous.get_mut(slot))
            && entry.as_ref().is_some_and(|old| {
                old.paints(row, position) && (equivalent(old) || old.runs == row.runs)
            })
        {
            return entry.take();
        }
        if row.runs.is_empty() {
            return None;
        }
        self.moved(row, offset, position).or_else(|| {
            self.shift = self.find_shift(row, offset)?;
            self.moved(row, offset, position)
        })
    }

    fn moved(
        &mut self,
        row: &FrameRow<'_, R>,
        offset: isize,
        position: Point<Pixels>,
    ) -> Option<Row<R>> {
        if self.shift == 0 {
            return None;
        }
        let slot = slot(offset + self.shift, self.previous_visible)?;
        let mut old = self
            .previous
            .get_mut(slot)?
            .take_if(|old| old.paints(row, position) && old.runs == row.runs)?;
        old.equivalent = None;
        Some(old)
    }

    fn find_shift(&mut self, row: &FrameRow<'_, R>, offset: isize) -> Option<isize> {
        if self.searches == MAX_SEARCHES {
            return None;
        }
        self.searches += 1;
        let reach = isize::try_from(self.previous.len()).ok()?;
        (1..=reach)
            .flat_map(|distance| [distance, -distance])
            .find(|shift| {
                slot(offset + shift, self.previous_visible)
                    .and_then(|slot| self.previous.get(slot)?.as_ref())
                    .is_some_and(|old| old.runs == row.runs)
            })
    }

    pub(crate) fn rows_changed<H: super::TerminalHost<Run = R>>(
        &mut self,
        host: &H,
        revision: u64,
        changed: Option<impl Iterator<Item = usize>>,
    ) {
        let Some(config) = &self.configuration else {
            return;
        };
        let Some(frame) = host.frame(config.cell) else {
            return;
        };
        if frame.selection.is_none() {
            return;
        }
        let visible =
            usize::from(frame.viewport.rows) + usize::from(frame.pixel_remainder < gpui::px(0.0));
        let refresh = |index: usize| {
            let Some(slot) = index.checked_sub(frame.first_row) else {
                return;
            };
            let Some(Some(old)) = self.entries.get_mut(slot) else {
                return;
            };
            old.equivalent = None;
            let Some(columns) = old.selected.as_ref() else {
                return;
            };
            if index >= frame.content_rows || host.selected_columns(index).as_ref() != Some(columns)
            {
                return;
            }
            let runs = host.row(index);
            if runs == old.runs {
                return;
            }
            let original = old.runs.iter().zip(&old.raw).map(|(run, raw)| Run {
                text: host.run_text(run),
                width: raw.width,
                style: raw.style,
            });
            let cached = effective(original, Some(columns), &config.palette);
            let fresh = effective(
                project(host, runs, &mut old.current),
                Some(columns),
                &config.palette,
            );
            if fresh.eq(cached) {
                old.equivalent = Some((revision, index));
            }
        };
        match changed {
            Some(indices) => indices.for_each(refresh),
            None => (frame.first_row
                ..frame
                    .first_row
                    .saturating_add(visible)
                    .min(frame.content_rows))
                .for_each(refresh),
        }
    }

    pub(super) fn extra<S: GridSource<Run = R>>(&mut self, source: &S, index: usize) -> &[Raw] {
        project(source, source.row(index), &mut self.scratch).for_each(drop);
        &self.scratch
    }
    pub(super) fn prepare<P: TerminalProfiler, S: GridSource<Run = R>>(
        &mut self,
        source: &S,
        row: &FrameRow<'_, R>,
        revision: u64,
        position: Point<Pixels>,
        renderer: &mut RowRenderer<'_>,
    ) -> (PlacedRow, &[Raw]) {
        let bypass = P::bypass_row_cache();
        if !bypass && let Some(old) = self.cached(row, revision, position) {
            P::count(Counter::RowCacheHit, 1);
            let placed = PlacedRow {
                painting: old.painting.clone(),
                top: position.y,
                offset: position.y - old.position.y,
            };
            let changed = row
                .index
                .is_some_and(|index| old.equivalent == Some((revision, index)));
            let old = self.entries[row.slot].insert(old);
            return (placed, if changed { &old.current } else { &old.raw });
        }
        P::count(Counter::RowCacheMiss, 1);
        let mut painting = RowPainting::default();
        let words = self.words.get_or_insert_with(|| {
            super::words::Words::shared(renderer.settings, renderer.base_font, renderer.font_size)
        });
        let runs = effective(
            project(source, row.runs, &mut self.scratch),
            row.selected.as_ref(),
            renderer.palette,
        );
        renderer.row(runs, row.selected.as_ref(), position, &mut painting, words);
        let painting = Rc::new(painting);
        let placed = PlacedRow {
            painting: painting.clone(),
            top: position.y,
            offset: Pixels::ZERO,
        };
        if bypass {
            return (placed, &self.scratch);
        }
        let row = self.entries[row.slot].insert(Row {
            raw: std::mem::take(&mut self.scratch),
            current: Vec::new(),
            equivalent: None,
            runs: row.runs.to_vec(),
            selected: row.selected.clone(),
            position,
            painting,
        });
        (placed, &row.raw)
    }
}
