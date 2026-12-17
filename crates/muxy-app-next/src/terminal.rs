mod colors;
mod cursor;
mod font;
mod images;
mod padding;
mod rows;
mod shapes;
mod slide;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use muxy_app_core::selection::Selection;
use muxy_app_core::{PaneId, settings::TerminalSettings};
use muxy_client::RunGrid;
use muxy_protocol::{Color as Ink, Run, Size};
use muxy_ui_next::theme::ColorScheme;
use rune::{El, Env, Live, RetainedRegion, el};

use crate::desktop::{Desktop, dispatch};
use crate::state::{
    S,
    messages::{Damage, Msg, SessionCmd},
    window::Win,
};
use colors::Palette;
pub(crate) use colors::{server_colors, window_colors};
use font::Font;
pub(crate) use images::Picture;
pub(crate) use padding::Frame;
use rows::{Line, Row, Rows};
use shapes::Cells;

pub(crate) fn smoothing(settings: &TerminalSettings) -> rune::FontSmoothing {
    if settings.font.thicken {
        rune::FontSmoothing::On
    } else {
        rune::FontSmoothing::Off
    }
}

pub(crate) fn transparent(settings: &TerminalSettings) -> bool {
    if cfg!(target_os = "macos") {
        settings.options.background_vibrancy > 0
            || settings.options.background_opacity.is_some_and(|a| a < 1.0)
    } else {
        !cfg!(windows)
    }
}

#[derive(Default)]
pub(crate) struct WindowStyle(RefCell<Vec<Rc<Appearance>>>);

impl WindowStyle {
    pub(crate) fn get(&self, model: &S, win: Win, id: PaneId, env: Option<Env>) -> Rc<Appearance> {
        let mut cached = self.0.borrow_mut();
        let size = model.font_size(id);
        if let Some(env) = env {
            cached.retain(|a| a.dark == env.system_dark && a.scale == env.scale.to_bits());
        }
        if let Some(style) = cached
            .iter()
            .find(|a| a.font.style.size.to_bits() == size.to_bits())
        {
            return style.clone();
        }
        let env = env
            .or_else(|| {
                cached
                    .first()
                    .map(|a| Env::new(a.dark, f32::from_bits(a.scale)))
            })
            .unwrap_or_default();
        cached.retain(|a| Rc::strong_count(a) > 1);
        let scheme = model.scheme(model.theme(win, env.system_dark), env.system_dark);
        let mut settings = model.terminal.clone();
        settings.font_size = size;
        if win == Win::Quick {
            settings.options.background_opacity = Some(model.quick_alpha());
        }
        let style = Rc::new(Appearance::new(&settings, &scheme, env));
        cached.push(style.clone());
        style
    }
}

#[derive(PartialEq)]
pub(crate) struct Appearance {
    dark: bool,
    scale: u32,
    font: Font,
    palette: Palette,
    cursor_thickness: muxy_app_core::settings::CellHeight,
    cursor_opacity: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Highlights<'a> {
    pub links: &'a [crate::state::links::Span],
    pub pictures: &'a [Picture],
    pub selection: Option<Selection>,
    pub find: Option<&'a crate::state::find::Find>,
}

#[derive(Default, PartialEq)]
struct Marks {
    link: Option<Range<u16>>,
    selected: Range<u16>,
    matches: Vec<(muxy_protocol::SearchMatch, bool)>,
}

impl Appearance {
    fn new(settings: &TerminalSettings, scheme: &ColorScheme, env: Env) -> Self {
        Self {
            dark: env.system_dark,
            scale: env.scale.to_bits(),
            font: Font::new(settings, env.scale),
            palette: Palette::new(scheme, &settings.options),
            cursor_thickness: settings.options.cursor_thickness,
            cursor_opacity: settings.options.cursor_opacity,
        }
    }

    fn cells(&self) -> Cells {
        Cells::new(
            self.font.width,
            self.font.height,
            f32::from_bits(self.scale),
        )
    }

    #[cfg(test)]
    fn row(&self, index: usize, runs: &[Run], split: bool) -> Row {
        self.highlight(index, runs, split, &Marks::default())
    }

