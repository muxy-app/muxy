use std::path::PathBuf;

use minicbor::{Decode, Encode};
use serde::{Deserialize, Serialize};

use crate::wire::cbor::open_enum;

use crate::{
    AttachSnapshot, ChannelId, ForegroundProcess, HistoryCursor, HistoryPage, SavedScreen,
    SearchPage, SearchSource, ServerPath, SessionId, SessionInfo, Size,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub enum RequestBody {
    #[n(0)]
    CancelCreation(#[n(0)] crate::OperationId),
    #[n(1)]
    ListSessions,
    #[n(2)]
    ReadCatalog {
        #[n(0)]
        after: Option<crate::ProjectId>,
        #[n(1)]
        revision: Option<u64>,
    },
    #[n(3)]
    MutateProject(#[n(0)] crate::ProjectIntent),
    #[n(4)]
    ListProjectSessions {
        #[n(0)]
        project: crate::ProjectId,
        #[n(1)]
        after: Option<SessionId>,
        #[n(2)]
        revision: Option<u64>,
    },
    #[n(5)]
    CreateSession {
        #[n(0)]
        project: crate::ProjectId,
        #[n(1)]
        operation: crate::OperationId,
        #[n(2)]
        directory: ServerPath,
        #[n(3)]
        size: Size,
        #[n(4)]
        #[cbor(default)]
        #[serde(default)]
        environment: std::collections::BTreeMap<String, String>,
        #[n(5)]
        #[cbor(default)]
        #[serde(default)]
        colors: Option<TerminalColors>,
        #[n(6)]
        #[cbor(default)]
        #[serde(default)]
        resume_from: Option<SessionId>,
    },
    #[n(6)]
    EndSession(#[n(0)] SessionId),
    #[n(7)]
    Attach {
        #[n(0)]
        session: SessionId,
        #[n(1)]
        size: Size,
    },
    #[n(8)]
    Detach(#[n(0)] ChannelId),
    #[n(9)]
    Resize {
        #[n(0)]
        channel: ChannelId,
        #[n(1)]
        size: Size,
    },
    #[n(10)]
    Ping,
    #[n(11)]
    ReadSavedScreen(#[n(0)] SessionId),
    #[n(12)]
    DiscardSession(#[n(0)] SessionId),
    #[n(13)]
    HistoryPage {
        #[n(0)]
        channel: ChannelId,
        #[n(1)]
        before: HistoryCursor,
        #[n(2)]
        max_rows: u16,
    },
    #[n(14)]
    SavedHistoryPage {
        #[n(0)]
        session: SessionId,
        #[n(1)]
        before: HistoryCursor,
        #[n(2)]
        max_rows: u16,
    },
    #[n(15)]
    Search {
        #[n(0)]
        source: SearchSource,
        #[n(1)]
        query: String,
        #[n(2)]
        ignore_case: bool,
        #[n(3)]
        before: HistoryCursor,
        #[n(4)]
        max_results: u16,
    },
    #[n(16)]
    SetTerminalColors(#[n(0)] TerminalColors),
    #[n(17)]
    ReadServerSettings,
    #[n(18)]
    WriteServerSettings(#[n(0)] ServerSettingsDoc),
    #[n(19)]
    StopServer,
    #[n(20)]
    StopServerIfIdle,
    #[n(21)]
    SyncSessionReferences {
        #[n(0)]
        owner: Option<crate::OperationId>,
        #[n(1)]
        revision: u64,
        #[n(2)]
        sessions: Vec<SessionId>,
    },
    #[n(22)]
    CloseSession {
        #[n(0)]
        session: SessionId,
        #[n(1)]
        operation: crate::OperationId,
    },
    #[n(23)]
    IdentifyClient(#[n(0)] crate::ClientKind),
    #[n(24)]
    Git(#[n(0)] crate::GitRequest),
    #[n(25)]
    ReadActivity,
    #[n(26)]
    AcknowledgeActivity(#[n(0)] Vec<u64>),
    #[n(27)]
    ClaimActivity(#[n(0)] Vec<u64>),
    #[n(28)]
    Files(#[n(0)] crate::FilesRequest),
    #[n(29)]
    WriteInput {
        #[n(0)]
        channel: ChannelId,
        #[n(1)]
        #[cbor(with = "crate::wire::cbor::bytes")]
        bytes: Vec<u8>,
    },
    #[n(30)]
    Exec(#[n(0)] crate::ExecRequest),
    #[n(31)]
    CancelExec(#[n(0)] u64),
    #[n(32)]
    Authenticate(#[n(0)] crate::DeviceCredential),
    #[n(33)]
    Pair(#[n(0)] crate::PairRequest),
    #[n(34)]
    ReadRemoteAccess,
    #[n(35)]
    WriteRemoteAccess(#[n(0)] crate::RemoteAccessSettings),
    #[n(36)]
    StartPairing,
    #[n(37)]
    CancelPairing,
    #[n(38)]
    RevokeDevice(#[n(0)] crate::DeviceId),
    #[n(39)]
    AttachWithoutResize(#[n(0)] SessionId),
    #[n(40)]
    ClearScreen(#[n(0)] ChannelId),
    #[n(41)]
    StartPairingWithHosts(#[n(0)] Vec<String>),
    #[n(42)]
    ListFolders(#[n(0)] ServerPath),
    #[n(43)]
    Upload(#[n(0)] crate::UploadChunk),
    #[n(44)]
    SetSessionColors {
        #[n(0)]
        session: SessionId,
        #[n(1)]
        colors: Option<TerminalColors>,
    },
    #[n(45)]
    SetSessionName {
        #[n(0)]
        session: SessionId,
        #[n(1)]
        name: Option<String>,
        #[n(2)]
        #[cbor(default)]
        #[serde(default)]
        replacing: Option<String>,
    },
    #[n(46)]
    WatchSessionMetadata,
    #[n(47)]
    MoveSession {
        #[n(0)]
        session: SessionId,
        #[n(1)]
        project: crate::ProjectId,
    },
    #[n(48)]
    RegisterPush(#[n(0)] crate::PushToken),
    #[n(49)]
    UnregisterPush,
    #[n(50)]
    SetPushNotifications(#[n(0)] bool),
    #[n(51)]
    ResetPush(#[n(0)] crate::DeviceId),
    #[n(52)]
    DeferImages,
    #[n(53)]
    ImageFrames {
        #[n(0)]
        channel: ChannelId,
        #[n(1)]
        image: u32,
        #[n(2)]
        keys: Vec<u64>,
    },
    #[n(54)]
    StreamImages,
    #[n(55)]
    ListEntries(#[n(0)] ServerPath),
    #[n(56)]
    ShareImages,
    #[n(57)]
    ReportWorktreeTabs {
        #[n(0)]
        app: crate::OperationId,
        #[n(1)]
        worktrees: Vec<crate::ProjectId>,
    },
    #[n(58)]
    SetWorktreeHidden {
        #[n(0)]
        project: crate::ProjectId,
        #[n(1)]
        hidden: bool,
    },
    #[n(59)]
    OpenTunnel(#[n(0)] u16),
    #[n(60)]
    TunnelRead(#[n(0)] crate::TunnelId),
    #[n(61)]
    TunnelWrite(#[n(0)] crate::TunnelWrite),
    #[n(62)]
    CloseTunnel(#[n(0)] crate::TunnelId),
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct TerminalColors {
    #[n(0)]
    #[cbor(with = "crate::wire::cbor::bytes")]
    pub foreground: [u8; 3],
    #[n(1)]
    #[cbor(with = "crate::wire::cbor::bytes")]
    pub background: [u8; 3],
    #[n(2)]
    #[cbor(with = "crate::wire::cbor::bytes")]
    pub cursor: [u8; 3],
    #[n(3)]
    pub ansi: [[u8; 3]; 16],
    #[n(4)]
    pub palette: std::collections::BTreeMap<u8, [u8; 3]>,
    #[n(5)]
    pub cursor_style: Option<crate::CursorShape>,
    #[n(6)]
    pub cursor_blink: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub enum ReplyBody {
    #[n(0)]
    Sessions(#[n(0)] Vec<SessionInfo>),
    #[n(1)]
    Catalog(#[n(0)] crate::WireCatalogPage),
    #[n(2)]
    ProjectMutated {
        #[n(0)]
        revision: u64,
    },
    #[n(3)]
    ProjectSessions(#[n(0)] crate::ProjectSessions),
    #[n(4)]
    SessionCreated(#[n(0)] SessionInfo),
    #[n(5)]
    SessionEnded,
    #[n(6)]
    Detached,
    #[n(7)]
    Resized,
    #[n(8)]
    Pong,
    #[n(9)]
    Error(#[n(0)] ErrorReply),
    #[n(10)]
    SavedScreen(#[n(0)] SavedScreen),
    #[n(11)]
    SessionDiscarded,
    #[n(12)]
    CreationCancelled,
    #[n(13)]
    Attached {
        #[n(0)]
        snapshot: Box<AttachSnapshot>,
        #[n(1)]
        process: Option<ForegroundProcess>,
    },
    #[n(14)]
    HistoryPage(#[n(0)] HistoryPage),
    #[n(15)]
    SearchPage(#[n(0)] SearchPage),
    #[n(16)]
    TerminalColorsSet,
    #[n(17)]
    ServerSettings(#[n(0)] ServerSettingsDoc),
    #[n(18)]
    ServerSettingsWritten,
    #[n(19)]
    ServerStopping,
    #[n(20)]
    ServerBusy,
    #[n(21)]
    SessionReferencesSynced,
    #[n(22)]
    SessionClosed,
    #[n(23)]
    ClientIdentified(#[n(0)] crate::SessionClient),
    #[n(24)]
    Git(#[n(0)] crate::GitReply),
    #[n(25)]
    Activity(#[n(0)] crate::ActivitySnapshot),
    #[n(26)]
    ActivityAcknowledged,
    #[n(27)]
    ActivityClaimed(#[n(0)] Vec<u64>),
    #[n(28)]
    Files(#[n(0)] crate::FilesReply),
    #[n(29)]
    InputWritten,
    #[n(30)]
    Exec(#[n(0)] crate::ExecResult),
    #[n(31)]
    ExecCancelled,
    #[n(32)]
    Authenticated,
    #[n(33)]
    Paired(#[n(0)] crate::Paired),
    #[n(34)]
    RemoteAccess(#[n(0)] crate::RemoteAccessState),
    #[n(35)]
    Pairing(#[n(0)] crate::PairingOffer),
    #[n(36)]
    ScreenCleared,
    #[n(37)]
    Folders(#[n(0)] Vec<ServerPath>),
    #[n(38)]
    Uploaded(#[n(0)] Option<ServerPath>),
    #[n(39)]
    SessionColorsSet,
    #[n(40)]
    SessionNameSet,
    #[n(41)]
    SessionMetadataWatched,
    #[n(42)]
    SessionMoved,
    #[n(43)]
    PushRegistered(#[n(0)] crate::PushRegistration),
    #[n(44)]
    PushUnregistered,
    #[n(45)]
    ImagesDeferred,
    #[n(46)]
    ImageFrames(#[n(0)] Vec<crate::ImageFrame>),
    #[n(47)]
    ImagesStreamed,
    #[n(48)]
    Entries(#[n(0)] Vec<crate::PathEntry>),
    #[n(49)]
    ImagesShared,
    #[n(50)]
    WorktreeTabsReported,
    #[n(51)]
    TunnelOpened(#[n(0)] crate::TunnelId),
    #[n(52)]
    TunnelData(#[n(0)] crate::TunnelData),
    #[n(53)]
    TunnelWritten,
    #[n(54)]
    TunnelClosed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct ErrorReply {
    #[n(0)]
    pub code: ErrorCode,
    #[n(1)]
    pub message: String,
}

open_enum! {
    #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
    pub enum ErrorCode {
        UnknownProject = 0,
        CatalogChanged = 1,
        UnknownSession = 2,
        UnknownChannel = 3,
        BadSize = 4,
        BadPath = 5,
        SpawnFailed = 6,
        BadRequest = 7,
        SavedContentUnavailable = 8,
        StaleHistoryCursor = 9,
        HistoryUnavailable = 10,
        PersistenceFailed = 11,
        Unauthorized = 12,
        Unsupported = 13,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct ServerSettingsDoc {
    #[n(0)]
    pub default_shell: Option<ServerPath>,
    #[n(1)]
    pub history_budget_bytes: u64,
    #[n(2)]
    pub shell_integration: bool,
    #[n(3)]
    #[cbor(default)]
    #[serde(default)]
    pub resume_programs: Option<bool>,
    #[n(4)]
    #[cbor(default)]
    #[serde(default)]
    pub resume_allowlist: Option<Vec<String>>,
}

pub const MAX_RESUME_ALLOWLIST: usize = 64;

pub const DEFAULT_HISTORY_BUDGET_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerSettingsFile {
    pub default_shell: Option<PathBuf>,
    pub history_budget_bytes: u64,
    pub shell_integration: bool,
}

impl Default for ServerSettingsFile {
    fn default() -> Self {
        Self {
            default_shell: None,
            history_budget_bytes: DEFAULT_HISTORY_BUDGET_BYTES,
            shell_integration: true,
        }
    }
}

impl ServerSettingsFile {
    pub fn document(&self) -> ServerSettingsDoc {
        ServerSettingsDoc {
            default_shell: self.default_shell.as_ref().map(ServerPath::from),
            history_budget_bytes: self.history_budget_bytes,
            shell_integration: self.shell_integration,
            resume_programs: None,
            resume_allowlist: None,
        }
    }
}

pub fn valid_program_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.starts_with('-')
        && !name
            .chars()
            .any(|character| character == '/' || character == '\\' || character.is_control())
}

impl ServerSettingsDoc {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        if self.history_budget_bytes > 64 * 1024 * 1024 * 1024 {
            return Err(ErrorCode::BadRequest);
        }
        if let Some(programs) = &self.resume_allowlist
            && (programs.len() > MAX_RESUME_ALLOWLIST
                || !programs.iter().all(|program| valid_program_name(program)))
        {
            return Err(ErrorCode::BadRequest);
        }
        self.default_shell
            .as_ref()
            .map_or(Ok(()), crate::validate_absolute_path)
    }
}
