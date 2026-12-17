mod active;
pub(crate) mod activity;
mod adoption;
pub(crate) mod agents;
pub(crate) mod alerts;
mod attach;
mod banners;
pub(crate) mod composer;
pub(crate) mod quick;
use banners::Problems;
mod browser;
mod catalog;
mod chrome;
mod close;
mod close_check;
mod command_palette;
mod commands;
pub(crate) mod effects;
mod events;
pub(crate) mod extensions;
pub(crate) mod find;
pub(crate) mod floating;
pub(crate) mod font_picker;
mod git;
mod images;
pub(crate) mod input;
mod layouts;
pub(crate) mod links;
mod logo;
pub(crate) mod messages;
pub(crate) mod mouse;
pub(crate) mod moves;
mod native_modal;
mod onboarding;
mod pane_runtime;
mod paths;
mod preferences;
mod project_icons;
mod projects;
pub(crate) mod proxy;
mod reconnect;
mod remote;
pub(crate) mod remotes;
mod scroll;
mod scrollbar;
pub(crate) mod selection;
mod servers;
mod session_links;
pub(crate) mod shortcut_hints;
pub(crate) mod sidebar;
pub(crate) mod sidebar_peek;
mod socket;
pub(crate) mod tabs;
pub(crate) mod timers;
pub(crate) mod tips;
mod updates;
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(
    unsafe_code,
    reason = "AppKit event monitoring and GTK-thread WebKit hosting"
)]
pub(crate) mod webview;
pub(crate) mod window;
mod worktrees;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use muxy_app_core::settings::{ProxySettings, Settings, TerminalSettings};
use muxy_app_core::{AppError, AppState, PaneId, ProjectId, ServerId};
use muxy_core::tr;
use muxy_desktop_core::boot::{Boot, Work};
use muxy_protocol::{OperationId, ProjectSession, SessionId, SessionInfo};

use crate::desktop::Updates;
use effects::Runner;
use messages::{Changed, EditError, Effect, Epoch, Msg, Snapshot, Then};
use pane_runtime::{PaneRuntime, Screen};
use servers::Server;
use timers::{Clock, TimerKey};
use window::{CloseRequest, Win, WindowUi, sync_pane_focus};

type Effects = Vec<Effect>;
type Reply<T> = Result<T, muxy_client::ClientError>;

pub(crate) struct S {
    pub(crate) state: AppState,
    pub(crate) browsers: HashMap<PaneId, browser::Info>,
    pub(crate) settings: Settings,
    pub(crate) host: extensions::Host,
    pub(crate) extensions: muxy_app_core::extensions::Registry,
    pub(crate) gesture: Option<crate::view::move_drag::Gesture>,
    pub(crate) floats: floating::Floats,
    foreground: Win,
    history: crate::navigation::Navigation,
    pub(crate) items: Vec<crate::view::rail::Item>,
    pub(crate) extension_updates: usize,
    pub(crate) apps: Vec<muxy_desktop_core::opener::ProjectApp>,
    pub(crate) app_icons: HashMap<String, rune::Pixels>,
    icons: project_icons::Icons,
    pub(crate) agents: agents::Agents,
    pub(crate) sidebar: sidebar::Sidebar,
    pub(crate) capabilities: muxy_core::capability::Capabilities,
    pub(crate) terminal: TerminalSettings,
    themes: command_palette::themes::Themes,
    preferences: preferences::Session,
    local_settings: preferences::Local,
    backup: preferences::Backup,
    frame_time: f64,
    system_dark: Option<bool>,
    blink: Option<(PaneId, muxy_protocol::Cursor)>,
    pub(crate) cursor_opacity: rune::Live<f32>,
    pub(crate) proxy: Option<ProxySettings>,
    pub(crate) proxy_form: Option<Box<proxy::Form>>,
    proxy_error: Option<String>,
    pending_git: HashMap<ProjectId, git::Pending>,
    installed_ai: Vec<muxy_desktop_core::ai::Provider>,
    running_ai: HashMap<ProjectId, String>,
    select_child: Option<(Epoch, ProjectId, Option<ProjectId>)>,
    layouts: layouts::Layouts,
    pub(crate) status: chrome::Status,
    pub(crate) updates: updates::Updater,
    fresh_launch: bool,
    alerts: alerts::Alerts,
    pub(crate) quick: quick::Quick,
    composer: composer::Composer,
    stopped_in_background: bool,
    pairing: remotes::Pairing,
    settings_path: PathBuf,
    phone: onboarding::phone::Phone,
    offers: onboarding::offers::Offers,
    tour: Option<onboarding::Tour>,
    servers: BTreeMap<ServerId, Server>,
    pending: HashMap<PaneId, Pending>,
    pane_runtime: HashMap<PaneId, PaneRuntime>,
    pub(crate) bells: HashSet<PaneId>,
    existing_sessions: HashMap<ProjectId, Listing>,
    link: Option<session_links::Link>,
    paths: paths::Paths,
    folder_search: muxy_desktop_core::picker::search::SearchService,
    pending_folders: Vec<PathBuf>,
    pending_remote: Option<RemoteIntent>,
    pub(crate) windows: HashMap<Win, WindowUi>,
    close_request: Option<CloseRequest>,
    flushing: HashSet<ServerId>,
    quitting: Quitting,
    pub(crate) hints: shortcut_hints::Hints,
    tips: tips::Tips,
    pub(crate) problems: Problems,
}