    fn highlight(&self, index: usize, runs: &[Run], split: bool, marks: &Marks) -> Row {
        let selected = &marks.selected;
        let cells = self.cells();
        let mut line = Line::default();
        let draw = |line: &mut Line, col: u16, run: &Run, active: bool| {
            let end = col.saturating_add(run.width);
            let (fg, bg) = if active {
                self.palette.selected(run.style).into()
            } else {
                self.palette.style(run.style)
            };
            if active || run.style.inverse || run.style.bg != Ink::Default {
                let alpha = if active { 1.0 } else { self.palette.cell_alpha };
                line.backgrounds.push((col, end, bg.alpha(alpha)));
            }
            if !run.style.invisible {
                let ink = self.palette.readable(run, fg, bg);
                line.shape = cells.decorate(std::mem::take(&mut line.shape), col, run, ink, |c| {
                    self.palette.resolve(c, ink)
                });
                self.font.draw(line, cells, (index, col), run, ink);
            }
        };
        let mut col = 0u16;
        for run in runs {
            let end = col.saturating_add(run.width);
            let a = selected.start.max(col);
            let b = selected.end.min(end);
            if a < b
                && (a > col || b < end)
                && run.text.is_ascii()
                && run.text.len() == usize::from(run.width)
            {
                for (start, stop, active) in [(col, a, false), (a, b, true), (b, end, false)] {
                    if start < stop {
                        draw(
                            &mut line,
                            start,
                            &Run {
                                text: run.text[usize::from(start - col)..usize::from(stop - col)]
                                    .into(),
                                width: stop - start,
                                style: run.style,
                            },
                            active,
                        );
                    }
                }
            } else {
                draw(&mut line, col, run, a < b);
            }
            col = end;
        }
        if col < selected.end {
            line.backgrounds.push((
                col.max(selected.start),
                selected.end,
                self.palette.selected(muxy_protocol::Style::default())[1],
            ));
        }
        for &(m, current) in &marks.matches {
            let ink = self
                .palette
                .resolve(Ink::Indexed(3), self.palette.background);
            line.backgrounds.push((
                m.start,
                m.end,
                ink.alpha(muxy_ui_next::theme::terminal::SEARCH[usize::from(current)]),
            ));
        }
        if let Some(c) = &marks.link {
            line.shape = cells.underline(line.shape, c, self.palette.foreground);
        }
        line.finish(runs, self.font.style, split)
    }
}

struct Cache {
    appearance: Rc<Appearance>,
    rows: Rows,
    header: Option<rune::Color>,
    dimmed: bool,
    cursor: cursor::Mode,
    pictures: Vec<Picture>,
    marks: Vec<Marks>,
    frame: Option<Frame>,
    page: Option<f64>,
    slide: slide::Slide,
    #[cfg(test)]
    builds: usize,
    #[cfg(test)]
    displayed: RefCell<Vec<Rc<rune::GridRow>>>,
}

pub(crate) struct PanePaint {
    region: RetainedRegion,
    ime_offset: Live<[f32; 2]>,
    size: Size,
    cache: RefCell<Cache>,
}

impl Cache {
    fn refresh_header(&mut self, size: Size) -> bool {
        let header = self.rows.header_background(size, &self.appearance.palette);
        std::mem::replace(&mut self.header, header) != header
    }
}

