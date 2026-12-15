use std::thread::{self, JoinHandle};
use std::time::Duration;

use muxy_app_core::{ServerId, WindowBounds};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Boot, Update};
use rune::{AppHandle, Tx, WindowPlacement};

use crate::state::S;
use crate::state::effects::{self, Runner};
use crate::state::messages::{Msg, WindowCmd};
use crate::state::timers::Clock;
use crate::state::window::Win;

pub(crate) type Updates = async_channel::Receiver<(ServerId, u64, Update)>;

pub(crate) struct Desktop {
    pub(crate) model: S,
    pub(crate) runner: Runner,
}

pub(crate) struct Bridge {
    updates: Updates,
    thread: JoinHandle<()>,
}

impl Desktop {
    pub(crate) fn new(boot: Boot, clock: Clock, handle: Option<AppHandle<Self>>) -> Self {
        let (model, runner, updates) = S::new(boot, clock);
        let mut desktop = Self { model, runner };
        if let Some(handle) = handle {
            desktop.runner.handle = Some(handle.clone());
            handle.update(|d, tx| dispatch(d, Msg::Start, tx));
            desktop.runner.bridge = Some(Bridge::start(updates, handle));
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

impl Bridge {
    fn start(updates: Updates, handle: AppHandle<Desktop>) -> Self {
        let receiver = updates.clone();
        let thread = thread::spawn(move || {
            while let Ok((server, generation, update)) = receiver.recv_blocking() {
                let msg = Msg::ingress(server, generation, update);
                if matches!(msg, Msg::Client(_, ClientEvent::Frame { .. })) {
                    handle.update_if(move |d, tx| dispatch_frame(d, msg, tx));
                } else {
                    handle.update(move |d, tx| dispatch(d, msg, tx));
                }
            }
        });
        Self { updates, thread }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let bridge = self.runner.bridge.take();
        if let Some(bridge) = &bridge {
            bridge.updates.close();
        }
        for epoch in self.model.epochs() {
            self.runner.stop(epoch);
        }
        if let Some(bridge) = bridge {
            let _ = bridge.thread.join();
        }
    }
}

pub(crate) fn dispatch(d: &mut Desktop, msg: Msg, tx: &mut Tx) {
    effects::dispatch(d, msg, tx);
}

fn dispatch_frame(d: &mut Desktop, msg: Msg, tx: &mut Tx) -> bool {
    effects::dispatch(d, msg, tx)
}

pub(crate) fn poll(d: &mut Desktop, seconds: f64, tx: &mut Tx) -> bool {
    if tx.window_key().is_some() {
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
    let bounds = WindowBounds {
        x: f64::from(placement.position.0) / placement.scale,
        y: f64::from(placement.position.1) / placement.scale,
        width: f64::from(placement.content_size.0) / placement.scale,
        height: f64::from(placement.content_size.1) / placement.scale,
    };
    effects::dispatch(d, Msg::Window(Win::Main, WindowCmd::Bounds(bounds)), tx)
}

pub(crate) fn on_focus(d: &mut Desktop, active: bool, tx: &mut Tx) {
    dispatch(d, Msg::Window(Win::Main, WindowCmd::Activate(active)), tx);
}

pub(crate) fn on_quit(d: &mut Desktop, tx: &mut Tx) {
    dispatch(d, Msg::Window(Win::Main, WindowCmd::Close), tx);
}
