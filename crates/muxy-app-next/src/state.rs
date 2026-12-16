mod active;
mod adoption;
mod attach;
mod catalog;
mod close;
mod close_check;
pub(crate) mod effects;
mod events;
pub(crate) mod messages;
mod pane_runtime;
mod projects;
mod reconnect;
mod servers;
pub(crate) mod tabs;
pub(crate) mod timers;
pub(crate) mod window;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use muxy_app_core::settings::{Settings, TerminalSettings};
use muxy_app_core::{AppError, AppState, PaneId, ProjectId, ServerId};
use muxy_core::tr;
use muxy_desktop_core::boot::{Boot, Work};
use muxy_protocol::{OperationId, ProjectSession, SessionId, SessionInfo};

use crate::desktop::Updates;
use effects::Runner;
use messages::{Changed, Effect, Epoch, Msg, Snapshot, Then};
use pane_runtime::{PaneRuntime, Screen};
use servers::Server;
use timers::{Clock, TimerKey};
use window::{CloseRequest, Win, WindowUi, sync_pane_focus};

pub(crate) struct S {
    pub(crate) state: AppState,
    settings: Settings,
    #[expect(
        dead_code,
        reason = "Terminal settings are applied when attaching panes"
    )]
    terminal: TerminalSettings,
    proxy: Option<muxy_app_core::settings::ProxySettings>,
    fresh_launch: bool,
    _composer: muxy_app_core::composer::ComposerStore,
    _stopped_in_background: bool,
    _show_onboarding: bool,
    servers: BTreeMap<ServerId, Server>,
    pending: HashMap<PaneId, Pending>,
    pane_runtime: HashMap<PaneId, PaneRuntime>,
    existing_sessions: HashMap<ProjectId, Listing>,
    pending_folders: Vec<PathBuf>,
    pending_remote: Option<RemoteIntent>,
    windows: HashMap<Win, WindowUi>,
    close_request: Option<CloseRequest>,
    flushing: HashSet<ServerId>,
    quitting: Quitting,
    pub(crate) problems: Problems,
}

