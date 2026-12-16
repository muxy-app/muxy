mod colors;
mod font;
mod rows;
mod shapes;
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
use font::Font;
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
pub(crate) struct WindowStyle(RefCell<Option<Rc<Appearance>>>);

impl WindowStyle {
    pub(crate) fn get(&self, model: &S, env: Option<Env>) -> Rc<Appearance> {
        let mut cached = self.0.borrow_mut();
        if let Some(style) = &*cached
            && env.is_none_or(|env| {
                style.dark == env.system_dark && style.scale == env.scale.to_bits()
            })
        {
            return style.clone();
        }
        let env = env.unwrap_or_default();
        let scheme = ColorScheme::named(
            model.settings.appearance.theme(env.system_dark),
            env.system_dark,
        );
        let style = Rc::new(Appearance::new(&model.terminal, &scheme, env));
        *cached = Some(style.clone());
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
    #[cfg(test)]
    builds: usize,
}

pub(crate) struct PanePaint {
    region: RetainedRegion,
    size: Size,
    cache: RefCell<Cache>,
}

impl PanePaint {
    pub(crate) fn new(size: Size, appearance: Rc<Appearance>) -> Self {
        Self {
            region: RetainedRegion::new(),
            size,
            cache: RefCell::new(Cache {
                appearance,
                rows: Rows::default(),
                #[cfg(test)]
                builds: 0,
            }),
        }
    }

    pub(crate) fn patch(&mut self, grid: &RunGrid, damage: &Damage) -> bool {
        let resized = self.size != grid.size;
        self.size = grid.size;
        let cache = self.cache.get_mut();
        let indices = match damage {
            Damage::Rows(indices) if !resized => Some(indices.as_slice()),
            _ => None,
        };
        cache.rows.patch(
            grid,
            indices,
            |_, _| true,
            |index, runs| {
                #[cfg(test)]
                {
                    cache.builds += 1;
                }
                cache.appearance.row(index, runs, false)
            },
        );
        self.region.invalidate() && !resized
    }

    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.cache.borrow().builds
    }

    #[cfg(test)]
    pub(crate) fn row(&self, index: usize) -> Rc<rune::GridRow> {
        self.cache.borrow().rows.0[index].text.clone()
    }

    fn view(&self, key: (Win, PaneId), appearance: &Rc<Appearance>) -> El {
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
        let (cw, ch) = (appearance.font.width, appearance.font.height);
        let w = f32::from(self.size.cols) * cw;
        let h = f32::from(self.size.rows) * ch;
        self.region
            .view(format!("screen-{}", key.1), move |d: &Desktop, _| {
                let pane = &d.paint[&key];
                pane.cache.borrow().rows.draw(
                    pane.size.cols,
                    cw,
                    ch,
                    Some(format!("grid-{}", key.1)),
                    el().size(w, h),
                    None,
                )
            })
            .size(w, h)
    }
}

pub(crate) fn pane(d: &Desktop, id: PaneId, host: El, env: Env) -> El {
    let win = Win::Main;
    let Some(ui) = d.model.windows.get(&win) else {
        return host;
    };
    let appearance = ui.terminal.get(&d.model, Some(env));
    let mut host = host.fill(appearance.palette.background);
    if !d.model.has_viewport(id) {
        let appearance = appearance.clone();
        host = host.on_layout_tx(move |d: &mut Desktop, [_, _, width, height], tx| {
            let size = appearance.font.viewport(width, height);
            dispatch(d, Msg::Session(win, SessionCmd::Viewport(id, size)), tx);
        });
    }
    if let Some(paint) = d.paint.get(&(win, id)) {
        return host.child(paint.view((win, id), &appearance));
    }
    host
}
