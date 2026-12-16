mod colors;
mod cursor;
mod font;
mod padding;
mod rows;
mod shapes;
mod slide;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use muxy_app_core::{PaneId, settings::TerminalSettings};
use muxy_client::RunGrid;
use muxy_protocol::{Color as Ink, Run, Size};
use muxy_ui_next::theme::ColorScheme;
use rune::{El, Env, RetainedRegion, el};

use crate::desktop::{Desktop, dispatch};
use crate::state::{
    S,
    messages::{Damage, Msg, SessionCmd},
    window::Win,
};
use colors::Palette;
pub(crate) use colors::server_colors;
use font::Font;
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

#[derive(Default)]
pub(crate) struct WindowStyle(RefCell<Vec<Rc<Appearance>>>);

impl WindowStyle {
    pub(crate) fn get(&self, model: &S, id: PaneId, env: Option<Env>) -> Rc<Appearance> {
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
        let scheme = ColorScheme::named(
            model.settings.appearance.theme(env.system_dark),
            env.system_dark,
        );
        let mut settings = model.terminal.clone();
        settings.font_size = size;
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
}

impl Appearance {
    fn new(settings: &TerminalSettings, scheme: &ColorScheme, env: Env) -> Self {
        Self {
            dark: env.system_dark,
            scale: env.scale.to_bits(),
            font: Font::new(settings, env.scale),
            palette: Palette::new(scheme, &settings.options),
        }
    }

    fn cells(&self) -> Cells {
        Cells::new(
            self.font.width,
            self.font.height,
            f32::from_bits(self.scale),
        )
    }

    fn row(&self, index: usize, runs: &[Run], split: bool) -> Row {
        let cells = self.cells();
        let mut line = Line::default();
        let mut col = 0u16;
        for run in runs {
            let end = col.saturating_add(run.width);
            let (fg, bg) = self.palette.style(run.style);
            if run.style.inverse || run.style.bg != Ink::Default {
                line.backgrounds.push((col, end, bg));
            }
            if !run.style.invisible {
                let ink = self.palette.readable(run, fg, bg);
                line.shape =
                    cells.decorate(line.shape, col, run, ink, |c| self.palette.resolve(c, ink));
                self.font.draw(&mut line, cells, (index, col), run, ink);
            }
            col = end;
        }
        line.finish(runs, self.font.style, split)
    }
}

struct Cache {
    appearance: Rc<Appearance>,
    rows: Rows,
    frame: Option<Frame>,
    page: Option<f64>,
    slide: slide::Slide,
    #[cfg(test)]
    builds: usize,
}

pub(crate) struct PanePaint {
    region: RetainedRegion,
    cursor: cursor::Overlay,
    size: Size,
    cache: RefCell<Cache>,
}

impl PanePaint {
    pub(crate) fn new(size: Size, appearance: Rc<Appearance>) -> Self {
        Self {
            region: RetainedRegion::new(),
            cursor: cursor::Overlay::new(),
            size,
            cache: RefCell::new(Cache {
                appearance,
                rows: Rows::default(),
                frame: None,
                page: None,
                slide: slide::Slide::default(),
                #[cfg(test)]
                builds: 0,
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
    ) -> bool {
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
        let overlay_changed = (page.is_none() && self.cursor.update(grid, cache))
            || page.is_some() != cache.page.is_some();
        let build = &mut |index, runs: &[Run]| {
            #[cfg(test)]
            {
                cache.builds += 1;
            }
            cache.appearance.row(index, runs, false)
        };
        if let Some((start, height, offset)) = page {
            let previous = cache.page.replace(offset).unwrap_or_default().ceil() as usize;
            let back = offset.ceil() as usize;
            let old = &cache.rows.0;
            cache.rows.0 = (0..height + usize::from(offset.fract() != 0.0))
                .map(|i| {
                    let runs = grid.content_row(start + i).unwrap_or_default();
                    let source = (i + previous).checked_sub(back).and_then(|j| old.get(j));
                    source
                        .filter(|row| {
                            row.runs.as_ref() == runs
                                && (!row.alternating_shade || previous % 2 == back % 2)
                        })
                        .map_or_else(|| build(i, runs), Clone::clone)
                })
                .collect();
        } else {
            cache.page = None;
            cache.rows.patch(grid, indices, |_, _| true, build);
        }
        self.region.invalidate() && !resized && !overlay_changed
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
    ) -> El {
        let mut cache = self.cache.borrow_mut();
        if cache.appearance != *appearance {
            cache.appearance = appearance.clone();
            for (i, row) in cache.rows.0.iter_mut().enumerate() {
                *row = appearance.row(i, &row.runs, false);
            }
            #[cfg(test)]
            {
                cache.builds += cache.rows.0.len();
            }
            self.region.invalidate();
        }
        if cache.frame.replace(frame) != Some(frame) {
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
                let mut pane = frame.draw(
                    sliding.as_ref().unwrap_or(&cache.rows),
                    &cache.appearance,
                    format!("grid-{}", key.1),
                    shift - shift.ceil(),
                );
                if let Some(thumb) = d.model.scrollbar(key.1, colors) {
                    pane = pane.child(thumb);
                }
                pane
            })
            .size(frame.width, frame.height)
            .absolute(0.0, 0.0)
    }
}

pub(crate) fn pane(d: &Desktop, id: PaneId, host: El, env: Env, k: &muxy_ui_next::Kit) -> El {
    let win = Win::Main;
    let Some(ui) = d.model.windows.get(&win) else {
        return host;
    };
    let appearance = ui.terminal.get(&d.model, id, Some(env));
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
    let mut host = host.fill(appearance.palette.background).child(measure);
    host = crate::state::mouse::bind(host, id, cell).role("group");
    if let Some(paint) = d.paint.get(&(win, id)) {
        let frame = d
            .model
            .frame(id)
            .or_else(|| paint.cache.borrow().frame)
            .unwrap_or_else(|| Frame::fitting(paint.size, cell, env.scale, opts));
        host = host.child(paint.view(
            (win, id),
            &appearance,
            frame,
            [k.c.text_faint, k.c.text_muted],
        ));
        if d.model.live_grid(id).is_some() && !d.model.scrolled(id) {
            let focus = (ui.focused_pane() == Some(id)).then_some(&d.model.cursor_opacity);
            host = host.child(paint.cursor.view(
                &paint.cache.borrow(),
                frame,
                focus,
                d.model.preedit(win, id),
                &d.model.terminal,
            ));
        }
    }
    host
}
