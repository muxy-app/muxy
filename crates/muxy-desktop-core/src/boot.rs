use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use muxy_app_core::terminal::{HistoryRequest, SearchRequest};
use muxy_app_core::{AppState, PaneId, ServerId, store};
use muxy_client::forward::Forwards;
use muxy_client::{Attachment, Client, ClientError, ClientEvent, RemoteEndpoint, SshTarget, Start};
use muxy_core::sync::Unpoison;
use muxy_core::tr;
use muxy_core::worker::WorkerPool;
use muxy_protocol::{
    ChannelId, ErrorCode, ForegroundProcess, HistoryPage, MouseEvent, SavedScreen, SearchPage,
    SearchSource, SessionId, SessionInfo, Size, TerminalColors,
};

use crate::server::{ServerUpdate, UpdateMode, prepare_update};

pub type Worker = Sender<(u64, Work)>;
type Updates = async_channel::Receiver<(ServerId, u64, Update)>;

#[derive(Debug)]
pub struct Boot {
    pub import_message: Option<String>,
    pub stopped_in_background: bool,
    pub show_onboarding: bool,
    pub fresh: bool,
    pub composer: muxy_app_core::composer::ComposerStore,
    pub state: AppState,
    pub state_path: PathBuf,
    pub settings: muxy_app_core::settings::Settings,
    pub terminal: muxy_app_core::settings::TerminalSettings,
    pub work: Worker,
    pub workers: Workers,
    pub updates: Updates,
}

impl Boot {
    pub fn load() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let state_path = store::default_path()?;
        crate::diagnostics::init(
            state_path
                .parent()
                .unwrap_or_else(|| std::path::Path::new(".")),
        );
        let profile = state_path.parent().ok_or("Missing profile directory")?;
        let migration = crate::backup::migrate_installed(profile).unwrap_or_else(|error| {
            Some(
                tr!(
                    "Muxy 1.x was not imported. Try again from Settings → Backup & Restore. %@",
                    error.to_string()
                )
                .to_string(),
            )
        });
        let import_message = crate::backup::apply_pending(profile)?.or(migration);
        reset_close_shortcuts_once(profile);
        let fresh = is_fresh_profile(&state_path);
        let state = store::load(&state_path)?;
        let settings =
            muxy_app_core::settings::Settings::load(&state_path.with_file_name("settings.toml"))?;
        let terminal = muxy_app_core::settings::TerminalSettings::load_native(
            &state_path.with_file_name("terminal.toml"),
        )?;
        settings.validate_command_shortcuts(&terminal)?;
        let (sender, updates) = async_channel::unbounded();
        let workers = Workers::new(sender);
        let work = workers.start(
            ServerId::local(),
            Target::Local(state_path.with_file_name("server.sock")),
            workers.forwards(ServerId::local()),
        )?;
        work.send((1, Work::Connect))?;
        #[cfg(target_os = "macos")]
        let stopped_in_background = muxy_client::local::host::take_background_stop(profile);
        #[cfg(not(target_os = "macos"))]
        let stopped_in_background = false;
        Ok(Self {
            import_message,
            stopped_in_background,
            show_onboarding: !settings.appearance.onboarding_completed,
            fresh,
            composer: muxy_app_core::composer::ComposerStore::load_from(
                state_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new(".")),
            ),
            state,
            state_path,
            settings,
            terminal,
            work,
            workers,
            updates,
        })
    }
}

const CLOSE_SHORTCUTS_CHECKED: &str = "close-shortcuts-checked";

fn is_fresh_profile(state_path: &std::path::Path) -> bool {
    !state_path.exists() && !state_path.with_file_name("state.json").exists()
}

fn reset_close_shortcuts_once(profile: &std::path::Path) {
    let checked = profile.join(CLOSE_SHORTCUTS_CHECKED);
    if checked.exists() {
        return;
    }
    let settings = profile.join("settings.toml");
    if muxy_app_core::settings::Keymap::reset_swapped_close_shortcuts(&settings).is_ok() {
        let _ = std::fs::write(checked, b"");
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Local(PathBuf),
    Ssh(SshTarget),
    Paired {
        endpoint: RemoteEndpoint,
        credential: muxy_protocol::DeviceCredential,
    },
}

type SshConnector = Arc<dyn Fn(&SshTarget, Start) -> Result<Client, ClientError> + Send + Sync>;

impl Target {
    fn connect(&self, start: Start, ssh: &SshConnector) -> Result<Client, ClientError> {
        match self {
            Self::Local(socket) => Client::connect(socket),
            Self::Ssh(host) => ssh(host, start),
            Self::Paired {
                endpoint,
                credential,
                ..
            } => Client::connect_remote(endpoint, *credential),
        }
    }

    fn socket(&self) -> Result<&std::path::Path, ClientError> {
        match self {
            Self::Local(socket) => Ok(socket),
            Self::Ssh(_) | Self::Paired { .. } => Err(std::io::Error::other(
                tr!("Updates apply only to this computer's server").to_string(),
            )
            .into()),
        }
    }
}

pub type Probe = Arc<dyn Fn(&SshTarget) -> Result<String, ProbeFailure> + Send + Sync>;

#[derive(Debug)]
pub enum ProbeFailure {
    NotInstalled(String),
    Other(String),
}

impl From<String> for ProbeFailure {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl From<&str> for ProbeFailure {
    fn from(message: &str) -> Self {
        Self::Other(message.into())
    }
}

pub type Run =
    Arc<dyn Fn(&SshTarget, &str, Option<&std::path::Path>) -> Result<String, String> + Send + Sync>;

type ForwardsChanged = Arc<dyn Fn(ServerId) + Send + Sync>;

pub struct Workers {
    start: Box<dyn Fn(ServerId, Target, Arc<Forwards>) -> std::io::Result<Worker>>,
    forwards_changed: ForwardsChanged,
    probe: Probe,
    run: Run,
}

impl Workers {
    fn new(updates: async_channel::Sender<(ServerId, u64, Update)>) -> Self {
        let notifications = updates.clone();
        Self {
            start: Box::new(move |server, target, forwards| {
                worker(server, target, forwards, updates.clone())
            }),
            forwards_changed: Arc::new(move |server| {
                let _ = notifications.try_send((server, 0, Update::ForwardsChanged));
            }),
            probe: Arc::new(probe),
            run: Arc::new(run),
        }
    }

    #[cfg(feature = "test-support")]
    pub fn with(start: impl Fn(ServerId, Target) -> std::io::Result<Worker> + 'static) -> Self {
        Self {
            start: Box::new(move |server, target, _| start(server, target)),
            forwards_changed: Arc::new(|_| {}),
            probe: Arc::new(|_| Err("SSH is unavailable in tests".into())),
            run: Arc::new(|_, _, _| Err("SSH is unavailable in tests".into())),
        }
    }

    #[cfg(all(feature = "test-support", unix))]
    #[must_use]
    pub fn with_probe(
        self,
        probe: impl Fn(&SshTarget) -> Result<String, ProbeFailure> + Send + Sync + 'static,
    ) -> Self {
        Self {
            probe: Arc::new(probe),
            ..self
        }
    }

    #[cfg(all(feature = "test-support", unix))]
    #[must_use]
    pub fn with_run(
        self,
        run: impl Fn(&SshTarget, &str, Option<&std::path::Path>) -> Result<String, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            run: Arc::new(run),
            ..self
        }
    }

    pub fn start(
        &self,
        server: ServerId,
        target: Target,
        forwards: Arc<Forwards>,
    ) -> std::io::Result<Worker> {
        (self.start)(server, target, forwards)
    }

    #[must_use]
    pub fn forwards(&self, server: ServerId) -> Arc<Forwards> {
        let changed = Arc::clone(&self.forwards_changed);
        Arc::new(Forwards::new(move || changed(server)))
    }

    pub fn probe(&self) -> Probe {
        self.probe.clone()
    }

    pub fn run(&self) -> Run {
        self.run.clone()
    }
}

fn run(
    host: &SshTarget,
    remote: &str,
    archive: Option<&std::path::Path>,
) -> Result<String, String> {
    let input = match archive {
        Some(path) => std::fs::File::open(path)
            .map(std::process::Stdio::from)
            .map_err(|error| {
                tr!(
                    "Cannot read the development build at %@: %@. Run scripts/build-linux-dev.sh in this checkout, then retry installation.",
                    path.display().to_string(),
                    error.to_string()
                )
                .to_string()
            })?,
        None => std::process::Stdio::null(),
    };
    let output = host
        .command(remote)
        .and_then(|mut command| command.stdin(input).output())
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let last = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(str::to_owned)
    };
    Err(last(&output.stderr)
        .or_else(|| last(&output.stdout))
        .unwrap_or_else(|| {
            tr!(
                "%@ exited with %@",
                host.to_string(),
                output.status.to_string()
            )
            .to_string()
        }))
}

