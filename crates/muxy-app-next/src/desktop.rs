use std::collections::HashMap;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use muxy_app_core::{PaneId, ServerId, WindowBounds};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Boot, Update};
use rune::{AppHandle, Tx, WindowPlacement};

use crate::state::S;
use crate::state::effects::{self, Runner};
use crate::state::messages::{Msg, WindowCmd};
use crate::state::timers::Clock;
use crate::state::window::Win;
use crate::terminal::PanePaint;

pub(crate) const MAIN: &str = "main";

pub(crate) fn primary(tx: &Tx) -> bool {
    tx.window_key().is_none_or(|key| key == MAIN)
}

pub(crate) type WorkerUpdate = (ServerId, u64, Update);
pub(crate) type Updates = async_channel::Receiver<WorkerUpdate>;

pub(crate) struct Desktop {
    #[cfg(target_os = "macos")]
    pub(crate) ghost: Option<crate::view::move_drag::Ghost>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) pages: crate::state::webview::Pages,
    pub(crate) model: S,
    pub(crate) runner: Runner,
    pub(crate) paint: HashMap<(Win, PaneId), PanePaint>,
}

pub(crate) struct Bridge<T> {
    updates: async_channel::Receiver<T>,
    thread: Option<JoinHandle<()>>,
}

impl Desktop {
    pub(crate) fn new(boot: Boot, clock: Clock, handle: Option<AppHandle<Self>>) -> Self {
        let (model, runner, updates) = S::new(boot, clock);
        let mut desktop = Self {
            #[cfg(target_os = "macos")]
            ghost: None,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            pages: crate::state::webview::Pages::default(),
            model,
            runner,
            paint: HashMap::new(),
        };
        if let Some(handle) = handle {
            desktop.runner.handle = Some(handle.clone());
            let found = handle.clone();
            let _ = rune::task::spawn_background("project-apps", move || {
                let apps = muxy_desktop_core::opener::project_apps();
                #[cfg(target_os = "macos")]
                let icons = apps
                    .iter()
                    .filter_map(|a| Some((a.id.clone(), muxy_ui_next::application_icon(&a.path)?)))
                    .collect();
                found.update(move |d, _| {
                    d.model.apps = apps;
                    #[cfg(target_os = "macos")]
                    {
                        d.model.app_icons = icons;
                    }
                });
            });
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
    if matches!(
        msg,
        Msg::Client(
            _,
            ClientEvent::Frame { .. }
                | ClientEvent::Metadata {
                    event: muxy_protocol::MetadataEvent::History { .. },
                    ..
                }
        ) | Msg::Pixels(..)
    ) {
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
    #[cfg(unix)]
    crate::state::quick::poll(d, tx);
    #[cfg(feature = "tooling")]
    if rune::is_headless()
        && std::env::var_os("MUXY_QUICK_PREVIEW").is_some()
        && d.model.state.quick_terminal().is_none()
        && matches!(
            d.model.server_status(ServerId::local()),
            crate::state::window::ServerStatus::Connected
        )
    {
        dispatch(d, crate::state::quick::action("show"), tx);
    }
    d.model.poll_art(seconds, tx);
    let changed = d.model.problems.sync(&mut d.runner, tx);
    #[cfg(target_os = "macos")]
    let changed = crate::state::webview::attach(d, tx) || changed;
    d.drain_timers(tx) || changed
}

pub(crate) fn on_placement(d: &mut Desktop, placement: WindowPlacement, tx: &mut Tx) -> bool {
    let (x, y) = placement.logical_position();
    let (width, height) = placement.logical_content_size();
    let bounds = WindowBounds {
        x,
        y,
        width: f64::from(width),
        height: f64::from(height),
    };
    let win = Win::key(tx.window_key());
    #[cfg(target_os = "macos")]
    crate::state::window::frame::observe(d, win, placement, bounds, tx);
    if placement.minimized || placement.full_screen || placement.maximized {
        return false;
    }
    effects::dispatch(d, Msg::Window(win, WindowCmd::Bounds(bounds)), tx)
}

pub(crate) fn on_focus(d: &mut Desktop, active: bool, tx: &mut Tx) {
    dispatch(
        d,
        Msg::Window(Win::key(tx.window_key()), WindowCmd::Activate(active)),
        tx,
    );
}

pub(crate) fn on_quit(d: &mut Desktop, tx: &mut Tx) {
    dispatch(d, Msg::Window(Win::Main, WindowCmd::Close), tx);
}
