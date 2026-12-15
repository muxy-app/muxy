pub(crate) mod effects;
pub(crate) mod messages;
pub(crate) mod timers;
pub(crate) mod window;

use std::collections::{BTreeMap, HashMap};

use muxy_app_core::settings::{Settings, TerminalSettings};
use muxy_app_core::{AppState, ServerId};
use muxy_client::ClientError;
use muxy_core::tr;
use muxy_desktop_core::boot::{Boot, Work};
use muxy_protocol::{CatalogPage, Feature, ServerInfo, SessionInfo, UnreadableFile};

use crate::desktop::Updates;
use effects::Runner;
use messages::{Changed, Effect, Epoch, Msg, Snapshot, Then};
use timers::{Clock, TimerKey};
use window::{Win, WindowUi, sync_pane_focus};

pub(crate) struct S {
    pub(crate) state: AppState,
    settings: Settings,
    #[expect(
        dead_code,
        reason = "Terminal settings and launch data survive until restore and onboarding"
    )]
    terminal: TerminalSettings,
    #[expect(dead_code, reason = "Home creation follows session restore")]
    fresh_launch: bool,
    _composer: muxy_app_core::composer::ComposerStore,
    _stopped_in_background: bool,
    _show_onboarding: bool,
    servers: BTreeMap<ServerId, Server>,
    windows: HashMap<Win, WindowUi>,
    pub(crate) problems: Problems,
}

#[derive(Default)]
pub(crate) struct Problems {
    pub(crate) error: Option<String>,
    pub(crate) configuration: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
enum ConnectionState {
    Connecting,
    Ready,
    #[default]
    Disconnected,
}

#[derive(Default)]
struct Server {
    generation: u64,
    connection: ConnectionState,
    worker_available: bool,
    info: Option<ServerInfo>,
    features: Vec<Feature>,
    error: Option<String>,
    catalog: Catalog,
}

#[derive(Default)]
struct Catalog {
    pending: bool,
    dirty: u64,
    identified: bool,
    restore: Option<Vec<SessionInfo>>,
}

impl S {
    pub(crate) fn new(boot: Boot, clock: Clock) -> (Self, Runner, Updates) {
        let local = Server {
            generation: 1,
            connection: ConnectionState::Connecting,
            worker_available: true,
            ..Server::default()
        };
        let model = Self {
            state: boot.state,
            settings: boot.settings,
            terminal: boot.terminal,
            fresh_launch: boot.fresh,
            _composer: boot.composer,
            _stopped_in_background: boot.stopped_in_background,
            _show_onboarding: boot.show_onboarding,
            servers: BTreeMap::from([(ServerId::local(), local)]),
            windows: HashMap::from([(Win::Main, WindowUi::default())]),
            problems: Problems {
                configuration: boot.import_message,
                ..Problems::default()
            },
        };
        let runner = Runner::new(boot.state_path, boot.work, boot.workers, clock);
        (model, runner, boot.updates)
    }

    pub(crate) fn epochs(&self) -> impl Iterator<Item = Epoch> {
        self.servers.iter().map(|(&server, runtime)| Epoch {
            server,
            generation: runtime.generation,
        })
    }

    fn server(&mut self, epoch: Epoch) -> Option<&mut Server> {
        self.servers
            .get_mut(&epoch.server)
            .filter(|server| server.generation == epoch.generation)
    }

    fn refresh_catalog(&mut self, epoch: Epoch, effects: &mut Vec<Effect>) {
        if epoch.server.is_local()
            && let Some(server) = self.server(epoch)
            && server.connection == ConnectionState::Ready
            && !server.catalog.pending
        {
            server.catalog.pending = true;
            effects.push(Effect::Send(epoch, Box::new(Work::ReadCatalog)));
        }
    }

    fn catalog(
        &mut self,
        epoch: Epoch,
        result: Result<CatalogPage, ClientError>,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        server.catalog.pending = false;
        let page = match result {
            Ok(page) => page,
            Err(ClientError::Disconnected) => return,
            Err(error) => {
                self.fail(
                    tr!("Could not refresh projects: %@", error.to_string()).to_string(),
                    effects,
                );
                return;
            }
        };
        let kept = server
            .info
            .as_ref()
            .is_some_and(|info| info.unreadable.iter().any(UnreadableFile::is_catalog));
        let catalog = &mut server.catalog;
        if self
            .state
            .server_identity(id)
            .is_some_and(|known| known != page.server)
        {
            catalog.dirty = 0;
        } else if page.revision < self.state.catalog_revision(id) {
            return;
        }
        if page.revision < catalog.dirty
            || self
                .state
                .provisional_alias(page.server)
                .is_some_and(|alias| self.state.catalog_revision(alias) > page.revision)
        {
            self.refresh_catalog(epoch, effects);
            return;
        }
        let mut next = Box::new(self.state.clone());
        match next.apply_local_catalog(&page, kept) {
            Ok(_) => effects.push(Effect::Save(next, Then::Catalog(epoch))),
            Err(error) => self.fail(error.to_string(), effects),
        }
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
            effects.push(s.save());
            effects.push(Effect::diagnostics_timer());
            for entry in &s.settings.servers {
                let server = entry.id;
                s.servers.insert(server, Server::default());
                let epoch = Epoch {
                    server,
                    generation: 0,
                };
                effects.push(Effect::StartWorker(epoch, entry.clone()));
            }
            return Changed::Focus;
        }
        Msg::WorkerReady(epoch, result) => s.worker_ready(epoch, result, effects),
        Msg::SendFailed(epoch, _work) => {
            if let Some(server) = s.server(epoch) {
                server.worker_available = false;
                s.disconnect(
                    epoch,
                    Some(tr!("The server connection worker stopped").to_string()),
                    effects,
                );
            }
        }
        Msg::Boot(epoch, update) => s.receive(epoch, *update, effects),
        Msg::Client(epoch, event) => s.receive_event(epoch, &event, effects),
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
            s.state = *candidate;
            if let Then::Catalog(epoch) = then
                && let Some(server) = s.server(epoch)
            {
                server.catalog.identified = true;
                effects.push(Effect::RedrawShared);
                return Changed::Focus;
            }
        }
        Msg::Stored(_, _, Err(error)) => {
            s.fail(tr!("Could not save tabs: %@", error).to_string(), effects);
        }
    }
    Changed::None
}

#[cfg(test)]
mod tests {
    mod timers;
}
