use std::time::Duration;

use muxy_app_core::settings::ServerEntry;
use muxy_app_core::{AppState, PaneId, ProjectId, ServerId, WindowBounds};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::SessionId;

use super::timers::TimerKey;
use super::window::Win;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Epoch {
    pub(crate) server: ServerId,
    pub(crate) generation: u64,
}

pub(crate) enum Msg {
    Start,
    Boot(Epoch, Box<Update>),
    Client(Epoch, ClientEvent),
    #[allow(dead_code, reason = "Server controls are wired by the server page")]
    Server(ServerCmd),
    #[allow(
        dead_code,
        reason = "Session picker actions are wired by the workspace"
    )]
    Session(Win, SessionCmd),
    Window(Win, WindowCmd),
    Timer(TimerKey),
    WorkerReady(Epoch, Result<(), String>),
    SendFailed(Epoch, Box<Work>),
    Stored(Box<AppState>, Then, Result<(), String>),
}

impl Msg {
    pub(crate) fn ingress(server: ServerId, generation: u64, update: Update) -> Self {
        let epoch = Epoch { server, generation };
        match update {
            Update::Event(event) => Self::Client(epoch, event),
            update => Self::Boot(epoch, Box::new(update)),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum WindowCmd {
    Activate(bool),
    Bounds(WindowBounds),
    Close,
}

pub(super) enum Effect {
    StartWorker(Epoch, ServerEntry),
    Send(Epoch, Box<Work>),
    Save(Box<AppState>, Then),
    Timer(TimerKey, Option<Duration>),
    Trace(Snapshot),
    RedrawShared,
}

pub(crate) enum Then {
    SaveOnly,
    Catalog(Epoch, muxy_app_core::LocalCatalog, Option<ServerId>),
    Changed,
    Mutation(Epoch),
    Cleanup(ServerId),
    Cleaned(ServerId),
}

pub(super) struct Snapshot {
    pub project: Option<ProjectId>,
    pub active: Option<PaneId>,
}

#[derive(PartialEq)]
pub(super) enum Changed {
    None,
    Focus,
}

#[allow(dead_code, reason = "Server controls are wired by the server page")]
#[derive(Clone, Copy)]
pub(crate) enum ServerCmd {
    Connect(ServerId),
    Stop(ServerId),
    Restart(ServerId),
    Remove(ServerId),
}

impl Epoch {
    pub(super) fn send(self, work: Work) -> Effect {
        Effect::Send(self, Box::new(work))
    }
}

#[allow(
    dead_code,
    reason = "Session picker actions are wired by the workspace"
)]
#[derive(Clone, Copy)]
pub(crate) enum SessionCmd {
    Open(ProjectId, SessionId),
    Refresh(ProjectId),
}