fn probe(host: &SshTarget) -> Result<String, ProbeFailure> {
    let client = Client::connect_ssh(host, Start::IfNeeded).map_err(|error| {
        let message = explain(&Target::Ssh(host.clone()), &error);
        match error {
            ClientError::Remote {
                reason: muxy_client::RemoteReason::NotInstalled,
                ..
            } => ProbeFailure::NotInstalled(message),
            _ => ProbeFailure::Other(message),
        }
    })?;
    let version = client.server_info().build.version.clone();
    client.disconnect();
    Ok(version)
}

impl std::fmt::Debug for Workers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Workers").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CloseCheckId(u64);

impl Default for CloseCheckId {
    fn default() -> Self {
        Self::new()
    }
}

impl CloseCheckId {
    pub fn new() -> Self {
        Self(attach_tag())
    }

    fn tag(self) -> u64 {
        self.0
    }
}

pub fn attach_tag() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug)]
pub enum Work {
    ExtensionClient(async_channel::Sender<Option<Client>>),
    ExtensionConnection(async_channel::Sender<Result<Client, String>>),
    WriteInput {
        channel: ChannelId,
        bytes: Vec<u8>,
        completion: async_channel::Sender<Result<(), String>>,
    },
    ReadActivity,
    AcknowledgeActivity(Vec<u64>),
    ClaimActivity(Vec<u64>),
    Git(muxy_protocol::GitRequest),
    ProjectSessions {
        project: muxy_protocol::ProjectId,
    },
    LocateSession(SessionId),
    ProjectLayouts {
        project: muxy_protocol::ProjectId,
        request: u64,
    },
    LoadProjectLayout {
        project: muxy_protocol::ProjectId,
        request: u64,
        layout: muxy_app_core::project_layouts::Descriptor,
    },
    ReadCatalog,
    ReadRestoreSessions,
    CancelCreation(muxy_protocol::OperationId),
    MutateProject(muxy_protocol::ProjectIntent),
    HideWorktree {
        project: muxy_protocol::ProjectId,
        hidden: bool,
    },
    Search {
        pane: PaneId,
        source: SearchSource,
        request: SearchRequest,
    },
    Connect,
    ConnectWithSsh(Box<SshTarget>),
    Disconnect,
    ReconnectAfterUpdate(u64),
    Connected(Box<Result<(Client, Vec<SessionInfo>), ClientError>>),
    ReadServerSettings,
    WriteServerSettings(muxy_protocol::ServerSettingsDoc),
    ReadRemoteAccess,
    WriteRemoteAccess(muxy_protocol::RemoteAccessSettings),
    StartPairing,
    CancelPairing,
    RevokeDevice(muxy_protocol::DeviceId),
    SetPushNotifications(bool),
    ResetPush(muxy_protocol::DeviceId),
    StopServer {
        restart: bool,
    },
    PrepareUpdate {
        update: crate::updater::PreparedUpdate,
        mode: UpdateMode,
        server: muxy_protocol::ServerInfo,
    },
    CheckServerUpdate {
        replace: bool,
    },
    RestartIfIdle,
    Attach {
        tag: u64,
        pane: PaneId,
        project: muxy_protocol::ProjectId,
        session: Option<SessionId>,
        directory: PathBuf,
        size: Size,
        environment: BTreeMap<String, String>,
        colors: Option<TerminalColors>,
        resume_from: Option<SessionId>,
    },
    References(Vec<SessionId>),
    WorktreeTabs {
        app: muxy_protocol::OperationId,
        worktrees: Vec<muxy_protocol::ProjectId>,
    },
    Discard(SessionId, muxy_protocol::OperationId),
    MoveSession(SessionId, muxy_protocol::ProjectId),
    CheckClose {
        check: CloseCheckId,
        session: SessionId,
        size: Size,
    },
    ReadSaved {
        pane: PaneId,
        session: SessionId,
    },
    ReadEndReason {
        pane: PaneId,
        session: SessionId,
    },
    History {
        pane: PaneId,
        session: SessionId,
        channel: Option<ChannelId>,
        request: HistoryRequest,
    },
    ImageFrames {
        pane: PaneId,
        channel: ChannelId,
        image: u32,
        keys: Vec<u64>,
    },
    EndAll(Vec<SessionId>),
    Flush,
    Completed(Box<Option<Update>>),
    AsyncCompleted(Box<Update>),
    Detach(ChannelId),
    Resize(ChannelId, Size),
    Resized(ChannelId, Result<(), ClientError>),
    Colors(TerminalColors),
    SessionColors(SessionId, Option<TerminalColors>),
    SessionName {
        session: SessionId,
        name: Option<String>,
        replacing: Option<String>,
    },
    Input(ChannelId, Vec<u8>),
    TerminalInput(ChannelId, muxy_protocol::TerminalInput),
    ClearScreen(ChannelId),
    Mouse(ChannelId, MouseEvent),
    CellSize(ChannelId, muxy_protocol::CellSize),
    Ack(ChannelId, u64),
    Event(ClientEvent),
    Stop,
}

