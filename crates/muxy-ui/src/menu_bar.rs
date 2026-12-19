#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "Native macOS status item and menu require main-thread AppKit calls"
)]
mod macos;

#[cfg(any(test, feature = "test-support"))]
use std::sync::{Arc, Mutex};

use async_channel::Receiver;
#[cfg(any(test, feature = "test-support"))]
use async_channel::Sender;
#[cfg(any(test, feature = "test-support"))]
use muxy_core::sync::Unpoison;

#[cfg(target_os = "macos")]
use macos::Service;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    ConnectServer,
    RestartServer,
    StopServer,
    OpenSettings,
    HideMenuBar,
    Quit,
    EndAllAndQuit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Labels {
    pub app_name: String,
    pub server_status: String,
    pub app_version: String,
    pub server_version: Option<String>,
    pub connect: String,
    pub restart: String,
    pub stop: String,
    pub settings: String,
    pub hide: String,
    pub quit: String,
    pub end_all_and_quit: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent menu item availability flags"
)]
pub struct State {
    pub visible: bool,
    pub show_connect: bool,
    pub can_connect: bool,
    pub can_restart: bool,
    pub can_stop: bool,
    pub can_quit: bool,
    pub can_end_all: bool,
    pub labels: Labels,
}

#[derive(Debug)]
enum Backend {
    #[cfg(target_os = "macos")]
    Native(Service),
    #[cfg(any(test, feature = "test-support"))]
    Simulated(SimulatedMenuBar),
    Absent,
}

#[derive(Debug)]
pub struct MenuBar(Backend);

impl MenuBar {
    #[cfg(target_os = "macos")]
    pub fn start() -> (Self, Receiver<Action>) {
        if let Some((service, actions)) = Service::start() {
            (Self(Backend::Native(service)), actions)
        } else {
            let (_, actions) = async_channel::bounded(1);
            (Self(Backend::Absent), actions)
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start() -> (Self, Receiver<Action>) {
        let (_, actions) = async_channel::bounded(1);
        (Self(Backend::Absent), actions)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn absent() -> (Self, Receiver<Action>) {
        let (_, actions) = async_channel::bounded(1);
        (Self(Backend::Absent), actions)
    }

    pub fn update(&self, state: &State) {
        let _ = state;
        match &self.0 {
            #[cfg(target_os = "macos")]
            Backend::Native(service) => service.update(state),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(simulated) => {
                *simulated.state.lock().unpoison() = Some(state.clone());
            }
            Backend::Absent => {}
        }
    }

    pub fn remove(&self) {
        match &self.0 {
            #[cfg(target_os = "macos")]
            Backend::Native(service) => service.remove(),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(simulated) => {
                *simulated.state.lock().unpoison() = None;
            }
            Backend::Absent => {}
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct SimulatedMenuBar {
    state: Arc<Mutex<Option<State>>>,
    actions: Sender<Action>,
}

#[cfg(any(test, feature = "test-support"))]
impl SimulatedMenuBar {
    pub fn start() -> (MenuBar, Receiver<Action>, Self) {
        let (sender, actions) = async_channel::bounded(32);
        let simulated = Self {
            state: Arc::default(),
            actions: sender,
        };
        (
            MenuBar(Backend::Simulated(simulated.clone())),
            actions,
            simulated,
        )
    }

    pub fn state(&self) -> Option<State> {
        self.state.lock().unpoison().clone()
    }

    pub fn trigger(&self, action: Action) {
        let _ = self.actions.try_send(action);
    }
}
