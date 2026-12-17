use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use muxy_app_core::ServerId;
use muxy_client::SshTarget;
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{Feature, ServerInfo, SessionId, SessionInfo, SessionProgress};

use super::messages::ServerCmd;
use super::reconnect::Retry;
use super::{Catalog, Effect, Effects, Epoch, Quitting, S};

#[derive(Default, Eq, PartialEq)]
enum ConnectionState {
    Connecting,
    Ready,
    #[default]
    Disconnected,
}

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent worker, credentials, stop and install state"
)]
pub(super) struct Server {
    pub generation: u64,
    connection: ConnectionState,
    pub worker_available: bool,
    pub info: Option<ServerInfo>,
    pub features: Vec<Feature>,
    pub error: Option<String>,
    pub stopping: bool,
    pub password_needed: bool,
    pub failure: Option<muxy_client::RemoteReason>,
    pub outdated: Option<muxy_desktop_core::remote_servers::Outdated>,
    pub restarted_for: Option<String>,
    pub installing: bool,

    pub retry: Retry,
    pub restarting: Option<u64>,
    pub catalog: Catalog,
    pub sessions_revision: u64,
    pub last_channel: u32,
    pub references: Option<Vec<SessionId>>,
    pub shown: Option<BTreeSet<SessionId>>,
    pub names_asked: BTreeMap<SessionId, Option<String>>,
    pub moving: HashMap<SessionId, (muxy_app_core::ProjectId, bool)>,
    pub discarding: HashSet<SessionId>,
    pub activity: super::activity::Activity,
    pub agents: HashSet<SessionId>,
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
        let info = self.info.as_ref()?;
        let file = info.unreadable.iter().find(|f| f.is_catalog())?;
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

    pub(super) fn start_servers(&mut self, out: &mut Effects) {
        if !self
            .capabilities
            .supports(muxy_core::capability::Feature::SshRemotes)
        {
            return;
        }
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
            out.push(Effect::StartWorker(server.epoch(id), entry.clone()));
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
        result: Result<bool, String>,
        out: &mut Effects,
    ) {
        let Some(server) = self.server(epoch) else {
            return;
        };
        if let Err(error) = result {
            server.error = Some(error);
            return;
        }
        server.password_needed &= result != Ok(true);
        server.worker_available = true;
        if !server.retry.held
            && let Some(work) = self.background_connection(epoch.server)
        {
            self.connect(epoch.server, work, out);
        }
    }

    pub(super) fn connect(&mut self, id: ServerId, work: Work, out: &mut Effects) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        if self.quitting != Quitting::Idle
            || (!id.is_local()
                && !self
                    .capabilities
                    .supports(muxy_core::capability::Feature::SshRemotes))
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
        server.cancel_retry(id, out);
        server.retry.held = false;
        server.generation = generation;
        server.connection = ConnectionState::Connecting;