impl Work {
    pub fn name(&self) -> &'static str {
        match self {
            Self::ExtensionClient(..) => "ExtensionClient",
            Self::ExtensionConnection(..) => "ExtensionConnection",
            Self::WriteInput { .. } => "WriteInput",
            Self::ReadActivity => "ReadActivity",
            Self::AcknowledgeActivity(..) => "AcknowledgeActivity",
            Self::ClaimActivity(..) => "ClaimActivity",
            Self::Git(..) => "Git",
            Self::ProjectSessions { .. } => "ProjectSessions",
            Self::LocateSession(..) => "LocateSession",
            Self::ProjectLayouts { .. } => "ProjectLayouts",
            Self::LoadProjectLayout { .. } => "LoadProjectLayout",
            Self::ReadCatalog => "ReadCatalog",
            Self::ReadRestoreSessions => "ReadRestoreSessions",
            Self::CancelCreation(..) => "CancelCreation",
            Self::MutateProject(..) => "MutateProject",
            Self::HideWorktree { .. } => "HideWorktree",
            Self::Search { .. } => "Search",
            Self::Connect => "Connect",
            Self::ConnectWithSsh(..) => "ConnectWithSsh",
            Self::Disconnect => "Disconnect",
            Self::ReconnectAfterUpdate(..) => "ReconnectAfterUpdate",
            Self::Connected(..) => "Connected",
            Self::ReadServerSettings => "ReadServerSettings",
            Self::WriteServerSettings(..) => "WriteServerSettings",
            Self::ReadRemoteAccess => "ReadRemoteAccess",
            Self::WriteRemoteAccess(..) => "WriteRemoteAccess",
            Self::StartPairing => "StartPairing",
            Self::CancelPairing => "CancelPairing",
            Self::RevokeDevice(..) => "RevokeDevice",
            Self::SetPushNotifications(..) => "SetPushNotifications",
            Self::ResetPush(..) => "ResetPush",
            Self::StopServer { .. } => "StopServer",
            Self::PrepareUpdate { .. } => "PrepareUpdate",
            Self::CheckServerUpdate { .. } => "CheckServerUpdate",
            Self::RestartIfIdle => "RestartIfIdle",
            Self::Attach { .. } => "Attach",
            Self::References(..) => "References",
            Self::WorktreeTabs { .. } => "WorktreeTabs",
            Self::Discard(..) => "Discard",
            Self::MoveSession(..) => "MoveSession",
            Self::CheckClose { .. } => "CheckClose",
            Self::ReadSaved { .. } => "ReadSaved",
            Self::ReadEndReason { .. } => "ReadEndReason",
            Self::History { .. } => "History",
            Self::ImageFrames { .. } => "ImageFrames",
            Self::EndAll(..) => "EndAll",
            Self::Flush => "Flush",
            Self::Completed(..) => "Completed",
            Self::AsyncCompleted(..) => "AsyncCompleted",
            Self::Detach(..) => "Detach",
            Self::Resize(..) => "Resize",
            Self::Resized(..) => "Resized",
            Self::Colors(..) => "Colors",
            Self::SessionColors(..) => "SessionColors",
            Self::SessionName { .. } => "SessionName",
            Self::Input(..) => "Input",
            Self::TerminalInput(..) => "TerminalInput",
            Self::ClearScreen(..) => "ClearScreen",
            Self::Mouse(..) => "Mouse",
            Self::CellSize(..) => "CellSize",
            Self::Ack(..) => "Ack",
            Self::Event(..) => "Event",
            Self::Stop => "Stop",
        }
    }
}