impl PanePaint {
    pub(crate) fn new(size: Size, appearance: Rc<Appearance>) -> Self {
        Self {
            region: RetainedRegion::new(),
            ime_offset: Live::new([0.0; 2]),
            size,
            cache: RefCell::new(Cache {
                appearance,
                rows: Rows::default(),
                header: None,
                dimmed: false,
                cursor: cursor::Mode::Hidden,
                pictures: Vec::new(),
                marks: Vec::new(),
                frame: None,
                page: None,
                slide: slide::Slide::default(),
                #[cfg(test)]
                builds: 0,
                #[cfg(test)]
                displayed: RefCell::default(),
            }),
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn patch(
        &mut self,
        grid: &RunGrid,
        damage: &Damage,
        page: Option<(usize, usize, f64)>,
        animate: Option<f64>,
        highlights: Highlights<'_>,
    ) -> bool {
        let Highlights {
            pictures,
            selection,
            find,
            links,
        } = highlights;
        let marked = selection.is_some() || find.is_some() || !links.is_empty();
        let resized = self.size != grid.size;
        self.size = grid.size;
        let cache = self.cache.get_mut();
        let indices = match damage {
            Damage::Rows(indices) if !resized => Some(indices.as_slice()),
            _ => None,
        };
        if animate.is_some() || cache.slide.shift > 0.0 {
            cache.slide.update(
                &cache.rows,
                grid,
                damage,
                animate.filter(|_| page.is_none()),
            );
        }
        let split = cache.place(pictures, grid, page);
        let page_changed = page.is_some() != cache.page.is_some();
        if page.is_none() {
            self.ime_offset.set(cursor::offset(
                grid.cursor,
                &cache.appearance.font,
                cache.slide.shift,
            ));
        }
        let build = &mut |index, runs: &[Run], selected: &Marks| {
            #[cfg(test)]
            {
                cache.builds += 1;
            }
            cache.appearance.highlight(index, runs, split, selected)
        };
        if page.is_some() || marked || !cache.marks.is_empty() {
            let (start, height, offset) =
                page.unwrap_or((grid.history.len(), grid.rows.len(), 0.0));
            let previous = cache.page.unwrap_or_default().ceil() as usize;
            cache.page = page.map(|(_, _, offset)| offset);
            let old_marks = std::mem::take(&mut cache.marks);
            let back = offset.ceil() as usize;
            let old = &cache.rows.0;
            cache.rows.0 = (0..height + usize::from(offset.fract() != 0.0))
                .map(|i| {
                    let runs = grid.content_row(start + i).unwrap_or_default();
                    let selected = selection
                        .and_then(|s| {
                            let row = isize::try_from(start + i).ok()?
                                - isize::try_from(grid.history.len()).ok()?;
                            Some(s.columns(row, crate::state::selection::borrowed(grid)))
                        })
                        .unwrap_or_default();
                    let marks = Marks {
                        link: links
                            .iter()
                            .find(|(row, _)| {
                                grid.history.len().checked_add_signed(*row) == Some(start + i)
                            })
                            .map(|(_, c)| c.clone()),
                        selected,
                        matches: find.map_or_else(Vec::new, |f| f.highlights(grid, start + i)),
                    };
                    let source = (i + previous)
                        .checked_sub(back)
                        .filter(|&j| old_marks.get(j).unwrap_or(&Marks::default()) == &marks)
                        .and_then(|j| old.get(j));
                    let row = source
                        .filter(|row| {
                            row.runs.as_ref() == runs
                                && (!row.alternating_shade || previous % 2 == back % 2)
                        })
                        .map_or_else(|| build(i, runs, &marks), Clone::clone);
                    if marked {
                        cache.marks.push(marks);
                    }
                    row
                })
                .collect();
        } else {
            cache.page = None;
            cache.rows.patch(
                grid,
                indices,
                |_, _| true,
                |i, r| build(i, r, &Marks::default()),
            );
        }
        let changed = cache.refresh_header(self.size);
        self.region.invalidate() && !resized && !page_changed && !changed
    }

    pub(crate) fn header_colors(&self) -> [rune::Color; 2] {
        let cache = self.cache.borrow();
        let palette = &cache.appearance.palette;
        let bg = cache.header.unwrap_or(palette.background);
        let fg = muxy_ui_next::theme::terminal::readable_on(
            bg,
            [palette.foreground, palette.background],
        );
        [bg, fg]
    }

    pub(crate) fn shift(&self) -> f32 {
        self.cache.borrow().slide.shift
    }

    pub(crate) fn sliding(&self) -> bool {
        self.cache.borrow().slide.shift > 0.0
    }

    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.cache.borrow().builds
    }

    #[cfg(test)]
    pub(crate) fn row(&self, index: usize) -> Rc<rune::GridRow> {
        self.cache.borrow().rows.0[index].text.clone()
    }

    fn view(
        &self,
        key: (Win, PaneId),
        appearance: &Rc<Appearance>,
        frame: Frame,
        colors: [rune::Color; 2],
        dimmed: bool,
        cursor: cursor::Mode,
    ) -> El {
        let mut cache = self.cache.borrow_mut();
        if cache.appearance != *appearance {
            cache.appearance = appearance.clone();
            let split = cache.pictures.iter().any(Picture::middle);
            let Cache { rows, marks, .. } = &mut *cache;
            for (i, row) in rows.0.iter_mut().enumerate() {
                *row = appearance.highlight(
                    i,
                    &row.runs,
                    split,
                    marks.get(i).unwrap_or(&Marks::default()),
                );
            }
            #[cfg(test)]
            {
                cache.builds += cache.rows.0.len();
            }
            cache.refresh_header(self.size);
            self.region.invalidate();
        }
        let focus_changed = std::mem::replace(&mut cache.dimmed, dimmed) != dimmed;
        let cursor_changed = std::mem::replace(&mut cache.cursor, cursor) != cursor;
        if cache.frame.replace(frame) != Some(frame) || focus_changed || cursor_changed {
            self.region.invalidate();
        }
        self.region
            .view(format!("screen-{}", key.1), move |d: &Desktop, _| {
                let cache = d.paint[&key].cache.borrow();
                #[allow(clippy::cast_possible_truncation)]
                let shift = cache
                    .page
                    .map_or(cache.slide.shift, |p| (p - p.ceil()) as f32);
                let sliding = (shift > 0.0).then(|| cache.slide.rows(&cache.rows));
                let rows = sliding.as_ref().unwrap_or(&cache.rows);
                #[cfg(test)]
                cache
                    .displayed
                    .replace(rows.0.iter().map(|r| r.text.clone()).collect());
                let mut pane = frame.draw(
                    rows,
                    &cache.appearance,
                    format!("grid-{}", key.1),
                    shift - shift.ceil(),
                    &cache.pictures,
                );
                if cache.dimmed {
                    pane = pane.dim(muxy_ui_next::theme::terminal::UNFOCUSED_OPACITY);
                }
                if !d.model.windows[&key.0].hides_terminal_scroll()
                    && let Some(thumb) = d.model.scrollbar(key.1, colors)
                {
                    pane = pane.child(thumb);
                }
                if cache.cursor != cursor::Mode::Hidden
                    && let Some(grid) = d.model.live_grid(key.1)
                    && grid.cursor.visible
                    && grid.cursor.col < grid.size.cols
                    && grid.cursor.row < grid.size.rows
                {
                    pane = pane.child(cursor::paint(
                        &cache,
                        frame,
                        grid.cursor,
                        &d.model.cursor_opacity,
                    ));
                }
                pane
            })
            .size(frame.width, frame.height)
            .absolute(0.0, 0.0)
    }
}

pub(crate) fn pane(
    d: &Desktop,
    win: Win,
    id: PaneId,
    host: El,
    env: Env,
    k: &muxy_ui_next::Kit,
) -> El {
    let Some(ui) = d.model.windows.get(&win) else {
        return host;
    };
    let appearance = ui.terminal.get(&d.model, win, id, Some(env));
    let cell = [appearance.font.width, appearance.font.height];
    let opts = &d.model.terminal.options;
    let dark = env.system_dark;
    let key = format!(
        "viewport-{id}-{dark}-{}-{cell:?}-{:?}-{:?}-{}-{:?}",
        env.scale, opts.padding_x, opts.padding_y, opts.padding_balance, opts.padding_color
    );
    let measure = el()
        .key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_layout_tx(move |d: &mut Desktop, bounds, tx| {
            let frame = Frame::new(bounds, cell, env.scale, &d.model.terminal.options);
            dispatch(
                d,
                Msg::Session(win, SessionCmd::Viewport(id, frame, dark)),
                tx,
            );
        });
    let mut host = crate::state::mouse::bind(host.child(measure), win, id, cell)
        .role("terminal")
        .label(muxy_core::tr!("Terminal").as_ref())
        .read_only(true);
    if let Some(paint) = d.paint.get(&(win, id)) {
        let frame = d
            .model
            .frame(id)
            .or_else(|| paint.cache.borrow().frame)
            .unwrap_or_else(|| Frame::fitting(paint.size, cell, env.scale, opts));
        let live = d.model.live_grid(id).filter(|_| !d.model.scrolled(id));
        let focused = ui.focused_pane() == Some(id);
        let preedit = d.model.preedit(win, id);
        let cursor = if live.is_none() || preedit.is_some() {
            cursor::Mode::Hidden
        } else if focused {
            cursor::Mode::Focused
        } else {
            cursor::Mode::Hollow
        };
        host = host.child(paint.view(
            (win, id),
            &appearance,
            frame,
            [k.c.text_faint, k.c.text_muted],
            d.model.active(win).is_some_and(|active| active != id),
            cursor,
        ));
        if let Some(grid) = live {
            if d.model.browsing(id) {
                let [width, height] = cell;
                let x = frame.x + width * f32::from(grid.cursor.col);
                let y = frame.y + height * f32::from(grid.cursor.row);
                host = host.child(el().key("path-anchor").absolute(x, y).size(width, height));
            }
            if focused {
                let cache = paint.cache.borrow();
                paint.ime_offset.set(cursor::offset(
                    grid.cursor,
                    &appearance.font,
                    cache.slide.shift,
                ));
                host = host.child(cursor::ime(
                    &cache,
                    frame,
                    &paint.ime_offset,
                    preedit,
                    &d.model.terminal,
                ));
            }
        }
    }
    host
}