#[expect(
    dead_code,
    reason = "Folder routing and Home share one pending remote destination"
)]
enum RemoteIntent {
    AddProject(ServerId),
    NewTab(ServerId),
    HomeTab(ServerId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[expect(
    dead_code,
    reason = "Quit continuations are installed with the close reducer"
)]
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
pub(crate) struct Problems {
    pub(crate) error: Option<String>,
    notice: Option<(String, Option<String>)>,
    pub(crate) configuration: Option<String>,
}

#[derive(Default)]
struct Catalog {
    pending: bool,
    dirty: u64,
    identified: bool,
    restore: Option<Vec<SessionInfo>>,
    replaying: bool,
    cancelling: HashSet<OperationId>,
    cleanup_failure: Option<String>,
}

impl S {
    pub(crate) fn new(boot: Boot, clock: Clock) -> (Self, Runner, Updates) {
        let local = Server::local();
        let model = Self {
            state: boot.state,
            settings: boot.settings,
            terminal: boot.terminal,
            proxy: muxy_app_core::settings::ProxySettings::load(
                &boot.state_path.with_file_name("proxy.toml"),
            )
            .ok()
            .flatten(),
            fresh_launch: boot.fresh,
            _composer: boot.composer,
            _stopped_in_background: boot.stopped_in_background,
            _show_onboarding: boot.show_onboarding,
            servers: BTreeMap::from([(ServerId::local(), local)]),
            pending: HashMap::new(),
            pane_runtime: HashMap::new(),
            existing_sessions: HashMap::new(),
            pending_folders: Vec::new(),
            pending_remote: None,
            windows: HashMap::from([(Win::Main, WindowUi::default())]),
            close_request: None,
            flushing: HashSet::new(),
            quitting: Quitting::Idle,
            problems: Problems {
                configuration: boot.import_message,
                ..Problems::default()
            },
        };
        let runner = Runner::new(
            boot.state_path,
            boot.work,
            boot.workers,
            clock,
            model.proxy.as_ref(),
        );
        (model, runner, boot.updates)
    }

    fn transact(
        &mut self,
        then: Then,
        edit: impl FnOnce(&mut AppState) -> Result<(), AppError>,
        effects: &mut Vec<Effect>,
    ) {
        let mut next = Box::new(self.state.clone());
        match edit(&mut next) {
            Ok(()) => effects.push(Effect::Save(next, then)),
            Err(error) => {
                if matches!(then, Then::Quit) {
                    self.cancel_quit(effects);
                }
                self.fail(error.to_string(), effects);
            }
        }
    }

    fn sync_visible(&mut self, effects: &mut Vec<Effect>) {
        if let Some(r) = self
            .close_request
            .take_if(|r| r.panes.iter().any(|&p| self.state.pane_tab(p).is_none()))
            && let Some(ui) = self.windows.get_mut(&r.window)
        {
            ui.prompt.take_if(|(key, _)| Some(*key) == r.dialog);
        }
        self.settle_selection();
        self.existing_sessions
            .retain(|&id, _| self.state.project(id).is_some());
        self.sync_references(effects);
        self.refresh_sessions(effects);
        self.sync_screens(effects);
        effects.push(Effect::RedrawShared);
    }

    fn save(&self) -> Effect {
        Effect::Save(Box::new(self.state.clone()), Then::SaveOnly)
    }

    fn fail(&mut self, message: String, effects: &mut Vec<Effect>) {
        self.problems.error = Some(message);
        effects.push(Effect::RedrawShared);
    }
}

fn update(s: &mut S, msg: Msg) -> Vec<Effect> {
    let mut effects = Vec::new();
    let changed = reduce(s, msg, &mut effects);
    sync_pane_focus(s, &changed, &mut effects);
    update_worktree_switcher(s, &changed, &mut effects);
    schedule_extension_events(s, &changed, &mut effects);
    sync_onboarding(s, &changed, &mut effects);
    effects
}

fn update_worktree_switcher(_: &mut S, _: &Changed, _: &mut Vec<Effect>) {}
fn schedule_extension_events(_: &mut S, _: &Changed, _: &mut Vec<Effect>) {}
fn sync_onboarding(_: &mut S, _: &Changed, _: &mut Vec<Effect>) {}

fn reduce(s: &mut S, msg: Msg, effects: &mut Vec<Effect>) -> Changed {
    match msg {
        Msg::Start => {
            s.sync_visible(effects);
            effects.push(s.save());
            effects.push(Effect::diagnostics_timer());
            s.start_servers(effects);
            return Changed::Focus;
        }
        Msg::Project(win, cmd) => {
            s.project_command(win, cmd, effects);
            return Changed::Focus;
        }
        Msg::Tab(win, cmd) => s.tab_command(win, cmd, effects),
        Msg::Answer(win, key, answer) => {
            s.answer(win, key, answer, effects);
            return Changed::Focus;
        }
        Msg::DismissProblem => s.problems.error = None,
        Msg::Picked(win, picker, result) => s.picked(win, picker, result, effects),
        Msg::Session(win, cmd) => s.session_command(win, cmd, effects),
        Msg::StartupFailed(epoch, pane, command) => {
            if s.state.set_startup_command(pane, &command).is_ok() {
                effects.push(s.save());
            }
            s.disconnect(epoch.server, effects);
            s.fail(
                tr!("The server connection worker stopped").into_owned(),
                effects,
            );
        }
        Msg::Server(cmd) => s.server_command(cmd, effects),
        Msg::Timer(TimerKey::Retry(id)) => s.retry_now(id, effects),
        Msg::WorkerReady(epoch, result) => s.worker_ready(epoch, result, effects),
        Msg::SendFailed(epoch, work) => {
            if let Some(server) = s.server(epoch) {
                server.worker_available = false;
                s.disconnect(epoch.server, effects);
                if matches!(*work, Work::Flush | Work::EndAll(_)) {
                    if epoch.server.is_local() {
                        s.cancel_quit(effects);
                    } else {
                        s.flushed(epoch, effects);
                    }
                }
                s.server_problem(
                    epoch.server,
                    tr!("The server connection worker stopped").to_string(),
                    effects,
                );
            }
        }
        Msg::Boot(epoch, update) => {
            s.receive(epoch, *update, effects);
            return Changed::Focus;
        }
        Msg::Client(epoch, event) => s.receive_event(epoch, event, effects),
        Msg::Window(win, cmd) => return window::window(s, win, cmd, effects),
        Msg::Timer(TimerKey::Save) => effects.push(s.save()),
        Msg::Timer(TimerKey::Diagnostics) => {
            effects.push(Effect::Trace(Snapshot {
                project: s.state.current_project_id(),
                active: s.windows.get(&Win::Main).and_then(WindowUi::focused_pane),
            }));
            effects.push(Effect::diagnostics_timer());
        }
        Msg::Stored(candidate, then, Ok(())) => {
            return stored(s, *candidate, then, effects);
        }
        Msg::Stored(_, then, Err(error)) => {
            if matches!(then, Then::Quit) {
                s.cancel_quit(effects);
            }
            if let Then::Bound(epoch, _, a) = &then {
                effects.push(epoch.send(Work::Detach(a.terminal.channel())));
            }
            if let Then::Catalog(epoch, ..) = then
                && epoch.server.is_local()
            {
                s.refresh_unidentified(effects);
            }
            s.fail(tr!("Could not save tabs: %@", error).to_string(), effects);
        }
    }
    Changed::None
}

fn stored(s: &mut S, candidate: AppState, then: Then, effects: &mut Vec<Effect>) -> Changed {
    if matches!(then, Then::SaveOnly) {
        return Changed::None;
    }
    if let Then::Catalog(epoch, _, Some(alias)) = then {
        s.retire(alias, effects);
        s.forget_listings(epoch.server);
    }
    let previous = std::mem::replace(&mut s.state, candidate);
    match then {
        Then::SaveOnly => {}
        Then::Quit => effects.push(Effect::Quit),
        Then::Changed => s.sync_visible(effects),
        Then::Project(connect) => s.project_saved(&previous, connect, effects),
        Then::Removed(id) => {
            s.project_saved(&previous, None, effects);
            s.discard_pending(id, effects);
        }
        Then::Import(current, _) => {
            s.settings = *current;
            s.project_saved(&previous, None, effects);
        }
        Then::Catalog(epoch, outcome, alias) => {
            s.catalog_saved(
                epoch,
                outcome,
                alias,
                previous.server_identity(epoch.server).is_none(),
                effects,
            );
        }
        Then::Mutation(epoch) => {
            if previous.removed_projects() != s.state.removed_projects() {
                for ui in s.windows.values_mut() {
                    ui.prompt
                        .take_if(|(_, p)| matches!(p, projects::Prompt::Recovery));
                }
            }
            if s.state.project_intents(epoch.server).is_empty() {
                s.refresh_catalog(epoch, effects);
            } else {
                s.replay(epoch.server, effects);
            }
        }
        Then::Restored(epoch, plan) => s.restored(epoch, *plan, effects),
        Then::Bound(owner, pane, attachment) => s.bound(
            owner,
            pane,
            *attachment,
            previous.startup_command(pane),
            effects,
        ),
        Then::Detached(panes) => {
            for pane in panes {
                if let Some(p) = s.pending.get_mut(&pane) {
                    p.detached = true;
                }
            }
            s.sync_visible(effects);
        }
        Then::Start(pane, size) => {
            s.sync_visible(effects);
            if let Some(id) = s.state.pane_server(pane) {
                s.connect(id, Work::Connect, effects);
                s.discard_pending(id, effects);
                effects.push(Effect::attach(pane, size));
            }
        }
        Then::Cleanup(id) => s.discard_pending(id, effects),
        Then::Attach(owner, pane, work) => {
            s.pending.insert(pane, Pending::new(owner, Request::Attach));
            effects.push(Effect::Send(owner, work));
        }
        Then::Cleaned(id) => s.settle_cleanup(id),
    }

    Changed::Focus
}

#[cfg(test)]
mod tests;