#[derive(Debug)]
pub enum Update {
    ForwardsChanged,
    Activity(Result<muxy_protocol::ActivitySnapshot, ClientError>),
    ActivityAcknowledged {
        ids: Vec<u64>,
        result: Result<(), ClientError>,
    },
    ActivityClaimed(Result<Vec<u64>, ClientError>),
    Git {
        request: muxy_protocol::GitRequest,
        result: Result<muxy_protocol::GitReply, ClientError>,
    },
    ProjectSessions {
        project: muxy_protocol::ProjectId,
        result: Result<muxy_protocol::ProjectSessions, ClientError>,
    },
    SessionLocated {
        session: SessionId,
        result: Result<Option<SessionInfo>, ClientError>,
    },
    CreationCancelled {
        operation: muxy_protocol::OperationId,
        result: Result<(), ClientError>,
    },
    ProjectLayouts {
        project: muxy_protocol::ProjectId,
        request: u64,
        result: Result<Vec<muxy_app_core::project_layouts::Descriptor>, String>,
    },
    ProjectLayout {
        project: muxy_protocol::ProjectId,
        request: u64,
        layout: muxy_app_core::project_layouts::Descriptor,
        result: Result<muxy_app_core::project_layouts::Config, String>,
    },
    Catalog(Result<muxy_protocol::CatalogPage, ClientError>),
    WorktreeTabsRejected(ClientError),
    RestoreSessions(Result<Vec<SessionInfo>, ClientError>),
    WorktreeHidden {
        project: muxy_protocol::ProjectId,
        hidden: bool,
        result: Result<u64, ClientError>,
    },
    ProjectMutated {
        operation: muxy_protocol::OperationId,
        result: Result<u64, ClientError>,
    },
    Search {
        pane: PaneId,
        request: SearchRequest,
        result: Result<SearchPage, ClientError>,
    },
    Connected(Vec<SessionInfo>),
    ServerSettings(Result<muxy_protocol::ServerSettingsDoc, ClientError>),
    RemoteAccess(Result<muxy_protocol::RemoteAccessState, ClientError>),
    Pairing(Result<muxy_protocol::PairingOffer, ClientError>),
    ServerStopped {
        restart: bool,
        result: Result<(), ClientError>,
    },
    PreparedForInstall(Result<Option<muxy_core::file_lock::FileLock>, ClientError>),
    ServerInfo(muxy_protocol::ServerInfo, Vec<muxy_protocol::Feature>),
    ServerChecked(Result<ServerUpdate, ClientError>),
    RestartedIfIdle(Result<bool, ClientError>),
    ConnectFailed(String, Option<muxy_client::RemoteReason>),
    Attached {
        pane: PaneId,
        session: SessionId,
        attachment: Attachment,
        created: bool,
    },
    AttachFailed {
        pane: PaneId,
        session: Option<SessionId>,
        created: bool,
        error: ClientError,
    },
    Saved {
        pane: PaneId,
        result: Result<SavedScreen, ClientError>,
    },
    EndReason {
        pane: PaneId,
        session: SessionId,
        result: Result<Option<muxy_protocol::ExitReason>, ClientError>,
    },
    ReferencesSynced(Result<(), ClientError>),
    SessionNamed {
        session: SessionId,
        name: Option<String>,
        result: Result<(), ClientError>,
    },
    SessionMoved {
        session: SessionId,
        result: Result<(), ClientError>,
    },
    Discarded {
        session: SessionId,
        result: Result<(), ClientError>,
    },
    CloseChecked {
        check: CloseCheckId,
        session: SessionId,
        result: Result<Option<ForegroundProcess>, ClientError>,
    },
    History {
        pane: PaneId,
        request: HistoryRequest,
        result: Result<HistoryPage, ClientError>,
    },
    ImageFrames {
        pane: PaneId,
        image: u32,
        keys: Vec<u64>,
        result: Result<Vec<muxy_protocol::ImageFrame>, ClientError>,
    },
    EndedAll(Result<(), ClientError>),
    Flushed,
    CloseSessionPanes(SessionId),
    Event(ClientEvent),
    Error(String),
}

fn worker(
    server: ServerId,
    target: Target,
    forwards: Arc<Forwards>,
    updates: async_channel::Sender<(ServerId, u64, Update)>,
) -> std::io::Result<Worker> {
    worker_with_ssh(
        server,
        target,
        forwards,
        updates,
        Arc::new(Client::connect_ssh),
    )
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep connection and request routing together"
)]
fn worker_with_ssh(
    server: ServerId,
    configured_target: Target,
    forwards: Arc<Forwards>,
    updates: async_channel::Sender<(ServerId, u64, Update)>,
    ssh: SshConnector,
) -> std::io::Result<Worker> {
    let (sender, work) = mpsc::channel();
    let event_sender = sender.clone();
    let mut requests = requests::Requests::new()?;
    let mut resizes = resizes::Resizes::default();
    thread::Builder::new()
        .name("muxy-app-client".into())
        .spawn(move || {
            let mut client: Option<Client> = None;
            let mut target = configured_target.clone();
            let mut generation = 0;
            let mut delivery = delivery::Delivery::default();
            let mut connecting = false;
            let mut held = VecDeque::new();
            let mut released = VecDeque::new();
            while let Some((requested, work)) = released.pop_front().or_else(|| work.recv().ok()) {
                if matches!(work, Work::Stop) {
                    if let Some(client) = &client {
                        Client::disconnect(client);
                    }
                    forwards.release();
                    break;
                }
                if connecting
                    && requested == generation
                    && !matches!(
                        work,
                        Work::Connect
                            | Work::ConnectWithSsh(_)
                            | Work::ReconnectAfterUpdate(_)
                            | Work::Connected(_)
                    )
                {
                    held.push_back((requested, work));
                    continue;
                }
                if matches!(work, Work::Completed(_)) {
                    requests.running = false;
                }
                let mut ready = match work {
                    Work::Connect | Work::ConnectWithSsh(_) | Work::ReconnectAfterUpdate(_) => {
                        generation = requested;
                        delivery = delivery::Delivery::default();
                        requests.reset();
                        resizes.reset();
                        held.clear();
                        forwards.detach();
                        if let Some(client) = client.take() {
                            Client::disconnect(&client);
                        }
                        let (next_target, after_update) = match work {
                            Work::ConnectWithSsh(ssh) => (Target::Ssh(*ssh), None),
                            Work::ReconnectAfterUpdate(instance) => {
                                (configured_target.clone(), Some(instance))
                            }
                            _ => (configured_target.clone(), None),
                        };
                        target = next_target;
                        let failed = start_connect(
                            &target,
                            generation,
                            &event_sender,
                            after_update,
                            ssh.clone(),
                        );
                        connecting = failed.is_empty();
                        failed
                    }
                    Work::Disconnect => {
                        generation = requested;
                        connecting = false;
                        delivery = delivery::Delivery::default();
                        requests.reset();
                        resizes.reset();
                        held.clear();
                        forwards.release();
                        if let Some(client) = client.take() {
                            Client::disconnect(&client);
                        }
                        Vec::new()
                    }
                    Work::Connected(connection) if requested != generation => {
                        if let Ok((stale, _)) = *connection {
                            stale.disconnect();
                        }
                        Vec::new()
                    }
                    Work::Connected(connection) => {
                        connecting = false;
                        released.extend(held.drain(..));
                        match *connection {
                            Ok((connected, sessions)) => {
                                let info = connected.server_info().clone();
                                let features = connected.features().to_vec();
                                crate::diagnostics::event(
                                    "connected",
                                    format_args!(
                                        "server={server} generation={generation} instance={}",
                                        info.instance
                                    ),
                                );
                                if connected.can_forward_ports() && !server.is_local() {
                                    forwards.attach(connected.clone());
                                } else {
                                    forwards.release();
                                }
                                client = Some(connected);
                                vec![
                                    Update::ServerInfo(info, features),
                                    Update::Connected(sessions),
                                ]
                            }
                            Err(error) => {
                                let reason = error.remote_reason();
                                vec![Update::ConnectFailed(explain(&target, &error), reason)]
                            }
                        }
                    }
                    _ if requested != generation => Vec::new(),
                    Work::ExtensionClient(reply) => {
                        let _ = reply.try_send(client.clone());
                        Vec::new()
                    }
                    Work::ExtensionConnection(reply) => {
                        if let Some(client) = &client {
                            open_connection(
                                &target,
                                client.server_info().instance,
                                reply,
                                ssh.clone(),
                            );
                        }
                        Vec::new()
                    }
                    Work::Event(event) => delivery.event(event).unwrap_or_else(|error| {
                        if let Some(client) = &client {
                            client.disconnect();
                        }
                        vec![Update::Error(error.into())]
                    }),
                    Work::Input(_, _)
                    | Work::TerminalInput(_, _)
                    | Work::Mouse(_, _)
                    | Work::CellSize(_, _)
                    | Work::Ack(_, _) => client
                        .as_ref()
                        .and_then(|client| perform(work, client, &target))
                        .into_iter()
                        .collect(),
                    Work::Git(request) => {
                        if let Some(client) = &client {
                            dispatch_git(client, request, requested, event_sender.clone());
                        }
                        Vec::new()
                    }
                    Work::Resize(channel, size) => {
                        if let Some(client) = &client
                            && let Some(size) = resizes.request(channel, size)
                        {
                            dispatch_resize(client, channel, size, requested, &event_sender);
                        }
                        Vec::new()
                    }
                    Work::Resized(channel, result) => {
                        if let Some(client) = &client
                            && let Some(size) = resizes.finish(channel)
                        {
                            dispatch_resize(client, channel, size, requested, &event_sender);
                        }
                        resize_error(result).into_iter().collect()
                    }
                    Work::AsyncCompleted(update) => vec![*update],
                    Work::Flush => delivery.flush(),
                    Work::Completed(update) => delivery.complete(*update),
                    work => client
                        .as_ref()
                        .and_then(|_| requests.push(work, &mut delivery))
                        .into_iter()
                        .collect(),
                };
                if ready
                    .iter()
                    .any(|update| matches!(update, Update::ReferencesSynced(Err(_))))
                    && let Some(client) = &client
                {
                    client.disconnect();
                }
                for channel in delivery.take_strays() {
                    ready.extend(requests.push(Work::Detach(channel), &mut delivery));
                }
                if let Some(client) = &client {
                    ready.extend(requests.start(
                        client,
                        &target,
                        generation,
                        &event_sender,
                        &mut delivery,
                    ));
                }
                if ready
                    .into_iter()
                    .any(|update| updates.send_blocking((server, generation, update)).is_err())
                {
                    break;
                }
            }
        })?;
    Ok(sender)
}

