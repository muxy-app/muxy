use std::path::PathBuf;
use std::time::Duration;

use super::{Effects, S, socket::Call};
use muxy_app_core::settings::{ServerEntry, Settings};
use muxy_app_core::{AppError, AppState, PaneId, ProjectId, ServerId, WindowBounds};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{ChannelId, SessionId, Size, TerminalInput};

use super::timers::TimerKey;
use super::window::{DialogId, Win};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Epoch {
    pub(crate) server: ServerId,
    pub(crate) generation: u64,
}

type UpdateModel = Box<dyn FnOnce(&mut S, &mut Effects) + Send>;
pub(crate) struct Change(pub(super) UpdateModel);
pub(super) fn change(f: impl FnOnce(&mut S, &mut Effects) + Send + 'static) -> Msg {
    Msg::Change(Change(Box::new(f)))
}
pub(super) fn job<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut S, T, &mut Effects) + Send + 'static,
) -> Effect {
    Effect::Background(Box::new(move || {
        let result = run();
        change(move |s, out| done(s, result, out))
    }))
}

pub(crate) enum Msg {
    Start,
    Offer(super::onboarding::offers::Reply),
    Tour(super::onboarding::Action),
    ToggleRail,
    ProxyChanged,
    Agent(super::agents::Action),
    History(Box<super::agents::Scan>),
    Folders(
        Win,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        Box<super::command_palette::FolderReply>,
    ),
    File(Box<super::command_palette::FileChoice>),
    Remember(Win),
    FileRule(Option<String>, muxy_app_core::opener::FileRule),
    Change(Change),
    RetryPr,
    Scanned(Epoch, ProjectId, Option<super::worktrees::Scan>),
    Layouts(ProjectId),
    Layout(Option<muxy_ui_next::PickerEvent>),
    RemoteResult(Epoch, Result<String, String>),
    Remote(super::remotes::Action),
    Route(String),
    Launch(String),
    Openers(Box<muxy_app_core::settings::OpenerSettings>),
    LaunchFailed(String),
    Request(Call),
    Modify(&'static str, Box<super::preferences::Change>),
    Preference(&'static str, String),
    ClientChange(Epoch, &'static str, String),
    CheckUpdates(Win),
    ReviewUpdate(bool),
    SettingsAgents(Win),
    ChooseSettingsAgent(Win, &'static str),
    SettingsAgentReady(
        super::preferences::agent::Request,
        Result<Option<(PathBuf, String)>, String>,
    ),
    PresentDialogs,
    Alert(Win, Box<muxy_ui_next::Dialog>),
    PreferenceSaved(&'static str, super::socket::Reload),
    Reloaded(Option<Call>, super::socket::Reload),
    Open(
        Option<muxy_app_core::session_link::SessionLink>,
        Vec<PathBuf>,
    ),
    Worktree(Win, ProjectId, muxy_core::shortcuts::ShortcutId),
    Modal(Win, Option<muxy_ui_next::PickerEvent>),
    Palette(Win, Option<muxy_ui_next::PickerEvent>),
    Command(Win, crate::commands::Command),
    Resolved(
        std::sync::Arc<super::links::Candidate>,
        (muxy_app_core::opener::Target, usize),
    ),
    Logo(Win, ProjectId, u64, Result<image::RgbaImage, String>),
    Icons(u64, Result<Vec<(ProjectId, Option<rune::Pixels>)>, Epoch>),
    Pixels(
        PaneId,
        std::sync::Arc<super::images::Batch>,
        Vec<Option<rune::Pixels>>,
    ),
    Path(Option<muxy_ui_next::PickerEvent>),
    Listed(u64, Result<Vec<super::paths::Entry>, String>),
    Uploaded(PaneId, (Epoch, ChannelId), Result<Vec<PathBuf>, String>),
    Paste(PaneId, rune::ClipboardContent),
    Find(PaneId, muxy_ui_next::FindEvent),
    CustomCommand(Win, String),
    TerminalBinding(Win, PaneId, muxy_app_core::settings::TerminalAction),
    Boot(Epoch, Box<Update>),
    Client(Epoch, ClientEvent),
    Server(ServerCmd),
    Tab(Win, super::tabs::TabCmd),
    #[allow(dead_code, reason = "Dismissed by problem banners")]
    Modifiers(rune::Mods),
    Tip(super::tips::Action),
    DismissProblem,
    Session(Win, SessionCmd),
    Project(Win, ProjectCmd),
    Sidebar(super::sidebar::Action),
    #[allow(dead_code, reason = "Answered by the workspace prompts")]
    Answer(Win, DialogId, Answer),
    Picked(Win, Picker, Result<Option<PathBuf>, String>),
    Window(Win, WindowCmd),
    Timer(TimerKey),
    WorkerReady(Epoch, Result<bool, String>),
    SendFailed(Epoch, Box<Work>, Option<(PaneId, String)>),
    EditFailed(EditError),
    Stored(Box<AppState>, Then, Result<(), String>),
}

impl Msg {
    pub(super) fn dispatch(self) -> Effect {
        Effect::Dispatch(Box::new(self))
    }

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
    RefreshFocus,
    Close,
}

pub(crate) enum EditError {
    Change(String),
    Show(Call, String),
    Quit(String),
    Catalog(ServerId, AppError),
}

impl From<AppError> for EditError {
    fn from(error: AppError) -> Self {
        Self::Change(error.to_string())
    }
}

pub(super) type Edit = Box<dyn FnOnce(&mut AppState) -> Result<Then, EditError>>;

pub(super) type FileJob =
    Box<dyn FnOnce(Result<muxy_client::Client, String>) -> Option<Msg> + Send>;

pub(super) type DesktopJob = Box<dyn FnOnce(&mut crate::desktop::Desktop, &mut rune::Tx)>;
pub(super) enum Effect {
    Desktop(DesktopJob),
    PrepareAgent(super::preferences::agent::Request),
    #[cfg(not(windows))]
    Page(PaneId, super::webview::Action),
    #[cfg(not(windows))]
    PageCall(PaneId, Call),
    Profile(polybrowser::ProfileId, bool),
    Remote(Epoch, String),
    Manage(super::remotes::Job),
    StartWorker(Epoch, ServerEntry),
    ForgetPassword(ServerId),
    RevokePassword(ServerId),
    Send(Epoch, Box<Work>),
    Startup(Epoch, PaneId, ChannelId, String),
    Background(Box<dyn FnOnce() -> Msg + Send>),
    ReadPixels(PaneId, std::sync::Arc<super::images::Batch>),
    Rows(PaneId, Damage),
    Focus(Win, PaneId),
    SaveComposer,
    SaveQuickTheme,
    SaveWorktrees,
    FocusField(String),
    FocusRow(String),
    Files(Epoch, FileJob),
    ResolveLink(std::sync::Arc<super::links::Candidate>),
    OpenLink(Box<muxy_app_core::opener::OpenRequest>, [f32; 2]),
    Dispatch(Box<Msg>),
    Pick(Win, Picker, Option<PathBuf>),
    CreateFolder(Win, PathBuf),
    Copy(String),
    Primary(PaneId),
    PastePrimary(PaneId, Epoch, ChannelId),
    Reveal(PathBuf),
    OpenLoginItems,
    Launch(PathBuf, String),
    Openers(Box<muxy_app_core::settings::OpenerSettings>),
    #[cfg(target_os = "macos")]
    Visibility(muxy_core::shortcuts::ShortcutId),
    Reload(Option<Call>),
    Modify(&'static str, Box<super::preferences::Change>),
    Preference(&'static str, String),
    ReloadTerminal,
    RefreshBindings,
    Reply(Call, Result<serde_json::Value, String>),
    Raise,
    Minimize,
    Zoom,
    ToggleFullScreen,
    Save(Edit),
    Appearance(Box<muxy_app_core::settings::Appearance>),
    DismissNotice,
    Timer(TimerKey, Option<Duration>),
    Trace(Snapshot),
    Quit,
    CancelQuit,
    RedrawShared,
    AnimateLayout,
    Activate(Win),
    OpenWindow(muxy_app_core::TabWindowId),
}

pub(crate) enum Damage {
    All,
    Rows(Vec<u16>),
    Growth(u64),
}

pub(crate) enum Then {
    Settings(Option<super::preferences::Category>),
    Moved(Vec<muxy_app_core::SessionMove>, Option<PaneId>),
    Enter(PaneId),
    Shown(Call, PaneId),
    ExtensionTab(Call, muxy_app_core::TabId),
    BrowserReply(Call, PaneId),
    Browser(PaneId, bool, bool),
    Quit,
    Detached(Vec<PaneId>),
    Start(PaneId, Size),
    Bound(Epoch, PaneId, Box<muxy_client::Attachment>),
    SaveOnly,
    Catalog(Epoch, muxy_app_core::LocalCatalog, Option<ServerId>),
    Restored(Epoch, Box<muxy_app_core::restore::RestorePlan>),
    Quick,
    Changed,
    Navigate(usize, Option<PaneId>),
    Project(Option<ServerId>),
    Added(ProjectId, ServerId),
    Layout(ServerId, Vec<PaneId>),
    Removed(ServerId),
    Import(Box<Settings>, Box<Settings>),
    Mutation(Epoch),
    Attach(Epoch, PaneId, Box<Work>),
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
    Reconnect(ServerId),
    Disconnect(ServerId),
    Stop(ServerId),
    Restart(ServerId),
    Remove(ServerId),
}

impl Epoch {
    pub(super) fn send(self, work: Work) -> Effect {
        Effect::Send(self, Box::new(work))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Opening {
    Selected,
    Background,
}

#[allow(dead_code, reason = "Workspace session commands")]
pub(crate) enum SessionCmd {
    Open(ProjectId, SessionId, Opening),
    Attach(PaneId, Size),
    Viewport(PaneId, crate::terminal::Frame, bool),
    Reclaim(PaneId),
    SelectOutput(PaneId, Option<isize>),
    Mouse(PaneId, super::mouse::Pointer, [f32; 4], rune::Mods),
    Input(PaneId, TerminalInput),
    Bytes(PaneId, Vec<u8>),
    Detach(PaneId),
    Close(PaneId),
    Restart(PaneId, bool),
    EndAll,
    Quit,
    Refresh(ProjectId),
}

#[allow(dead_code, reason = "The workspace dispatches project actions")]
pub(crate) enum ProjectCmd {
    Select(ProjectId),
    CopyPath(ProjectId),
    RevealPath(ProjectId),
    OpenFolders(Vec<PathBuf>),
    OpenFolder(PathBuf),
    Add(ServerId, PathBuf),
    CreateFolder(PathBuf),
    Edit(ProjectId, muxy_protocol::ProjectPatch),
    Move(ProjectId, ProjectId),
    Remove(ProjectId),
    Recovery,
    Restore(usize),
    Import(Box<muxy_desktop_core::backup::LegacyProjects>),
    Refresh,
    PickFolder,
    PickLogo(ProjectId),
}

#[allow(dead_code, reason = "Answered by the workspace prompts")]
pub(crate) enum Answer {
    Update(usize, bool),
    Name(String),
    Confirm,
    Checked,
    Cancel,
    Restore(usize),
}

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Project,
    Folder,
    Logo(ProjectId),
}
