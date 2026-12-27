#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(any(test, feature = "test-support"))]
use std::sync::{Arc, Mutex};

use async_channel::Receiver;
#[cfg(any(test, feature = "test-support"))]
use async_channel::Sender;

#[cfg(windows)]
use self::windows::Service;
#[cfg(windows)]
pub use self::windows::{ACTIVATION_ARGUMENT, identify_process, registration};
use crate::ServiceError;
#[cfg(any(test, feature = "test-support"))]
use crate::sync::Unpoison;
#[cfg(target_os = "linux")]
use linux::Service;
#[cfg(target_os = "macos")]
use macos::Service;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    MissingAppBundle,
    DisabledInSystemSettings,
    SessionBus(String),
    NoService,
    DesktopRefused(String),
    WindowsSetup(String),
    DisabledInWindowsSettings,
    WindowsRefused(String),
}

pub type Availability = crate::Support<Failure>;
pub const CAPABILITY: Availability = Ok(());

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    Opened(String),
    Capability(Availability),
}

#[derive(Debug)]
enum Backend {
    Native(Service),
    #[cfg(any(test, feature = "test-support"))]
    Simulated(SimulatedNotifications),
    Absent(ServiceError<Failure>),
}

#[derive(Debug)]
pub struct Notifications(Backend);

impl Notifications {
    pub fn start() -> (Self, Receiver<Event>) {
        match Service::start() {
            Ok((service, events)) => (Self(Backend::Native(service)), events),
            Err(error) => {
                let (_, events) = async_channel::bounded(1);
                (Self(Backend::Absent(error.into())), events)
            }
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn absent() -> (Self, Receiver<Event>) {
        let (_, events) = async_channel::bounded(1);
        (Self(Backend::Absent(ServiceError::Unsupported)), events)
    }

    pub fn capability(&self) -> Availability {
        match &self.0 {
            Backend::Native(service) => service.capability(),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(_) => Ok(()),
            Backend::Absent(error) => Err(error.clone()),
        }
    }

    pub fn refresh(&self) {
        if let Backend::Native(service) = &self.0 {
            service.refresh();
        }
    }

    pub fn badge(&self, count: usize) {
        match &self.0 {
            #[cfg(target_os = "macos")]
            Backend::Native(service) => service.badge(count),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(simulated) => *simulated.badge.lock().unpoison() = count,
            _ => {
                let _ = count;
            }
        }
    }

    pub fn deliver(&self, id: &str, title: &str, body: &str) {
        match &self.0 {
            Backend::Native(service) => service.deliver(id, title, body),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(simulated) => simulated.shown().push(id.to_owned()),
            Backend::Absent(_) => {}
        }
    }

    pub fn inform(&self, id: &str, title: &str, body: &str) {
        match &self.0 {
            Backend::Native(service) => service.inform(id, title, body),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(simulated) => simulated.shown().push(id.to_owned()),
            Backend::Absent(_) => {}
        }
    }

    pub fn clear(&self, ids: &[String]) {
        match &self.0 {
            Backend::Native(service) => service.clear(ids),
            #[cfg(any(test, feature = "test-support"))]
            Backend::Simulated(simulated) => simulated.shown().retain(|id| !ids.contains(id)),
            Backend::Absent(_) => {}
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct SimulatedNotifications {
    shown: Arc<Mutex<Vec<String>>>,
    badge: Arc<Mutex<usize>>,
    events: Sender<Event>,
}

#[cfg(any(test, feature = "test-support"))]
impl SimulatedNotifications {
    pub fn start() -> (Notifications, Receiver<Event>, Self) {
        let (sender, events) = async_channel::bounded(32);
        let simulated = Self {
            shown: Arc::default(),
            badge: Arc::default(),
            events: sender,
        };
        (
            Notifications(Backend::Simulated(simulated.clone())),
            events,
            simulated,
        )
    }

    fn shown(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.shown.lock().unpoison()
    }

    pub fn visible(&self) -> Vec<String> {
        self.shown().clone()
    }

    pub fn badged(&self) -> usize {
        *self.badge.lock().unpoison()
    }

    pub fn open(&self, id: &str) {
        let _ = self.events.try_send(Event::Opened(id.to_owned()));
    }

    pub fn report(&self, capability: Availability) {
        let _ = self.events.try_send(Event::Capability(capability));
    }
}