fn dispatch_git(
    client: &Client,
    request: muxy_protocol::GitRequest,
    generation: u64,
    completed: Worker,
) {
    let trace = crate::diagnostics::Span::new(
        "app.git",
        format_args!("generation={generation} project={:?}", request.project),
    );
    client
        .git_async(request.clone())
        .on_complete(move |result| {
            trace.stage(format_args!("phase=reply success={}", result.is_ok()));
            let _ = completed.send((
                generation,
                Work::AsyncCompleted(Box::new(Update::Git { request, result })),
            ));
        });
}

fn dispatch_resize(
    client: &Client,
    channel: ChannelId,
    size: Size,
    generation: u64,
    completed: &Worker,
) {
    let completed = completed.clone();
    client
        .resize_async(channel, size)
        .on_complete(move |result| {
            let _ = completed.send((generation, Work::Resized(channel, result)));
        });
}

fn start_connect(
    target: &Target,
    generation: u64,
    worker: &Worker,
    after_update: Option<u64>,
    ssh: SshConnector,
) -> Vec<Update> {
    let (target, worker) = (target.clone(), worker.clone());
    let spawned = thread::Builder::new()
        .name("muxy-app-connect".into())
        .spawn(move || {
            let connection = connect(&target, generation, &worker, after_update, &ssh);
            if let Err(mpsc::SendError((_, Work::Connected(connection)))) =
                worker.send((generation, Work::Connected(Box::new(connection))))
                && let Ok((client, _)) = *connection
            {
                client.disconnect();
            }
        });
    match spawned {
        Ok(_) => Vec::new(),
        Err(error) => vec![Update::ConnectFailed(error.to_string(), None)],
    }
}

type ImageRequest = fn(&Client) -> Result<(), ClientError>;

fn request_images(client: &Client, local: bool) -> Result<(), ClientError> {
    let requests: [ImageRequest; 3] = [
        Client::share_images,
        Client::stream_images,
        Client::defer_images,
    ];
    let skipped = usize::from(!(local && muxy_protocol::shared_memory::supported()));
    for request in requests.into_iter().skip(skipped) {
        match request(client) {
            Err(ClientError::Server(_)) => {}
            result => return result,
        }
    }
    Ok(())
}

fn connect(
    target: &Target,
    generation: u64,
    sender: &Worker,
    after_update: Option<u64>,
    ssh: &SshConnector,
) -> Result<(Client, Vec<SessionInfo>), ClientError> {
    let client = match target {
        Target::Local(socket) => match after_update {
            Some(instance) => crate::server::reconnect_after_update(socket, instance)?,
            None => crate::server::ensure_server_running(socket)?,
        },
        _ => target.connect(Start::IfNeeded, ssh)?,
    };
    client.identify(muxy_protocol::ClientKind::Desktop)?;
    request_images(&client, matches!(target, Target::Local(_)))?;
    if let Target::Local(socket) = target {
        let profile = socket
            .parent()
            .ok_or_else(|| std::io::Error::other("Missing profile directory"))?;
        crate::backup::apply_mobile_settings(profile, |settings| {
            client.write_remote_access(settings)?;
            Ok(())
        })
        .map_err(std::io::Error::other)?;
    }
    let events = client
        .events()
        .ok_or_else(|| std::io::Error::other("client events already taken"))?;
    let sender = sender.clone();
    thread::Builder::new()
        .name("muxy-app-events".into())
        .spawn(move || {
            for event in events {
                if sender.send((generation, Work::Event(event))).is_err() {
                    break;
                }
            }
        })?;
    let sessions = client.list_sessions()?;
    Ok((client, sessions))
}

