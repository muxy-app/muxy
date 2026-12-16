use std::time::Duration;

use muxy_app_core::settings::ServerEntry;
use muxy_app_core::{AppState, PaneId, ProjectId, ServerId, WindowBounds};
use muxy_client::{ClientEvent, SshTarget};
use muxy_desktop_core::boot::{Update, Work};

use super::timers::TimerKey;
use super::window::Win;
use super::{Catalog, ConnectionState, Quitting, S};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Epoch {
    pub(crate) server: ServerId,
    pub(crate) generation: u64,
}

pub(crate) enum Msg {
    Start,
    Boot(Epoch, Box<Update>),
    Client(Epoch, ClientEvent),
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
    Catalog(Epoch),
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

fn background_connection(entry: &ServerEntry) -> Option<Work> {
    if cfg!(windows) || entry.password_login {
        return None;
    }
    if let Some(command) = &entry.ssh_command {
        let ssh = SshTarget::custom_command(command).ok()?.as_plain_ssh()?;
        return Some(Work::ConnectWithSsh(Box::new(ssh)));
    }
    Some(Work::Connect)
}

impl S {
    pub(super) fn worker_ready(
        &mut self,
        epoch: Epoch,
        result: Result<(), String>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(server) = self
            .servers
            .get_mut(&epoch.server)
            .filter(|s| s.generation == epoch.generation)
        else {
            return;
        };
        if let Err(error) = result {
            server.error = Some(error);
            return;
        }
        server.worker_available = true;
        if self.quitting == Quitting::Idle
            && let Some(work) = self
                .settings
                .server(epoch.server)
                .and_then(background_connection)
            && let Some(generation) = server.generation.checked_add(1)
        {
            server.connection = ConnectionState::Connecting;
            server.generation = generation;
            let owner = Epoch {
                generation,
                ..epoch
            };
            effects.push(Effect::Send(owner, Box::new(work)));
        }
    }

    pub(super) fn receive(&mut self, epoch: Epoch, update: Update, effects: &mut Vec<Effect>) {
        let Some(server) = self.server(epoch) else {
            return;
        };
        match update {
            Update::ServerInfo(info, features) => {
                server.info = Some(info);
                server.features = features;
            }
            Update::Connected(sessions) => {
                server.connection = ConnectionState::Ready;
                server.error = None;
                server.references = None;
                server.sessions_revision = 0;
                server.last_channel = 0;
                server.catalog.pending = false;
                server.catalog.identified = false;
                server.catalog.restore = Some(sessions);
                self.forget_listings(epoch.server);
                if epoch.server.is_local() {
                    self.problems.error = None;
                    self.refresh_catalog(epoch, effects);
                }
            }
            Update::ConnectFailed(error, _) => self.disconnect(epoch, Some(error), effects),
            Update::Catalog(result)
                if epoch.server.is_local() && server.connection == ConnectionState::Ready =>
            {
                self.catalog(epoch, result, effects);
            }
            Update::Error(error) => self.fail(error, effects),
            _ => {}
        }
    }

    pub(super) fn receive_event(
        &mut self,
        epoch: Epoch,
        event: &ClientEvent,
        effects: &mut Vec<Effect>,
    ) {
        let Some(server) = self.server(epoch) else {
            return;
        };
        match event {
            ClientEvent::CatalogChanged { revision } => {
                server.catalog.dirty = server.catalog.dirty.max(*revision);
                self.refresh_catalog(epoch, effects);
            }
            ClientEvent::Disconnected => self.disconnect(epoch, None, effects),
            _ => {}
        }
    }

    pub(super) fn disconnect(
        &mut self,
        epoch: Epoch,
        error: Option<String>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(server) = self.server(epoch) else {
            return;
        };
        server.connection = ConnectionState::Disconnected;
        server.catalog = Catalog::default();
        server.references = None;
        server.sessions_revision = 0;
        server.info = None;
        server.features.clear();
        server.error.clone_from(&error);
        self.pending
            .retain(|_, pending| pending.owner.server != epoch.server);
        self.flushing.remove(&epoch.server);
        self.forget_listings(epoch.server);
        self.close_request.take_if(|request| {
            if request.ending.iter().any(|&(_, id, _)| id == epoch.server) {
                request.check = None;
                request.dialog.is_none()
            } else {
                false
            }
        });
        if epoch.server.is_local()
            && let Some(message) = error
        {
            self.fail(message, effects);
        }
    }

    fn forget_listings(&mut self, server: ServerId) {
        self.existing_sessions
            .retain(|&id, _| self.state.project_server(id) != Some(server));
    }
}
