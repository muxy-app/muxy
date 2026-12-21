use super::{
    Counter, FontOptions, FrameRow, GridSource, Palette, Pixels, Point, Rc, RowPainting,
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
    scratch: Vec<Raw>,
}

impl<R> Default for Rows<R> {
    fn default() -> Self {
        Self {
            configuration: None,
            entries: Vec::new(),
            scratch: Vec::new(),
        }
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
    collect_glyphs: bool,
    painting: Rc<RowPainting>,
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

    pub(super) fn begin(&mut self, renderer: &RowRenderer<'_>, count: usize) {
        if !self
            .configuration
            .as_ref()
            .is_some_and(|key| key.matches(renderer))
        {
            self.entries.clear();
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
        self.entries.resize_with(count, || None);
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
    ) -> (Rc<RowPainting>, &[Raw]) {
        let bypass = P::bypass_row_cache();
        let slot = &mut self.entries[row.slot];
        let hit = !bypass
            && slot.as_ref().is_some_and(|old| {
                old.selected == row.selected
                    && old.position == position
                    && old.collect_glyphs == row.collect_glyphs
                    && (row
                        .index
                        .is_some_and(|index| old.equivalent == Some((revision, index)))
                        || old.runs == row.runs)
            });
        if hit {
            let Some(old) = slot.as_ref() else {
                unreachable!()
            };
            P::count(Counter::RowCacheHit, 1);
            let changed = row
                .index
                .is_some_and(|index| old.equivalent == Some((revision, index)));
            return (
                old.painting.clone(),
                if changed { &old.current } else { &old.raw },
            );
        }
        P::count(Counter::RowCacheMiss, 1);
        let mut painting = RowPainting::default();
        let runs = effective(
            project(source, row.runs, &mut self.scratch),
            row.selected.as_ref(),
            renderer.palette,
        );
        renderer.row(
            runs,
            row.selected.as_ref(),
            position,
            &mut painting,
            row.collect_glyphs,
        );
        let painting = Rc::new(painting);
        if bypass {
            return (painting, &self.scratch);
        }
        let mut old = slot.take().unwrap_or_else(|| Row {
            runs: Vec::new(),
            selected: None,
            position,
            collect_glyphs: false,
            painting: painting.clone(),
            equivalent: None,
            current: Vec::new(),
            raw: Vec::new(),
        });
        row.runs.clone_into(&mut old.runs);
        old.selected.clone_from(&row.selected);
        old.position = position;
        old.collect_glyphs = row.collect_glyphs;
        old.painting = painting.clone();
        old.equivalent = None;
        std::mem::swap(&mut self.scratch, &mut old.raw);
        (painting, &slot.insert(old).raw)
    }
}
