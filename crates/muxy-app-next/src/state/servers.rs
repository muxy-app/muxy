use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use muxy_app_core::ServerId;
use muxy_client::SshTarget;
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{Feature, ServerInfo, SessionId, SessionInfo, SessionProgress};

use super::messages::ServerCmd;
use super::reconnect::Retry;
use super::{Catalog, Effect, Epoch, Quitting, S};

#[derive(Default, Eq, PartialEq)]
enum ConnectionState {
    Connecting,
    Ready,
    #[default]
    Disconnected,
}

#[derive(Default)]
pub(super) struct Server {
    pub generation: u64,
    connection: ConnectionState,
    pub worker_available: bool,
    pub info: Option<ServerInfo>,
    pub features: Vec<Feature>,
    pub error: Option<String>,
    pub stopping: bool,
    pub password_needed: bool,
    pub retry: Retry,
    pub restarting: Option<u64>,
    pub catalog: Catalog,
    pub sessions_revision: u64,
    pub last_channel: u32,
    pub references: Option<Vec<SessionId>>,
    pub shown: Option<BTreeSet<SessionId>>,
    pub names_asked: BTreeMap<SessionId, Option<String>>,
    pub discarding: HashSet<SessionId>,
    pub progress: HashMap<SessionId, SessionProgress>,
}

impl Server {
    pub(super) fn local() -> Self {
        Self {
            generation: 1,
            connection: ConnectionState::Connecting,
            worker_available: true,
            ..Self::default()
        }
    }

    pub(super) fn kept_catalog(&self) -> Option<String> {
        let file = self
            .info
            .as_ref()?
            .unreadable
            .iter()
            .find(|file| file.is_catalog())?;
        Some(file.kept_as.as_path().display().to_string())
    }

    pub(super) fn ready(&self) -> bool {
        self.connection == ConnectionState::Ready
    }

    pub(super) fn disconnected(&self) -> bool {
        self.connection == ConnectionState::Disconnected
    }

    pub(super) fn epoch(&self, server: ServerId) -> Epoch {
        Epoch {
            server,
            generation: self.generation,
        }
    }
}

impl S {
    pub(crate) fn epochs(&self) -> impl Iterator<Item = Epoch> {
        self.servers.iter().map(|(&id, s)| s.epoch(id))
    }

    pub(super) fn server(&mut self, epoch: Epoch) -> Option<&mut Server> {
        self.servers
            .get_mut(&epoch.server)
            .filter(|s| s.generation == epoch.generation)
    }

    pub(super) fn start_servers(&mut self, effects: &mut Vec<Effect>) {
        for entry in &self.settings.servers {
            let id = entry.id;
            if let Some(server) = self.servers.get_mut(&id) {
                if server.worker_available || id.is_local() {
                    continue;
                }
                let Some(next) = server.generation.checked_add(1) else {
                    continue;
                };
                server.generation = next;
            }
            let server = self.servers.entry(id).or_default();
            server.password_needed = entry.password_login;
            effects.push(Effect::StartWorker(server.epoch(id), entry.clone()));
        }
    }

    pub(super) fn background_connection(&self, id: ServerId) -> Option<Work> {
        if let Some(command) = &self.settings.server(id)?.ssh_command {
            let ssh = SshTarget::custom_command(command).ok()?.as_plain_ssh()?;
            return Some(Work::ConnectWithSsh(Box::new(ssh)));
        }
        Some(Work::Connect)
    }

    pub(super) fn worker_ready(
        &mut self,
        epoch: Epoch,
        result: Result<(), String>,
        effects: &mut Vec<Effect>,
    ) {
        let Some(server) = self.server(epoch) else {
            return;
        };
        if let Err(error) = result {
            server.error = Some(error);
            return;
        }
        server.worker_available = true;
        if let Some(work) = self.background_connection(epoch.server) {
            self.connect(epoch.server, work, effects);
        }
    }