enum RemoteIntent {
    AddProject(ServerId),
    NewTab(ServerId),
    HomeTab(ServerId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Quitting {
    Idle,
    Preserve,
    EndAll,
    Update,
}

struct Pending {
    owner: Epoch,
    kind: Request,
    detached: bool,
}

impl Pending {
    fn new(owner: Epoch, kind: Request) -> Self {
        Self {
            owner,
            kind,
            detached: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Request {
    Attach,
    EndReason(SessionId),
    Saved(SessionId),
}

#[derive(Default)]
struct Listing {
    pending: bool,
    revision: Option<u64>,
    entries: Vec<ProjectSession>,
    error: Option<String>,
}

#[derive(Default)]
struct Catalog {
    scans: HashMap<ProjectId, bool>,
    pending: bool,
    dirty: u64,
    identified: bool,
    restore: Option<Vec<SessionInfo>>,
    replaying: bool,
    cancelling: HashSet<OperationId>,
    cleanup_failure: Option<String>,
}

impl S {
    pub(crate) fn window_ui(&mut self, win: Win) -> &mut WindowUi {
        self.windows.entry(win).or_default()
    }
    pub(crate) fn new(boot: Boot, clock: Clock) -> (Self, Runner, Updates) {
        let local = Server::local();
        let (proxy, proxy_error) =
            match ProxySettings::load(&boot.state_path.with_file_name("proxy.toml")) {
                Ok(saved) => (saved, None),
                Err(error) => (None, Some(error.to_string())),
            };
        let path = boot.state_path;
        let runner = Runner::new(path, boot.work, boot.workers, clock, proxy.as_ref());
        let mut model = Self {
            folder_search: muxy_desktop_core::picker::search::SearchService::new(),
            gesture: None,
            state: boot.state,
            browsers: HashMap::new(),
            settings: boot.settings,
            host: extensions::Host::default(),
            extensions: runner
                .state_path
                .parent()
                .map(muxy_app_core::extensions::Registry::load)
                .unwrap_or_default(),
            foreground: Win::Main,
            floats: floating::Floats::default(),
            history: crate::navigation::Navigation::default(),
            items: Vec::new(),
            extension_updates: 0,
            apps: Vec::new(),
            app_icons: HashMap::new(),
            icons: project_icons::Icons::default(),
            agents: agents::Agents::new(),
            sidebar: sidebar::Sidebar::default(),
            capabilities: crate::commands::backends(),
            themes: command_palette::themes::custom(&runner.state_path.with_file_name("themes")),
            preferences: preferences::Session::default(),
            local_settings: preferences::Local::default(),
            backup: preferences::Backup::default(),
            terminal: boot.terminal,
            frame_time: 0.0,
            system_dark: None,
            blink: None,
            cursor_opacity: rune::Live::new(1.0),
            proxy,
            proxy_error,
            proxy_form: None,
            pending_git: HashMap::new(),
            installed_ai: muxy_desktop_core::ai::Provider::installed(),
            running_ai: HashMap::new(),
            select_child: None,
            layouts: layouts::Layouts::default(),
            status: chrome::Status::default(),
            updates: updates::Updater::new(&runner.state_path),
            fresh_launch: boot.fresh,
            alerts: alerts::Alerts::default(),
            quick: quick::Quick::default(),
            composer: composer::Composer::new(boot.composer),
            stopped_in_background: boot.stopped_in_background,
            pairing: remotes::Pairing::default(),
            settings_path: runner.state_path.with_file_name("settings.toml"),
            phone: onboarding::phone::Phone::default(),
            offers: onboarding::offers::Offers::default(),
            tour: boot.show_onboarding.then(onboarding::Tour::default),
            servers: BTreeMap::from([(ServerId::local(), local)]),
            pending: HashMap::new(),
            pane_runtime: HashMap::new(),
            bells: HashSet::new(),
            existing_sessions: HashMap::new(),
            link: None,
            paths: paths::Paths::default(),
            pending_folders: Vec::new(),
            pending_remote: None,
            windows: HashMap::from([(Win::Main, WindowUi::default())]),
            close_request: None,
            flushing: HashSet::new(),
            quitting: Quitting::Idle,
            hints: shortcut_hints::Hints::default(),
            tips: tips::Tips::default(),
            problems: Problems {
                configuration: boot.import_message,
                ..Problems::default()
            },
        };
        model.register_windows(&mut Vec::new());
        (model, runner, boot.updates)
    }

    fn register_windows(&mut self, out: &mut Effects) {
        self.windows.retain(|win,_| !matches!(win,Win::Tab(id) if self.state.tab_window(*id).is_none_or(|t| t.2.is_floating())));
        for (_, _, window) in self.state.tab_windows().filter(|w| !w.2.is_floating()) {
            self.windows.entry(Win::Tab(window.id)).or_insert_with(|| {
                out.push(Effect::OpenWindow(window.id));
                WindowUi::default()
            });
        }
    }

    fn sync_visible(&mut self, out: &mut Effects) {
        self.register_windows(out);
        self.sync_quick(out);
        if let Some(r) = self
            .close_request
            .take_if(|r| r.panes.iter().any(|&p| self.state.pane(p).is_none()))
            && let Some(ui) = self.windows.get_mut(&r.window)
        {
            ui.prompts.retain(|(key, _)| Some(*key) != r.dialog);
        }
        self.settle_selection(out);
        self.sync_floats();
        if let Some(location) = self.location() {
            self.history.record(location);
        }
        self.sync_status(out);
        self.sync_agents(out);
        self.sync_icons(out);
        self.existing_sessions
            .retain(|&id, _| self.state.project(id).is_some());
        self.sync_references(out);
        self.refresh_sessions(out);
        self.sync_screens(out);
        out.push(Effect::RedrawShared);
    }

    fn fail(&mut self, message: impl Into<String>, out: &mut Effects) {
        self.problems.set_error(Some(message.into()));
        out.push(Effect::RedrawShared);
    }
}

impl Effect {
    fn save() -> Self {
        Self::edit(|_| Ok(Then::SaveOnly))
    }

    fn edit(edit: impl FnOnce(&mut AppState) -> Result<Then, EditError> + 'static) -> Self {
        Self::Save(Box::new(edit))
    }
}

fn transact(
    out: &mut Effects,
    then: Then,
    edit: impl FnOnce(&mut AppState) -> Result<(), AppError> + 'static,
) {
    out.push(Effect::edit(move |state| {
        if let Err(error) = edit(state) {
            return Err(if matches!(then, Then::Quit) {
                EditError::Quit(error.to_string())
            } else {
                error.into()
            });
        }
        Ok(then)
    }));
}

fn update(s: &mut S, msg: Msg) -> Effects {
    let mut out = Vec::new();
    let changed = reduce(s, msg, &mut out);
    if changed == Changed::Focus {
        s.sync_composer(&mut out);
        s.sync_alerts(&mut out);
        s.refresh_switchers();
    }
    if changed == Changed::Focus || s.close_request.is_some() {
        s.sync_tab_dialog(&mut out);
    }
    s.sync_onboarding(&mut out);
    sync_pane_focus(s, &changed, &mut out);
    s.sync_paths(&mut out);
    s.sync_blink(&mut out);

    s.poll_picker(&mut out);
    schedule_extension_events(s, &changed, &mut out);
    out
}

fn schedule_extension_events(s: &mut S, changed: &Changed, out: &mut Effects) {
    if matches!(changed, Changed::Focus) {
        s.extension_events(out);
    }
}

fn fire(s: &mut S, timer: TimerKey, out: &mut Effects) {
    match timer {
        #[cfg(unix)]
        TimerKey::Quick => s.quick_frame(out),
        TimerKey::Draft => s.flush_draft(out),
        TimerKey::Delivery => s.advance_delivery(out),
        TimerKey::PageClose(id) => s.resolve_close(id, false, out),
        TimerKey::Market => s.check_market(out),
        TimerKey::Consent(id) => s.expire_consent(id, out),
        TimerKey::Identity => s.find_identity(out),
        TimerKey::AppUpdates => s.check_updates(None, out),
        TimerKey::ServerUpdates => s.poll_update(out),
        TimerKey::ClientLink => s.expire_link(out),
        TimerKey::Pairing => s.expire_phone(out),
        TimerKey::Hints => s.reveal_hints(out),
        TimerKey::OfferTip => s.offer_tip(out),
        TimerKey::HideTip => s.tip_action(tips::Action::Dismiss, out),
        TimerKey::Notice => out.extend([Effect::DismissNotice, Effect::RedrawShared]),
        TimerKey::Icons(server) => s.retry_icons(server, out),
        TimerKey::Folders(win) => s.folder_search(win, out),
        TimerKey::FolderLoading(win) => s.folder_loading(win, out),
        TimerKey::Modal(win) => {
            if let Some(ui) = s.windows.get_mut(&win) {
                ui.flush_query();
            }
        }
        TimerKey::AgentSwitch => {
            s.agents.switching = None;
            out.push(Effect::RedrawShared);
        }
        TimerKey::AgentClock => s.agent_clock(out),
        TimerKey::Peek => s.peek_elapsed(out),
        TimerKey::Retry(id) => s.retry_now(id, out),
        TimerKey::Slide(id) => out.push(Effect::Rows(id, messages::Damage::Rows(Vec::new()))),
        TimerKey::Images(id) => s.refresh_images(id, out),
        TimerKey::Find(id) => s.refresh_find(id, out),
        TimerKey::Glide(id) => s.glide(id, out),
        TimerKey::Selection(id) => s.scroll_selection(id, out),
        TimerKey::Settle(id) => s.settle(id, out),
        TimerKey::Thumb(id) => s.hide_bar(id, out),
        TimerKey::Cursor => s.blink_cursor(out),
        TimerKey::Bell(id) => s.expire_bell(id, out),
        #[cfg(target_os = "macos")]
        TimerKey::Frame(win) => window::frame::settle(s, win, out),
        TimerKey::Save => out.push(Effect::save()),
        TimerKey::Diagnostics => {
            out.push(Effect::Trace(Snapshot {
                project: s.state.current_project_id(),
                active: s.windows.get(&Win::Main).and_then(WindowUi::focused_pane),
            }));
            out.push(Effect::diagnostics_timer());
        }
    }
}

fn changes_focus(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::Start
            | Msg::Modal(..)
            | Msg::Tour(_)
            | Msg::Route(_)
            | Msg::Remote(_)
            | Msg::Change(_)
            | Msg::Sidebar(_)
            | Msg::Server(_)
            | Msg::Project(..)
            | Msg::SettingsAgentReady(..)
            | Msg::ReviewUpdate(_)
            | Msg::Alert(..)
            | Msg::Answer(..)
            | Msg::Folders(..)
            | Msg::File(_)
            | Msg::Worktree(..)
            | Msg::Boot(..)
            | Msg::Tab(_, tabs::TabCmd::Rename(_) | tabs::TabCmd::Home(..))
    )
}

fn start(s: &mut S, out: &mut Effects) {
    s.refresh_extensions(out);
    if !cfg!(test) && !rune::is_headless() {
        s.check_market(out);
    }
    if std::mem::take(&mut s.stopped_in_background) {
        s.ask(Win::Main, projects::Prompt::Background);
    }
    s.sync_visible(out);
    s.agent_clock(out);
    out.push(Effect::Timer(
        TimerKey::OfferTip,
        Some(tips::FIRST_TIP_DELAY),
    ));
    out.push(Effect::save());
    out.push(Effect::diagnostics_timer());
    s.start_servers(out);
    s.start_updates(out);
}

fn edit_failed(s: &mut S, error: EditError, out: &mut Effects) {
    match error {
        EditError::Show(incoming, error) => {
            out.push(Effect::Reply(incoming, Err(error.clone())));
            s.fail(error, out);
        }
        EditError::Change(message) => s.fail(message, out),
        EditError::Quit(message) => {
            s.cancel_quit(out);
            s.fail(message, out);
        }
        EditError::Catalog(id, error) => s.catalog_failed(id, &error, out),
    }
}

fn reduce(s: &mut S, msg: Msg, out: &mut Effects) -> Changed {
    let focus = changes_focus(&msg);
    match msg {
        Msg::Start => start(s, out),
        Msg::History(result) => s.publish_history(*result, out),
        Msg::Agent(action) => s.agent(action, out),
        Msg::Scanned(epoch, root, scan) => s.scanned(epoch, root, scan, out),
        Msg::RetryPr => s.retry_pr(out),
        Msg::ProxyChanged => s.proxy_changed(out),
        Msg::ToggleRail => s.toggle_bar(None, out),
        Msg::Change(change) => (change.0)(s, out),
        Msg::Offer(reply) => s.offer_reply(reply, out),
        Msg::Tour(action) => s.tour_action(action, out),
        Msg::RemoteResult(epoch, r) => s.remote_result(epoch, r, out),
        Msg::Remote(action) => s.remote_action(action, out),
        Msg::Route(name) => s.placeholder(name, out),
        Msg::Launch(app) => s.launch(Some(&app), out),
        Msg::Openers(settings) => s.settings.openers = *settings,
        Msg::Folders(win, token, reply) => s.folder_reply(win, token, *reply, out),
        Msg::File(choice) => s.route_file(*choice, None, out),
        Msg::FileRule(previous, rule) => s.file_rule(previous.as_deref(), rule, out),
        Msg::Remember(win) => s.remember_file(win, out),
        Msg::LaunchFailed(error) => {
            s.apps.retain(|a| a.is_file_manager() || a.path.exists());
            s.fail(tr!("Could not open project: %@", error), out);
        }
        Msg::Request(incoming) => s.request(incoming, out),
        Msg::Modify(id, change) => out.push(Effect::Modify(id, change)),
        Msg::CheckUpdates(win) => s.check_updates(Some(win), out),
        Msg::ReviewUpdate(cancel) => s.update_action(cancel, out),
        Msg::SettingsAgents(win) => s.settings_agents(win, out),
        Msg::ChooseSettingsAgent(win, id) => s.choose_settings_agent(win, id, out),
        Msg::SettingsAgentReady(request, result) => request.finish(s, result, out),
        Msg::PresentDialogs => s.sync_tab_dialog(out),
        Msg::Alert(win, dialog) => {
            s.ask(win, projects::Prompt::Settings(dialog, None));
        }
        Msg::ClientChange(epoch, id, value) => {
            if s.server(epoch).is_some_and(|v| v.ready()) {
                s.preference(id, value, out);
            }
        }
        Msg::Preference(id, value) => s.preference(id, value, out),
        Msg::PreferenceSaved(id, result) => s.saved_setting(id, result, out),
        Msg::Reloaded(incoming, loaded) => s.reloaded(incoming, loaded, out),
        Msg::Open(link, folders) => s.opened(link, folders, out),
        Msg::Worktree(win, id, action) => s.worktree_action(win, id, action, out),
        Msg::Modal(win, event) => {
            if let Some(ui) = s.windows.get_mut(&win) {
                ui.modal_event(win, event, out);
            }
        }
        Msg::Palette(win, event) => s.palette_event(win, event, out),
        Msg::Command(win, command) => return s.command(win, command, out),
        Msg::Resolved(candidate, target) => s.resolved(&candidate, target, out),
        Msg::Icons(request, result) => s.icons_loaded(request, result, out),
        Msg::Pixels(id, batch, frames) => s.pixels(id, &batch, frames, out),
        Msg::Layouts(id) => s.open_layouts(id, out),
        Msg::Layout(event) => s.layout(event, out),
        Msg::Path(event) => s.path(event, out),
        Msg::Listed(tag, result) => s.paths.listed(tag, result, out),
        Msg::Paste(id, content) => s.paste(id, content, out),
        Msg::Uploaded(id, owner, paths) => s.uploaded(id, owner, paths, out),
        Msg::Find(id, event) => s.find(id, event, out),
        Msg::CustomCommand(win, id) => s.custom_command(win, &id, out),
        Msg::TerminalBinding(win, pane, action) => s.binding(win, pane, action, out),
        Msg::Sidebar(cmd) => s.sidebar_action(cmd, out),
        Msg::Project(win, cmd) => s.project_command(win, cmd, out),
        Msg::Tab(win, cmd) => s.tab_command(win, cmd, out),
        Msg::Answer(win, key, answer) => s.answer(win, key, answer, out),
        Msg::Modifiers(held) => s.modifiers(held, out),
        Msg::Tip(action) => s.tip_action(action, out),
        Msg::DismissProblem => s.problems.dismiss(),
        Msg::Logo(win, id, token, image) => s.loaded_logo(win, id, token, image, out),
        Msg::Picked(win, picker, result) => s.picked(win, picker, result, out),
        Msg::Session(win, cmd) => s.session_command(win, cmd, out),
        Msg::Server(cmd) => s.server_command(cmd, out),
        Msg::Timer(timer) => fire(s, timer, out),
        Msg::WorkerReady(epoch, result) => s.worker_ready(epoch, result, out),
        Msg::SendFailed(epoch, work, startup) => send_failed(s, epoch, &work, startup, out),
        Msg::Boot(epoch, update) => s.receive(epoch, *update, out),
        Msg::Client(epoch, event) => s.receive_event(epoch, event, out),
        Msg::Window(win, cmd) => return window::window(s, win, cmd, out),
        Msg::EditFailed(error) => edit_failed(s, error, out),
        Msg::Stored(next, then, Ok(())) => return stored(s, *next, then, out),
        Msg::Stored(_, then, Err(error)) => store_failed(s, then, &error, out),
    }
    if focus { Changed::Focus } else { Changed::None }
}

fn send_failed(
    s: &mut S,
    epoch: Epoch,
    work: &Work,
    startup: Option<(PaneId, String)>,
    out: &mut Effects,
) {
    if let Some(server) = s.server(epoch) {
        server.worker_available = false;
        if let Work::MoveSession(session, _) = *work {
            let origin = server.moving.remove(&session);
            S::undo_move(epoch, session, origin, out);
        }
        if let Some((pane, command)) = startup
            && s.state.set_startup_command(pane, &command).is_ok()
        {
            out.push(Effect::save());
        }
        s.disconnect(epoch.server, out);
        if matches!(
            *work,
            Work::Flush | Work::EndAll(_) | Work::PrepareUpdate { .. }
        ) {
            if epoch.server.is_local() {
                s.cancel_quit(out);
            } else {
                s.flushed(epoch, out);
            }
        }
        let msg = tr!("The server connection worker stopped");
        s.server_problem(epoch.server, msg.into_owned(), out);
    }
}

fn store_failed(s: &mut S, then: Then, error: &str, out: &mut Effects) {
    match then {
        Then::Shown(incoming, _)
        | Then::ExtensionTab(incoming, _)
        | Then::BrowserReply(incoming, _) => {
            out.push(Effect::Reply(incoming, Err("could not save tabs".into())));
        }
        Then::Quit => s.cancel_quit(out),
        Then::Bound(epoch, pane, a) => {
            if s.state.startup_command(pane).is_some() {
                out.push(Effect::save());
            }
            s.bound(epoch, pane, *a, None, out);
        }
        Then::Catalog(e, ..) if e.server.is_local() => s.refresh_unidentified(out),
        _ => {}
    }
    s.fail(tr!("Could not save tabs: %@", error), out);
}

impl S {
    fn retire_alias(&mut self, then: &Then, out: &mut Effects) {
        if let Then::Catalog(epoch, _, Some(alias)) = then {
            self.retire(*alias, out);
            self.forget_listings(epoch.server);
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "All save continuations run after the same atomic state change"
)]
fn stored(s: &mut S, candidate: AppState, then: Then, out: &mut Effects) -> Changed {
    if matches!(then, Then::SaveOnly) {
        return Changed::None;
    }
    s.browsers.retain(|id, _| {
        candidate
            .browser(*id)
            .zip(s.state.browser(*id))
            .is_some_and(|(new, old)| new.profile == old.profile)
    });
    s.retire_alias(&then, out);
    let previous = std::mem::replace(&mut s.state, candidate);
    if !matches!(then, Then::Attach(..) | Then::Bound(..)) {
        s.layout_transition(&previous, out);
    }
    match then {
        Then::SaveOnly => {}
        Then::Quit if s.quitting == Quitting::Update => s.prepare_update(out),
        Then::Quit => out.push(Effect::Quit),
        Then::Enter(pane) => {
            s.enter(Some(pane));
            s.sync_visible(out);
            s.send_switch(pane, out);
            out.push(Effect::Activate(s.foreground));
        }
        Then::Browser(id, focus, child) => {
            s.browsers.insert(
                id,
                browser::Info {
                    focus,
                    child,
                    ..Default::default()
                },
            );
            s.sync_visible(out);
        }
        Then::BrowserReply(call, id) => {
            s.sync_visible(out);
            #[cfg(not(windows))]
            if call.request.verb == "browser.navigate" {
                out.push(Effect::Page(id, webview::Action::Load));
            }
            if call.request.verb == "browser.open" {
                out.push(Effect::shown(call, id));
            } else {
                out.push(Effect::Reply(call, Ok(serde_json::Value::Null)));
            }
        }
        Then::ExtensionTab(call, tab) => {
            s.enter(None);
            s.project_saved(
                &previous,
                s.state.current_project().map(|p| p.server_id),
                out,
            );
            out.push(Effect::Reply(call, Ok(serde_json::json!(tab))));
        }
        Then::Shown(incoming, pane) => {
            if !muxy_app_core::browser::automation::flag(&incoming.request.args, "background") {
                s.enter(Some(pane));
            }
            s.sync_visible(out);
            out.push(Effect::shown(incoming, pane));
        }
        Then::Settings(page) => s.opened_settings(page, &previous, out),
        Then::Quick => s.show_quick(out),
        Then::Changed => s.sync_visible(out),
        Then::Moved(moves, pane) => {
            s.enter(pane);
            for m in moves {
                if let Some(p) = previous
                    .session_panes(m.server, m.session)
                    .find_map(|pane| previous.pane_project(pane))
                {
                    s.send_move(m, p.id, out);
                }
            }
            s.sync_visible(out);
        }
        Then::Navigate(index, pane) => s.arrive(&previous, index, pane, out),
        Then::Project(connect) => {
            s.enter(None);
            s.project_saved(&previous, connect, out);
        }
        Then::Added(project, server) => {
            s.enter(None);
            s.sidebar.first_scan.insert(project);
            let old = Box::new(s.settings.appearance.clone());
            s.settings.appearance.hidden_worktrees.insert(project);
            out.push(Effect::Appearance(old));
            s.project_saved(&previous, Some(server), out);
        }
        Then::Layout(id, panes) => {
            s.enter(None);
            s.project_saved(&previous, None, out);
            s.discard_pending(id, out);
            out.extend(panes.into_iter().map(|p| Effect::attach(p, s.size(p))));
        }
        Then::Removed(id) => {
            s.project_saved(&previous, None, out);
            s.discard_pending(id, out);
        }
        Then::Import(current, _) => {
            s.settings = *current;
            s.project_saved(&previous, None, out);
        }
        Then::Catalog(epoch, outcome, alias) => {
            let first = previous.server_identity(epoch.server).is_none();
            s.catalog_saved(epoch, outcome, alias, first, out);
        }
        Then::Mutation(epoch) => {
            if previous.removed_projects() != s.state.removed_projects() {
                for ui in s.windows.values_mut() {
                    ui.prompts
                        .retain(|(_, p)| !matches!(p, projects::Prompt::Recovery));
                }
            }
            if s.state.project_intents(epoch.server).is_empty() {
                s.refresh_catalog(epoch, out);
            } else {
                s.replay(epoch.server, out);
            }
        }
        Then::Restored(epoch, plan) => s.restored(epoch, *plan, out),
        Then::Bound(e, p, a) => s.bound(e, p, *a, previous.startup_command(p), out),
        Then::Detached(panes) => {
            for (id, pending) in &mut s.pending {
                pending.detached |= panes.contains(id);
            }
            s.sync_visible(out);
        }
        Then::Start(pane, size) => {
            s.sync_visible(out);
            if let Some(id) = s.state.pane_server(pane) {
                s.connect(id, Work::Connect, out);
                s.discard_pending(id, out);
                out.push(Effect::attach(pane, size));
            }
        }
        Then::Cleanup(id) => s.discard_pending(id, out),
        Then::Attach(owner, pane, work) => {
            s.pending.insert(pane, Pending::new(owner, Request::Attach));
            out.push(Effect::Send(owner, work));
        }
        Then::Cleaned(id) => s.settle_cleanup(id),
    }

    Changed::Focus
}

#[cfg(test)]
mod tests;