fn explain(target: &Target, error: &ClientError) -> String {
    match (target, error) {
        (Target::Ssh(host), ClientError::Timeout | ClientError::Disconnected) => {
            format!("{host}: {error}")
        }
        (Target::Paired { endpoint, .. }, error) => {
            let address = endpoint.hosts.first().map_or("", String::as_str);
            match error.remote_reason() {
                Some(reason) => ClientError::Remote {
                    reason,
                    destination: address.to_owned(),
                    detail: String::new(),
                }
                .to_string(),
                None => format!("{address}: {error}"),
            }
        }
        _ => error.to_string(),
    }
}

fn open_connection(
    target: &Target,
    instance: u64,
    reply: async_channel::Sender<Result<Client, String>>,
    ssh: SshConnector,
) {
    let (target, failed) = (target.clone(), reply.clone());
    let spawned = thread::Builder::new()
        .name("muxy-app-connect".into())
        .spawn(move || {
            let connection = target
                .connect(Start::Never, &ssh)
                .map_err(|error| error.to_string())
                .and_then(|client| {
                    if client.server_info().instance == instance {
                        Ok(client)
                    } else {
                        client.disconnect();
                        Err("server changed while connecting extensions".into())
                    }
                });
            if let Err(error) = reply.try_send(connection)
                && let Ok(client) = error.into_inner()
            {
                client.disconnect();
            }
        });
    if let Err(error) = spawned {
        let _ = failed.try_send(Err(error.to_string()));
    }
}