        server.failure = None;
        server.error = None;
        server.restarting = None;
        server.moving.clear();
        server.discarding.clear();
        server.catalog.cancelling.clear();
        server.catalog.cleanup_failure = None;
        out.push(server.epoch(id).send(work));
        self.forget_requests(id);
        out.push(Effect::RedrawShared);
    }

    pub(super) fn server_command(&mut self, cmd: ServerCmd, out: &mut Effects) {
        use ServerCmd::{Connect, Disconnect, Reconnect, Remove, Restart, Stop};
        match cmd {
            Disconnect(id) if self.can_disconnect(id) => {
                self.cancel_remote(id);
                self.retire(id, out);
            }
            Connect(id) | Reconnect(id) => {
                if matches!(cmd, Reconnect(_)) && self.can_disconnect(id) {
                    self.retire(id, out);
                }
                if let Some(server) = self
                    .servers
                    .get(&id)
                    .filter(|s| s.password_needed && s.disconnected())
                {
                    self.ask(
                        super::Win::Main,
                        super::projects::Prompt::Password(server.epoch(id)),
                    );
                } else {
                    self.connect(id, Work::Connect, out);
                }
            }
            Stop(id) | Restart(id) => {
                if let Some(server) = self.servers.get_mut(&id)
                    && server.ready()
                    && !(matches!(cmd, Restart(_))
                        && self.settings.server(id).is_some_and(|e| e.paired.is_some()))
                    && !server.stopping
                    && (!id.is_local() || self.local_settings.busy.is_none())
                    && self.quitting == Quitting::Idle
                {
                    server.stopping = true;
                    out.push(server.epoch(id).send(Work::StopServer {
                        restart: matches!(cmd, Restart(_)),
                    }));
                }
            }
            Remove(id) if !id.is_local() => {
                self.disconnect(id, out);
                if let Some(server) = self.servers.remove(&id) {
                    out.push(server.epoch(id).send(Work::Stop));
                    self.settings.servers.retain(|entry| entry.id != id);
                    self.sync_visible(out);
                }
            }
            Remove(_) | Disconnect(_) => {}
        }
    }

    pub(super) fn send_colors(&self, dark: bool, out: &mut Effects) {
        let colors = crate::terminal::server_colors(self, dark);
        if let Some(session) = self
            .state
            .quick_terminal()
            .and_then(muxy_app_core::Pane::session)
            && let Some(server) = self.servers.get(&ServerId::local()).filter(|v| v.ready())
        {
            out.push(server.epoch(ServerId::local()).send(Work::SessionColors(
                session,
                Some(crate::terminal::window_colors(
                    self,
                    dark,
                    super::Win::Quick,
                )),
            )));
        }
        for (&id, server) in &self.servers {
            if server.ready() {
                out.push(server.epoch(id).send(Work::Colors(colors.clone())));
            }
        }
    }

    pub(super) fn connected(
        &mut self,
        epoch: Epoch,
        sessions: Vec<SessionInfo>,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        server.connection = ConnectionState::Ready;
        server.failure = None;
        server.cancel_retry(id, out);
        server.retry = Retry::default();
        server.references = None;
        server.sessions_revision = 0;
        server.last_channel = 0;
        server.names_asked.clear();
        server.catalog.scans.clear();
        server.catalog.replaying = false;
        server.catalog.pending = false;
        server.catalog.identified = false;
        server.catalog.restore = Some(sessions);
        server.agents.clear();
        let failure = server.error.take();
        server.activity = super::activity::Activity::default();
        server.read_activity(id, out);
        if id.is_local() {
            self.read_phone(out);
        } else {
            self.check_remote(epoch, out);
        }
        if id.is_local() && self.state.settings_tab().is_some() {
            self.preference("server", String::new(), out);
        }
        if let Some(dark) = self.system_dark {
            out.push(epoch.send(Work::Colors(crate::terminal::server_colors(self, dark))));
        }
        self.forget_listings(id);
        self.refresh_switchers();
        self.sync_status(out);
        if id.is_local() || self.problems.error == failure {
            self.problems.set_error(None);
        }
        if let Some(message) = self.unreadable_message(id) {
            self.server_problem(id, message, out);
        }
        self.sync_references(out);
        self.discard_pending(id, out);
        self.refresh_catalog(epoch, out);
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

    pub(super) fn retire(&mut self, id: ServerId, out: &mut Effects) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let Some(generation) = server.generation.checked_add(1) else {
            return;
        };
        server.generation = generation;
        server.error = None;
        server.failure = None;
        server.retry.held = true;
        server.stopping = false;
        out.push(server.epoch(id).send(Work::Disconnect));
        self.disconnect(id, out);
    }

    pub(super) fn forget_listings(&mut self, id: ServerId) {
        self.existing_sessions
            .retain(|&project, _| self.state.project_server(project) != Some(id));
    }

    fn forget_requests(&mut self, id: ServerId) {
        self.pending.retain(|_, pending| pending.owner.server != id);
        self.close_request
            .take_if(|r| r.dialog.is_none() && r.ending.iter().any(|&(_, owner, _)| owner == id));
    }

    pub(super) fn disconnect(&mut self, id: ServerId, out: &mut Effects) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        server.cancel_retry(id, out);
        let identifying = id.is_local() && !server.disconnected() && !server.catalog.identified;
        if id.is_local() {
            self.local_settings = super::preferences::Local::default();
            self.phone.disconnected();
            self.updates.replacing = false;
        }
        server.connection = ConnectionState::Disconnected;
        server.discarding.clear();
        server.activity = super::activity::Activity::default();
        server.agents.clear();
        for value in server.progress.values_mut() {
            value.progress = None;
        }
        server.references = None;
        server.sessions_revision = 0;
        server.info = None;
        server.outdated = None;
        server.installing = false;
        server.features.clear();
        for (&pane, runtime) in &mut self.pane_runtime {
            if self.state.pane_server(pane) == Some(id) {
                runtime.completed = false;
                runtime.freeze();
                runtime.exit = None;
            }
        }
        self.pending_git.retain(|_, p| p.0.server != id);
        self.select_child.take_if(|v| v.0.server == id);
        for ui in self.windows.values_mut() {
            ui.prompts
                .retain(|(_, p)| !matches!(p, super::projects::Prompt::Git(q) if q.0.server==id));
        }
        self.forget_link(id);
        self.state.forget_remote_statuses(id);
        self.forget_requests(id);
        self.forget_listings(id);
        self.refresh_switchers();
        if !self.server_shown(id)
            && self
                .state
                .current_project()
                .is_some_and(|p| p.server_id == id)
        {
            self.sync_visible(out);
        }
        if identifying {
            self.refresh_unidentified(out);
        }
        out.push(Effect::RedrawShared);
    }

    pub(super) fn server_problem(&mut self, id: ServerId, message: String, out: &mut Effects) {
        if id.is_local() {
            self.fail(message, out);
        } else if let Some(server) = self.servers.get_mut(&id) {
            server.error = Some(message);
            out.push(Effect::RedrawShared);
        }
    }

    pub(super) fn server_message(&self, id: ServerId, message: &str) -> String {
        self.settings.server(id).map_or_else(
            || message.to_owned(),
            |entry| format!("{}: {message}", entry.name),
        )
    }
}
