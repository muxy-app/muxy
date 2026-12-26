mod build;
pub use build::{
    BuildInfo, CATALOG_FILE, COMPATIBILITY, MAX_UNREADABLE_ERROR, MAX_UNREADABLE_FILES, ServerInfo,
    UNREADABLE_SUFFIX, UnreadableFile,
};
mod control;
mod exec;
pub use exec::{ExecRequest, ExecResult, MAX_EXEC_OUTPUT};
mod ids;
mod input;
pub use input::{KeyAction, KeyEvent, KeyModifiers, TerminalInput};
mod message;
mod path;
mod samples;
mod screen;
mod session;
mod validate;
mod version;

pub use control::{
    DEFAULT_HISTORY_BUDGET_BYTES, ErrorCode, ErrorReply, MAX_RESUME_ALLOWLIST, ReplyBody,
    RequestBody, ServerSettingsDoc, ServerSettingsFile, TerminalColors, valid_program_name,
};
pub use ids::{CONTROL, ChannelId, RequestId, SessionId};
pub use message::{ChannelKind, CoalesceKey, Message, Topic};
pub use path::ServerPath;
pub use screen::{
    Color, Cursor, CursorShape, Modes, Row, Run, ScreenFrame, Size, Style, Underline,
};
pub use session::{
    AttachSnapshot, ClientKind, ExitReason, ForegroundProcess, HistoryCursor, HistoryPage,
    InputModes, LinkRow, LinkSpan, MetadataEvent, Modifiers, MouseAction, MouseButton, MouseEvent,
    ProgressState, SavedScreen, ScrollDirection, SearchMatch, SearchPage, SearchSource,
    SessionClient, SessionInfo, SessionMetadata, SessionProgress, TerminalProgress,
};
pub use validate::{
    MAX_CLIPBOARD_TEXT, MAX_COLS, MAX_INPUT, MAX_LINK_SPANS, MAX_LINK_URI, MAX_PATH, MAX_ROWS,
    validate_absolute_path, validate_environment, validate_input, validate_path,
    validate_relative_path, validate_search, validate_size, validate_versions,
};
pub use version::{CURRENT, FEATURES, Feature, SUPPORTED, V1, V2, Version};

mod graphics;
pub use graphics::{
    CellSize, GraphicFrame, GraphicImage, GraphicPlacement, Graphics, ImageFrame,
    MAX_GRAPHICS_BYTES, MAX_GRAPHICS_FRAMES, MAX_GRAPHICS_PLACEMENTS, MAX_SHARED_GRAPHICS_BYTES,
    Playback, PlaybackState, SharedPixels, validate_image_frames,
};
pub mod shared_memory;

mod project;
pub use project::{
    CATALOG_PAGE_SIZE, CatalogPage, ClientId, DeviceId, MAX_PROJECT_LOGO_BYTES, MAX_PROJECTS,
    MAX_SESSION_NAME, OperationId, PROJECT_COLORS, ProjectDescriptor, ProjectId, ProjectIntent,
    ProjectKind, ProjectMutation, ProjectPatch, ProjectSession, ProjectSessions, ServerIdentity,
    SessionStatus, WireCatalogPage, is_project_symbol, validate_session_name,
};

mod remote;
pub use remote::{
    DEFAULT_REMOTE_PORT, DeviceCredential, DeviceKind, ListenerStatus, MAX_DEVICE_NAME,
    MAX_DEVICES, MAX_PAIRING_HOSTS, PairRequest, Paired, PairedDevice, PairingInvite, PairingOffer,
    RemoteAccessSettings, RemoteAccessState, validate_device_name, validate_pairing_hosts,
};

pub mod title;
pub mod wire;

pub mod transport;

mod git;
pub use git::{
    GitAction, GitBaseSwitch, GitBranch, GitChangesPreview, GitChecks, GitCommit, GitDiff,
    GitDiffKind, GitDiffRequest, GitDiffRow, GitFile, GitFileStatus, GitLineStat, GitMergeMethod,
    GitPreviewFile, GitPullRequest, GitPullRequestAction, GitPullRequestFilter, GitPushDestination,
    GitRawDiff, GitRef, GitRefKind, GitReply, GitRepoInfo, GitRequest, GitStatus, GitSummary,
    GitWorktree, WorktreeAction, WorktreeHook, WorktreeIntent, WorktreeOptions, WorktreeRemoval,
};

mod activity;
pub use activity::{
    ACTIVITY_HISTORY_LIMIT, ActivityEvent, ActivityKind, ActivitySnapshot, AgentActivity,
    AgentProvider, AgentState, AgentTab, MAX_AGENT_TAB_HOSTS, MAX_AGENT_TAB_ID,
    MAX_AGENT_TAB_RESUME, MAX_AGENT_TAB_SWITCH, MAX_AGENT_TABS, MAX_AGENT_TITLE,
};

mod files;
pub use files::{
    FileBytes, FileChanges, FileContent, FileEntry, FileInfo, FilesAction, FilesReply,
    FilesRequest, MAX_FILE_BYTES, MAX_FILE_CHANGES, MAX_FILE_ENTRIES, MAX_FILE_PATH_BYTES,
    PathEntry, validate_folder_names, validate_path_entries,
};

mod push;
pub use push::{
    PUSH_KEY_BYTES, PushEnvironment, PushPlatform, PushRegistration, PushStatus, PushToken,
};

mod tunnel;
pub use tunnel::{
    MAX_TUNNEL_CHUNK, MAX_TUNNELS, TUNNEL_IDLE_SECONDS, TunnelData, TunnelId, TunnelWrite,
};

mod upload;
pub use upload::{
    MAX_UPLOAD_BYTES, MAX_UPLOAD_CHUNK, MAX_UPLOAD_NAME, UploadChunk, validate_uploaded,
};