    pub(super) fn connect(&mut self, id: ServerId, work: Work, effects: &mut Vec<Effect>) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        if self.quitting != Quitting::Idle
            || (!id.is_local() && cfg!(windows))
            || !server.disconnected()
            || server.stopping
            || server.password_needed
            || !server.worker_available
        {
            return;
        }
        let Some(generation) = server.generation.checked_add(1) else {
            return;
        };
        server.cancel_retry(id, effects);
        server.retry.held = false;
        server.generation = generation;
        server.connection = ConnectionState::Connecting;
        server.restarting = None;
        server.discarding.clear();
        server.catalog.cancelling.clear();
        server.catalog.cleanup_failure = None;
        effects.push(server.epoch(id).send(work));
        self.forget_requests(id);
        effects.push(Effect::RedrawShared);
    }

    pub(super) fn server_command(&mut self, cmd: ServerCmd, effects: &mut Vec<Effect>) {
        use ServerCmd::{Connect, Remove, Restart, Stop};
        match cmd {
            Connect(id) => self.connect(id, Work::Connect, effects),
            Stop(id) | Restart(id) => {
                if let Some(server) = self.servers.get_mut(&id)
                    && server.ready()
                    && !server.stopping
                    && self.quitting == Quitting::Idle
                {
                    server.stopping = true;
                    effects.push(server.epoch(id).send(Work::StopServer {
                        restart: matches!(cmd, Restart(_)),
                    }));
                }
            }
            Remove(id) if !id.is_local() => {
                self.disconnect(id, effects);
                if let Some(server) = self.servers.remove(&id) {
                    effects.push(server.epoch(id).send(Work::Stop));
                    self.settings.servers.retain(|entry| entry.id != id);
                    self.sync_visible(effects);
                }
            }
            Remove(_) => {}
        }
    }

    pub(super) fn connected(
        &mut self,
        epoch: Epoch,
        sessions: Vec<SessionInfo>,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        server.connection = ConnectionState::Ready;
        server.cancel_retry(id, effects);
        server.retry = Retry::default();
        server.references = None;
        server.sessions_revision = 0;
        server.last_channel = 0;
        server.names_asked.clear();
        server.catalog.replaying = false;
        server.catalog.pending = false;
        server.catalog.identified = false;
        server.catalog.restore = Some(sessions);
        let failure = server.error.take();
        self.forget_listings(id);
        if id.is_local() || self.problems.error == failure {
            self.problems.error = None;
        }
        if let Some(message) = self.unreadable_message(id) {
            self.server_problem(id, message, effects);
        }
        if id.is_local() {
            self.discard_pending(id, effects);
        } else {
            self.sync_references(effects);
        }
        self.refresh_catalog(epoch, effects);
    }

    pub(super) fn unreadable_message(&self, id: ServerId) -> Option<String> {
        let kept: Vec<_> = self
            .servers
            .get(&id)?
            .info
            .as_ref()?
            .unreadable
            .iter()
            .filter(|file| !id.is_local() || !file.is_catalog())
            .map(|file| file.kept_as.as_path().display().to_string())
            .collect();
        (!kept.is_empty()).then(|| self.server_message(id, &tr!("The server couldn't read saved data and started without it. Kept for recovery: %@", kept.join(", "))))
    }

    pub(super) fn retire(&mut self, id: ServerId, effects: &mut Vec<Effect>) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let Some(generation) = server.generation.checked_add(1) else {
            return;
        };
        server.generation = generation;
        server.retry.held = true;
        server.stopping = false;
        effects.push(server.epoch(id).send(Work::Disconnect));
        self.disconnect(id, effects);
    }

    pub(super) fn forget_listings(&mut self, id: ServerId) {
        self.existing_sessions
            .retain(|&project, _| self.state.project_server(project) != Some(id));
    }

    fn forget_requests(&mut self, id: ServerId) {
        self.pending.retain(|_, pending| pending.owner.server != id);
        self.close_request.take_if(|request| {
            if request.ending.iter().any(|&(_, owner, _)| owner == id) {
                request.check = None;
                request.dialog.is_none()
            } else {
                false
            }
        });
    }

    pub(super) fn disconnect(&mut self, id: ServerId, effects: &mut Vec<Effect>) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        server.cancel_retry(id, effects);
        let identifying = id.is_local() && !server.disconnected() && !server.catalog.identified;
        server.connection = ConnectionState::Disconnected;
        server.discarding.clear();
        for value in server.progress.values_mut() {
            value.progress = None;
        }
        server.catalog = Catalog::default();
        server.references = None;
        server.sessions_revision = 0;
        server.info = None;
        server.features.clear();
        for (&pane, runtime) in &mut self.pane_runtime {
            if self.state.pane_server(pane) == Some(id) {
                runtime.completed = false;
                runtime.freeze();
            }
        }
        self.state.forget_remote_statuses(id);
        self.forget_requests(id);
        self.flushing.remove(&id);
        self.forget_listings(id);
        if identifying {
            self.refresh_unidentified(effects);
        }
        effects.push(Effect::RedrawShared);
    }

    pub(super) fn server_problem(
        &mut self,
        id: ServerId,
        message: String,
        effects: &mut Vec<Effect>,
    ) {
        if id.is_local() {
            self.fail(message, effects);
        } else if let Some(server) = self.servers.get_mut(&id) {
            server.error = Some(message);
            effects.push(Effect::RedrawShared);
        }
    }

    pub(super) fn server_message(&self, id: ServerId, message: &str) -> String {
        self.settings.server(id).map_or_else(
            || message.to_owned(),
            |entry| format!("{}: {message}", entry.name),
        )
    }
}