fn schedule(
    requests: &WorkerPool,
    work: Work,
    client: Client,
    target: Target,
    generation: u64,
    completed: Worker,
) -> Option<Update> {
    let work = Arc::new(Mutex::new(Some(work)));
    let queued = Arc::clone(&work);
    requests
        .try_spawn(move || {
            let work = queued.lock().unpoison().take();
            let update = work.and_then(|work| {
                let span = crate::diagnostics::Span::new(
                    "worker",
                    format_args!("generation={generation} kind={}", work.name()),
                );
                let update = perform(work, &client, &target);
                span.stage(format_args!(
                    "phase=reply update={:?}",
                    update.as_ref().map(std::mem::discriminant)
                ));
                update
            });
            let _ = completed.send((generation, Work::Completed(Box::new(update))));
        })
        .err()
        .and_then(|error| {
            work.lock()
                .unpoison()
                .take()
                .map(|work| rejected(work, error.into()))
        })
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep the failure of every kind of work exhaustive in one place"
)]
fn rejected(work: Work, error: ClientError) -> Update {
    match work {
        Work::WriteInput { completion, .. } => {
            let _ = completion.try_send(Err(error.to_string()));
            Update::Error(error.to_string())
        }
        Work::ReadActivity => Update::Activity(Err(error)),
        Work::AcknowledgeActivity(ids) => Update::ActivityAcknowledged {
            ids,
            result: Err(error),
        },
        Work::ClaimActivity(_) => Update::ActivityClaimed(Err(error)),
        Work::Git(request) => Update::Git {
            request,
            result: Err(error),
        },
        Work::ProjectSessions { project } => Update::ProjectSessions {
            project,
            result: Err(error),
        },
        Work::LocateSession(session) => Update::SessionLocated {
            session,
            result: Err(error),
        },
        Work::CancelCreation(operation) => Update::CreationCancelled {
            operation,
            result: Err(error),
        },
        Work::ReadCatalog => Update::Catalog(Err(error)),
        Work::WorktreeTabs { .. } => Update::WorktreeTabsRejected(error),
        Work::ReadRestoreSessions => Update::RestoreSessions(Err(error)),
        Work::MutateProject(intent) => Update::ProjectMutated {
            operation: intent.operation,
            result: Err(error),
        },
        Work::HideWorktree { project, hidden } => Update::WorktreeHidden {
            project,
            hidden,
            result: Err(error),
        },
        Work::ProjectLayouts { project, request } => Update::ProjectLayouts {
            project,
            request,
            result: Err(error.to_string()),
        },
        Work::LoadProjectLayout {
            project,
            request,
            layout,
        } => Update::ProjectLayout {
            project,
            request,
            layout,
            result: Err(error.to_string()),
        },
        Work::ReadServerSettings | Work::WriteServerSettings(_) => {
            Update::ServerSettings(Err(error))
        }
        Work::ReadRemoteAccess
        | Work::WriteRemoteAccess(_)
        | Work::CancelPairing
        | Work::RevokeDevice(_)
        | Work::SetPushNotifications(_)
        | Work::ResetPush(_) => Update::RemoteAccess(Err(error)),
        Work::StartPairing => Update::Pairing(Err(error)),
        Work::StopServer { restart, .. } => Update::ServerStopped {
            restart,
            result: Err(error),
        },
        Work::PrepareUpdate { .. } => Update::PreparedForInstall(Err(error)),
        Work::CheckServerUpdate { .. } => Update::ServerChecked(Err(error)),
        Work::RestartIfIdle => Update::RestartedIfIdle(Err(error)),
        Work::Attach { pane, session, .. } => Update::AttachFailed {
            pane,
            session,
            created: false,
            error,
        },
        Work::ReadSaved { pane, .. } => Update::Saved {
            pane,
            result: Err(error),
        },
        Work::ReadEndReason { pane, session } => Update::EndReason {
            pane,
            session,
            result: Err(error),
        },
        Work::History { pane, request, .. } => Update::History {
            pane,
            request,
            result: Err(error),
        },
        Work::ImageFrames {
            pane, image, keys, ..
        } => Update::ImageFrames {
            pane,
            image,
            keys,
            result: Err(error),
        },
        Work::Search { pane, request, .. } => Update::Search {
            pane,
            request,
            result: Err(error),
        },
        Work::References(_) => Update::ReferencesSynced(Err(error)),
        Work::SessionName { session, name, .. } => Update::SessionNamed {
            session,
            name,
            result: Err(error),
        },
        Work::MoveSession(session, _) => Update::SessionMoved {
            session,
            result: Err(error),
        },
        Work::Discard(session, _) => Update::Discarded {
            session,
            result: Err(error),
        },
        Work::CheckClose { check, session, .. } => Update::CloseChecked {
            check,
            session,
            result: Err(error),
        },
        Work::EndAll(_) => Update::EndedAll(Err(error)),
        _ => Update::Error(error.to_string()),
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep work dispatch exhaustive in one place"
)]
fn perform(work: Work, client: &Client, target: &Target) -> Option<Update> {
    let result = match work {
        Work::ReadActivity => return Some(Update::Activity(client.activity())),
        Work::AcknowledgeActivity(ids) => {
            return Some(Update::ActivityAcknowledged {
                result: client.acknowledge_activity(ids.clone()),
                ids,
            });
        }
        Work::ClaimActivity(ids) => {
            return Some(Update::ActivityClaimed(client.claim_activity(ids)));
        }
        Work::Git(_) => return None,
        Work::ProjectSessions { project } => {
            return Some(Update::ProjectSessions {
                project,
                result: client.running_project_sessions(project),
            });
        }
        Work::LocateSession(session) => {
            return Some(Update::SessionLocated {
                session,
                result: client
                    .list_sessions()
                    .map(|sessions| sessions.into_iter().find(|info| info.id == session)),
            });
        }
        Work::CancelCreation(operation) => {
            return Some(Update::CreationCancelled {
                operation,
                result: client.cancel_creation(operation),
            });
        }
        Work::ProjectLayouts { project, request } => {
            return Some(Update::ProjectLayouts {
                project,
                request,
                result: project_layouts::list(client, project),
            });
        }
        Work::LoadProjectLayout {
            project,
            request,
            layout,
        } => {
            return Some(Update::ProjectLayout {
                project,
                request,
                result: project_layouts::load(client, project, &layout),
                layout,
            });
        }
        Work::ReadCatalog => return Some(Update::Catalog(client.catalog())),
        Work::ReadRestoreSessions => return Some(Update::RestoreSessions(client.list_sessions())),
        Work::MutateProject(intent) => {
            return Some(Update::ProjectMutated {
                operation: intent.operation,
                result: client.mutate_project(intent),
            });
        }
        Work::HideWorktree { project, hidden } => {
            return Some(Update::WorktreeHidden {
                project,
                hidden,
                result: client.set_worktree_hidden(project, hidden),
            });
        }
        Work::ReadServerSettings => {
            return Some(Update::ServerSettings(client.read_server_settings()));
        }
        Work::WriteServerSettings(settings) => {
            return Some(write_server_settings(client, settings));
        }
        Work::ReadRemoteAccess => return Some(Update::RemoteAccess(client.read_remote_access())),
        Work::WriteRemoteAccess(settings) => {
            return Some(Update::RemoteAccess(client.write_remote_access(settings)));
        }
        Work::StartPairing => return Some(Update::Pairing(client.start_pairing())),
        Work::CancelPairing => return Some(Update::RemoteAccess(client.cancel_pairing())),
        Work::RevokeDevice(device) => {
            return Some(Update::RemoteAccess(client.revoke_device(device)));
        }
        Work::SetPushNotifications(on) => {
            return Some(Update::RemoteAccess(client.set_push_notifications(on)));
        }
        Work::ResetPush(device) => {
            return Some(Update::RemoteAccess(client.reset_push(device)));
        }
        Work::StopServer { restart } => {
            return Some(Update::ServerStopped {
                restart,
                result: stop_server(client, target),
            });
        }
        Work::PrepareUpdate {
            update,
            mode,
            server,
        } => {
            return Some(Update::PreparedForInstall(target.socket().and_then(
                |socket| prepare_update(client, socket, &update, mode, &server),
            )));
        }
        Work::CheckServerUpdate { replace } => {
            return Some(Update::ServerChecked(target.socket().and_then(|socket| {
                crate::server::check_update(client, socket, replace)
            })));
        }
        Work::RestartIfIdle => {
            return Some(Update::RestartedIfIdle(client.stop_server_if_idle()));
        }
        Work::Flush => return Some(Update::Flushed),
        Work::Search {
            pane,
            source,
            request,
        } => {
            return Some(search(client, pane, source, request));
        }
        Work::Attach {
            tag,
            pane,
            project,
            session,
            directory,
            size,
            environment,
            colors,
            resume_from,
        } => {
            return attach(
                client,
                tag,
                pane,
                session,
                size,
                Launch {
                    project,
                    directory,
                    environment,
                    colors,
                    resume_from,
                },
            );
        }
        Work::ReadSaved { pane, session } => {
            return Some(Update::Saved {
                pane,
                result: client.read_saved_screen(session),
            });
        }
        Work::ReadEndReason { pane, session } => {
            return Some(Update::EndReason {
                pane,
                session,
                result: client
                    .read_saved_screen(session)
                    .map(|screen| screen.reason),
            });
        }
        Work::History {
            pane,
            session,
            channel,
            request,
        } => {
            return Some(history(client, pane, session, channel, request));
        }
        Work::ImageFrames {
            pane,
            channel,
            image,
            keys,
        } => {
            return Some(Update::ImageFrames {
                pane,
                image,
                result: client.image_frames(channel, image, keys.clone()),
                keys,
            });
        }
        Work::References(sessions) => {
            let result = client.sync_session_references(sessions);
            if result.is_err() {
                client.disconnect();
            }
            return Some(Update::ReferencesSynced(result));
        }
        Work::MoveSession(session, project) => {
            return Some(Update::SessionMoved {
                session,
                result: client.move_session(session, project),
            });
        }
        Work::Discard(session, operation) => {
            return Some(Update::Discarded {
                session,
                result: client.close_session(session, operation),
            });
        }
        Work::CheckClose {
            check,
            session,
            size,
        } => {
            return check_close(client, check, session, size)
                .err()
                .map(|error| Update::CloseChecked {
                    check,
                    session,
                    result: Err(error),
                });
        }
        Work::EndAll(referenced) => return Some(Update::EndedAll(end_all(client, referenced))),
        Work::Detach(channel) => finished_if_gone(client.detach(channel)),
        Work::WorktreeTabs { app, worktrees } => {
            return client
                .report_worktree_tabs(app, worktrees)
                .err()
                .map(Update::WorktreeTabsRejected);
        }
        Work::Colors(colors) => client.set_terminal_colors(colors),
        Work::SessionColors(session, colors) => match client.set_session_colors(session, colors) {
            Err(ClientError::Server(reply))
                if matches!(
                    reply.code,
                    ErrorCode::Unsupported | ErrorCode::UnknownSession
                ) =>
            {
                return None;
            }
            result => result,
        },
        Work::SessionName {
            session,
            name,
            replacing,
        } => {
            let result = client.set_session_name(session, name.clone(), replacing);
            return Some(Update::SessionNamed {
                session,
                name,
                result,
            });
        }
        Work::Input(channel, bytes) => client.send_input(channel, &bytes),
        Work::TerminalInput(channel, input) => client.send_terminal_input(channel, input),
        Work::ClearScreen(channel) => client.clear_screen(channel),
        Work::WriteInput {
            channel,
            bytes,
            completion,
        } => {
            let _ = completion.try_send(
                client
                    .write_input(channel, bytes)
                    .map_err(|error| error.to_string()),
            );
            return None;
        }
        Work::Mouse(channel, event) => client.send_mouse(channel, event),
        Work::CellSize(channel, cell) => client.send_cell_size(channel, cell),
        Work::Ack(channel, seq) => client.ack(channel, seq),
        Work::Connect
        | Work::ConnectWithSsh(_)
        | Work::Disconnect
        | Work::ReconnectAfterUpdate(_)
        | Work::Connected(_)
        | Work::ExtensionClient(_)
        | Work::ExtensionConnection(_)
        | Work::Event(_)
        | Work::Stop
        | Work::Completed(_)
        | Work::AsyncCompleted(_)
        | Work::Resize(..)
        | Work::Resized(..) => {
            return None;
        }
    };
    result.err().as_ref().and_then(reported_error)
}

