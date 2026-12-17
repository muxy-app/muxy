use super::{Desktop, S, Win};
use crate::state::{TimerKey, messages::WindowCmd};
use muxy_app_core::WindowBounds;
use rune::{App, Display, Tx, WindowPlacement};
use std::time::Duration;

const SETTLE: Duration = Duration::from_secs(1);
type Screen = [f64; 4];

#[derive(Default)]
pub(super) struct Frame {
    settled: Option<WindowBounds>,
    current: Option<WindowBounds>,
    restore: Option<WindowBounds>,
    screens: Vec<Screen>,
    fullscreen: bool,
    suspended: bool,
}

impl Frame {
    fn reconfigure(&mut self, screens: &[Screen]) {
        self.screens = screens.to_vec();
        if !self.suspended {
            self.restore = self.restore.or(self.settled);
        }
    }

    fn observe(&mut self, placement: WindowPlacement, bounds: WindowBounds) {
        self.suspended = placement.minimized || placement.maximized || placement.full_screen;
        if self.fullscreen && !self.suspended {
            self.restore = self.settled;
            if self.screens.is_empty()
                && let Some(((x, y), (w, h))) = placement.display
            {
                self.screens.push(
                    [f64::from(x), f64::from(y), f64::from(w), f64::from(h)]
                        .map(|v| v / placement.scale),
                );
            }
        }
        self.fullscreen = placement.full_screen;
        if !self.suspended {
            self.current = Some(bounds);
            self.settled.get_or_insert(bounds);
        }
    }

    fn settle(&mut self) -> Option<WindowBounds> {
        if self.suspended {
            self.restore = None;
            return None;
        }
        if let Some(b) = self.restore {
            if !self.screens.iter().any(|&[x, y, w, h]| {
                b.x >= x && b.y >= y && b.x + b.width <= x + w && b.y + b.height <= y + h
            }) {
                return None;
            }
            self.restore = None;
            if self.current != Some(b) {
                self.settled = Some(b);
                return Some(b);
            }
        }
        self.settled = self.current;
        None
    }
}

pub(crate) fn watch(app: App<Desktop>) -> App<Desktop> {
    let handle = app.handle();
    app.on_displays(move |_, displays| {
        let screens: Vec<_> = displays.iter().map(Display::native_bounds).collect();
        handle.update_if(move |d, tx| {
            changed(d, &screens, tx);
            false
        });
    })
}

pub(crate) fn changed(d: &mut Desktop, screens: &[Screen], tx: &mut Tx) {
    for (&win, ui) in &mut d.model.windows {
        if win != Win::Quick {
            ui.frame.reconfigure(screens);
            d.runner.timer(TimerKey::Frame(win), Some(SETTLE), tx);
        }
    }
}

pub(crate) fn observe(
    d: &mut Desktop,
    win: Win,
    placement: WindowPlacement,
    bounds: WindowBounds,
    tx: &mut Tx,
) {
    if let Some(ui) = d.model.windows.get_mut(&win) {
        ui.frame.observe(placement, bounds);
        d.runner.timer(TimerKey::Frame(win), Some(SETTLE), tx);
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "The size came from Rune logical content points"
)]
pub(in crate::state) fn settle(s: &mut S, win: Win, out: &mut super::Effects) {
    if let Some(ui) = s.windows.get_mut(&win)
        && let Some(b) = ui.frame.settle()
    {
        if let Some((window, _)) = &ui.parent {
            window.set_outer_frame((b.x, b.y), (b.width as f32, b.height as f32));
        }
        super::window(s, win, WindowCmd::Bounds(b), out);
    }
}
