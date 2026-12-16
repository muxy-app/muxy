use std::collections::HashMap;
use std::rc::Rc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use muxy_app_core::{PaneId, ServerId, WindowBounds};
use muxy_client::{ClientEvent, RunGrid};
use muxy_desktop_core::boot::{Boot, Update};
use muxy_protocol::Size;
use rune::{AppHandle, GridRow, RetainedRegion, Tx, WindowPlacement};

use crate::state::S;
use crate::state::effects::{self, Runner};
use crate::state::messages::{Damage, Msg, WindowCmd};
use crate::state::timers::Clock;
use crate::state::window::Win;

pub(crate) const MAIN: &str = "main";

pub(crate) fn primary(tx: &Tx) -> bool {
    tx.window_key().is_none_or(|key| key == MAIN)
}

pub(crate) type WorkerUpdate = (ServerId, u64, Update);
pub(crate) type Updates = async_channel::Receiver<WorkerUpdate>;

pub(crate) struct Desktop {
    pub(crate) model: S,
    pub(crate) runner: Runner,
    pub(crate) paint: HashMap<(Win, PaneId), PanePaint>,
}

pub(crate) struct PanePaint {
    pub(crate) region: RetainedRegion,
    pub(crate) rows: Vec<Rc<GridRow>>,
    pub(crate) size: Size,
    #[cfg(test)]
    pub(crate) builds: usize,
}

impl PanePaint {
    pub(crate) fn new(size: Size) -> Self {
        Self {
            region: RetainedRegion::new(),
            rows: Vec::new(),
            size,
            #[cfg(test)]
            builds: 0,
        }
    }

    pub(crate) fn patch(&mut self, grid: &RunGrid, damage: Damage) -> bool {
        let resized = self.size != grid.size;
        self.size = grid.size;
        let height = usize::from(grid.size.rows);
        let mut build = |index| {
            #[cfg(test)]
            {
                self.builds += 1;
            }
            Rc::new(GridRow::new(
                grid.row_text(index),
                vec![],
                muxy_ui_next::GRID_TEXT,
            ))
        };
        if !resized
            && self.rows.len() == height
            && let Damage::Rows(indices) = damage
        {
            for index in indices.into_iter().map(usize::from) {
                if let Some(row) = self.rows.get_mut(index) {
                    *row = build(index);
                }
            }
        } else {
            self.rows = (0..height).map(&mut build).collect();
        }
        self.region.invalidate() && !resized
    }
}

pub(crate) struct Bridge<T> {
    updates: async_channel::Receiver<T>,
    thread: Option<JoinHandle<()>>,
}

impl Desktop {
    pub(crate) fn new(boot: Boot, clock: Clock, handle: Option<AppHandle<Self>>) -> Self {
        let (model, runner, updates) = S::new(boot, clock);
        let mut desktop = Self {
            model,
            runner,
            paint: HashMap::new(),
        };
        if let Some(handle) = handle {
            desktop.runner.handle = Some(handle.clone());
            handle.update(|d, tx| dispatch(d, Msg::Start, tx));
            desktop.runner.bridge = Some(Bridge::start(
                updates,
                handle,
                |(server, generation, update)| Msg::ingress(server, generation, update),
            ));
        } else {
            dispatch(&mut desktop, Msg::Start, &mut Tx::default());
        }
        desktop
    }

    pub(crate) fn drain_timers(&mut self, tx: &mut Tx) -> bool {
        let now = self.runner.clock.now();
        let mut redraw = false;
        for (key, deadline) in self.runner.timers.due(now) {
            if self.runner.timers.take(key, deadline) {
                redraw |= effects::dispatch(self, Msg::Timer(key), tx);
            }
        }
        self.runner.timers.arm(self.runner.clock.now(), tx);
        redraw
    }
}

impl<T: Send + 'static> Bridge<T> {
    pub(crate) fn start(
        updates: async_channel::Receiver<T>,
        handle: AppHandle<Desktop>,
        convert: fn(T) -> Msg,
    ) -> Self {
        let receiver = updates.clone();
        let thread = thread::spawn(move || {
            while let Ok(update) = receiver.recv_blocking() {
                post(&handle, convert(update));
            }
        });
        Self {
            updates,
            thread: Some(thread),
        }
    }
}

impl<T> Drop for Bridge<T> {
    fn drop(&mut self) {
        self.updates.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        drop(self.runner.bridge.take());
        for epoch in self.model.epochs() {
            self.runner.stop(epoch);
        }
    }
}

pub(crate) fn dispatch(d: &mut Desktop, msg: Msg, tx: &mut Tx) {
    effects::dispatch(d, msg, tx);
}

pub(crate) fn post(handle: &AppHandle<Desktop>, msg: Msg) {
    if matches!(msg, Msg::Client(_, ClientEvent::Frame { .. })) {
        handle.update_if(move |d, tx| effects::dispatch(d, msg, tx));
    } else {
        handle.update(move |d, tx| dispatch(d, msg, tx));
    }
}

pub(crate) fn poll(d: &mut Desktop, seconds: f64, tx: &mut Tx) -> bool {
    if !primary(tx) {
        return false;
    }
    let clock = &mut d.runner.clock;
    if matches!(clock, Clock::Manual(_)) {
        clock.advance(Duration::from_secs_f64(seconds).saturating_sub(clock.now()));
    }
    d.drain_timers(tx)
}

pub(crate) fn on_placement(d: &mut Desktop, placement: WindowPlacement, tx: &mut Tx) -> bool {
    if placement.minimized || placement.full_screen || placement.maximized {
        return false;
    }
    let (x, y) = placement.logical_position();
    let (width, height) = placement.logical_content_size();
    let bounds = WindowBounds {
        x,
        y,
        width: f64::from(width),
        height: f64::from(height),
    };
    effects::dispatch(d, Msg::Window(Win::Main, WindowCmd::Bounds(bounds)), tx)
}

pub(crate) fn on_focus(d: &mut Desktop, active: bool, tx: &mut Tx) {
    dispatch(d, Msg::Window(Win::Main, WindowCmd::Activate(active)), tx);
}

pub(crate) fn on_quit(d: &mut Desktop, tx: &mut Tx) {
    dispatch(d, Msg::Window(Win::Main, WindowCmd::Close), tx);
}