fn reported_error(error: &ClientError) -> Option<Update> {
    (!matches!(error, ClientError::Disconnected)).then(|| Update::Error(error.to_string()))
}

fn resize_error(result: Result<(), ClientError>) -> Option<Update> {
    finished_if_gone(result)
        .err()
        .as_ref()
        .and_then(reported_error)
}

fn finished_if_gone(result: Result<(), ClientError>) -> Result<(), ClientError> {
    match result {
        Err(ClientError::Server(reply))
            if matches!(
                reply.code,
                ErrorCode::UnknownChannel | ErrorCode::UnknownSession
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

fn stop_server(client: &Client, target: &Target) -> Result<(), ClientError> {
    match target {
        Target::Local(socket) => crate::server::stop_server(client, socket),
        Target::Ssh(_) => match client.stop_server() {
            Err(ClientError::Disconnected) => Ok(()),
            result => result,
        },
        Target::Paired { endpoint, .. } => match client.stop_server() {
            Err(ClientError::Disconnected) => confirm_stopped(endpoint),
            result => result,
        },
    }
}

fn confirm_stopped(endpoint: &RemoteEndpoint) -> Result<(), ClientError> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if muxy_client::accepts_connections(endpoint) == Some(false) {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(std::io::Error::other(
                tr!("The connection closed before the server confirmed it stopped, so it may still be running.")
                    .to_string(),
            )
            .into());
        }
        thread::sleep(std::time::Duration::from_millis(250));
    }
}

fn write_server_settings(client: &Client, settings: muxy_protocol::ServerSettingsDoc) -> Update {
    Update::ServerSettings(
        client
            .write_server_settings(settings)
            .and_then(|()| client.read_server_settings()),
    )
}

fn search(client: &Client, pane: PaneId, source: SearchSource, request: SearchRequest) -> Update {
    let result = client.search(
        source,
        &request.query,
        request.ignore_case,
        request.before,
        500,
    );
    Update::Search {
        pane,
        request,
        result,
    }
}

fn history(
    client: &Client,
    pane: PaneId,
    session: SessionId,
    channel: Option<ChannelId>,
    request: HistoryRequest,
) -> Update {
    let result = match channel {
        Some(channel) => client.history_page(channel, request.before, request.max_rows),
        None => client.saved_history_page(session, request.before, request.max_rows),
    };
    Update::History {
        pane,
        request,
        result,
    }
}

fn end_all(client: &Client, referenced: Vec<SessionId>) -> Result<(), ClientError> {
    let mut sessions: HashSet<_> = client
        .list_sessions()?
        .into_iter()
        .map(|session| session.id)
        .collect();
    sessions.extend(referenced);
    for session in sessions {
        client.discard_session(session)?;
    }
    Ok(())
}

fn check_close(
    client: &Client,
    check: CloseCheckId,
    session: SessionId,
    size: Size,
) -> Result<(), ClientError> {
    let channel = client.attach(check.tag(), session, size)?;
    match client.detach(channel) {
        Err(ClientError::Server(error)) if error.code == ErrorCode::UnknownChannel => Ok(()),
        result => result,
    }
}

struct Launch {
    project: muxy_protocol::ProjectId,
    directory: PathBuf,
    environment: BTreeMap<String, String>,
    colors: Option<TerminalColors>,
    resume_from: Option<SessionId>,
}

fn attach(
    client: &Client,
    tag: u64,
    pane: PaneId,
    existing: Option<SessionId>,
    size: Size,
    launch: Launch,
) -> Option<Update> {
    let session = match existing.map_or_else(
        || {
            client
                .create_project_session_with_environment(
                    launch.project,
                    pane.creation_token(),
                    &launch.directory,
                    size,
                    launch.environment,
                    launch.colors,
                    launch.resume_from,
                )
                .map(|info| info.id)
        },
        Ok,
    ) {
        Ok(session) => session,
        Err(error) => {
            return Some(Update::AttachFailed {
                pane,
                session: None,
                created: false,
                error,
            });
        }
    };
    client
        .attach(tag, session, size)
        .err()
        .map(|error| Update::AttachFailed {
            pane,
            session: Some(session),
            created: existing.is_none(),
            error,
        })
}

pub fn missing_session(error: &ClientError) -> bool {
    matches!(error, ClientError::Server(reply) if reply.code == ErrorCode::UnknownSession)
}

mod delivery;
mod project_layouts;
mod requests;
mod resizes;

#[cfg(test)]
mod tests;
