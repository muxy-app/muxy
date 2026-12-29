mod io;
#[cfg(all(test, unix))]
mod tests;
pub(crate) use io::{Attaching, Closing, Fetcher, InputWriter, Shared, View, lock};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use muxy_app_core::closing::{runs_program, sessions_ended_by_closing};
use muxy_app_core::{Direction, PaneId, failed_exit};
use muxy_client::{Client, ClientError, Start};
use muxy_protocol::wire::WireError;
use muxy_protocol::{
    CatalogPage, ChannelId, ErrorCode, ExitReason, MouseEvent, OperationId, ProjectId,
    ProjectSession, ServerPath, SessionId, Size,
};
use ratatui::layout::Rect;

use crate::input::Input;
use crate::state::{Discard, Result, State, Store};
use crate::target::{Target, hosting_session};

const POLL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
pub(crate) enum Action {
    Open(ProjectId),
    New(Option<Direction>),
    SelectTab(usize),
    SelectPane(ProjectId, PaneId),
    CycleTab(bool),
    Focus(Direction),
    CyclePane(bool),
    Resize(Direction),
    Ratio {
        first: PaneId,
        second: PaneId,
        ratio: f32,
    },
    Zoom,
    CheckClose,
    Close(PaneId),
    CheckCloseTab,
    CloseTab(PaneId),
    MoveTab {
        pane: PaneId,
        forward: bool,
    },
    RenameTab {
        pane: PaneId,
        title: Option<String>,
    },
    Existing(ProjectSession),
    ListSessions,
    Detach,
    Input(Input),
    Mouse(ChannelId, MouseEvent),
}

pub(crate) struct Worker {
    pub shared: Arc<Mutex<Shared>>,
    pub input: Arc<InputWriter>,
    pub history: Fetcher,
    pub viewport: Arc<Mutex<Rect>>,
    sender: SyncSender<Action>,
    stop: Arc<AtomicBool>,
    connection: Arc<Mutex<Option<Client>>>,
    thread: Option<JoinHandle<()>>,
    ordered: Arc<AtomicUsize>,
    queued_bytes: Arc<AtomicUsize>,
}

impl Worker {
    pub(crate) fn start(
        target: Target,
        first: Option<Client>,
        viewport: Rect,
        open: Option<ProjectId>,
    ) -> Result<Self> {
        let mut initial = Shared::default();
        target.describe().clone_into(&mut initial.server);
        let shared = Arc::new(Mutex::new(initial));
        let input = Arc::new(InputWriter::new(Arc::clone(&shared))?);
        let history = Fetcher::new(Arc::clone(&shared))?;
        let ordered = Arc::new(AtomicUsize::new(0));
        let queued_bytes = Arc::new(AtomicUsize::new(0));
        let viewport = Arc::new(Mutex::new(viewport));
        let stop = Arc::new(AtomicBool::new(false));
        let connection = Arc::new(Mutex::new(None));
        let (sender, receiver) = mpsc::sync_channel(1024);
        let mut core = Core {
            target,
            shared: Arc::clone(&shared),
            viewport: Arc::clone(&viewport),
            stop: Arc::clone(&stop),
            connection: Arc::clone(&connection),
            store: None,
            opening: open,
            references: None,
            acknowledged: BTreeSet::new(),
            input: Arc::clone(&input),
            ordered: Arc::clone(&ordered),
            queued_bytes: Arc::clone(&queued_bytes),
        };
        let worker = thread::Builder::new()
            .name("muxy-tui-requests".into())
            .spawn(move || {
                core.run(first, &receiver);
                lock(&core.shared).exit.get_or_insert(Ok(()));
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            shared,
            input,
            history,
            viewport,
            sender,
            stop,
            connection,
            thread: Some(worker),
            ordered,
            queued_bytes,
        })
    }

    pub(crate) fn send(&self, action: Action) -> Result {
        if !matches!(action, Action::Detach)
            && lock(&self.shared)
                .client
                .as_ref()
                .is_none_or(|client| !client.is_connected())
        {
            return Err("Server is disconnected; the action was not applied".into());
        }
        let action = if let Action::SelectTab(index) = action {
            let shared = lock(&self.shared);
            let (project, pane) = shared
                .state
                .as_ref()
                .and_then(|state| state.tab_selection(index))
                .ok_or("Tab is no longer available")?;
            Action::SelectPane(project, pane.ok_or("Tab has no pane")?)
        } else {
            action
        };
        let ordered = !matches!(action, Action::ListSessions);
        let bytes = match &action {
            Action::Input(input) => input.length(),
            _ => 0,
        };
        self.queued_bytes
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count
                    .checked_add(bytes)
                    .filter(|count| *count <= 16 * muxy_protocol::MAX_INPUT)
            })
            .map_err(|_| "Input buffer is full; wait before sending more text")?;
        if ordered {
            self.ordered.fetch_add(1, Ordering::AcqRel);
        }
        if self.sender.try_send(action).is_err() {
            if ordered {
                self.ordered.fetch_sub(1, Ordering::AcqRel);
            }
            self.queued_bytes.fetch_sub(bytes, Ordering::AcqRel);
            return Err("TUI is busy; wait for the pending action".into());
        }
        Ok(())
    }

    pub(crate) fn mouse(&self, channel: ChannelId, event: MouseEvent) -> Result {
        if self.ordered.load(Ordering::Acquire) > 0 {
            return self.send(Action::Mouse(channel, event));
        }
        let Some(client) = lock(&self.shared).client.clone() else {
            return Ok(());
        };
        self.input.mouse(client, channel, event)
    }

    pub(crate) fn typing(&self, input: Input) -> Result {
        if self.ordered.load(Ordering::Acquire) > 0 {
            return self.send(Action::Input(input));
        }
        send_input(&self.shared, &self.input, input)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(client) = lock(&self.connection).take() {
            client.disconnect();
        }
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

enum Failure {
    Lost(ClientError),
    Final(String),
}

impl From<ClientError> for Failure {
    fn from(error: ClientError) -> Self {
        match error {
            ClientError::Disconnected
            | ClientError::Timeout
            | ClientError::Io(_)
            | ClientError::Wire(WireError::Io(_)) => Self::Lost(error),
            error => Self::Final(error.to_string()),
        }
    }
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Self::Final(error)
    }
}

struct Core {
    target: Target,
    shared: Arc<Mutex<Shared>>,
    viewport: Arc<Mutex<Rect>>,
    stop: Arc<AtomicBool>,
    connection: Arc<Mutex<Option<Client>>>,
    store: Option<Store>,
    opening: Option<ProjectId>,
    references: Option<(u64, Vec<SessionId>)>,
    acknowledged: BTreeSet<u64>,
    input: Arc<InputWriter>,
    ordered: Arc<AtomicUsize>,
    queued_bytes: Arc<AtomicUsize>,
}

impl Core {
    fn run(&mut self, mut first: Option<Client>, requests: &Receiver<Action>) {
        let mut failures = 0;
        while !self.stop.load(Ordering::Acquire) {
            let client = if let Some(client) = first.take() {
                client
            } else {
                self.message(&format!("Connecting to {}…", self.target.describe()));
                match self.connect(requests) {
                    Some(Ok(client)) => client,
                    Some(Err(error)) if !error.recoverable() => {
                        self.fail(error.to_string());
                        break;
                    }
                    Some(Err(error)) => {
                        failures += 1;
                        if self.back_off(requests, error, failures) {
                            continue;
                        }
                        break;
                    }
                    None => break,
                }
            };
            *lock(&self.connection) = Some(client.clone());
            let reader = match io::reader(client.clone(), Arc::clone(&self.shared)) {
                Ok(reader) => reader,
                Err(error) => {
                    self.message(&error);
                    break;
                }
            };
            let result = self.connected(&client, requests);
            client.disconnect();
            let _ = reader.join();
            if self.store.is_some()
                && let Err(error) = self.remember_folders()
            {
                self.message(&error);
            }
            lock(&self.shared).disconnected();
            *lock(&self.connection) = None;
            match result {
                Ok(true) => break,
                Ok(false) => failures = 0,
                Err(Failure::Lost(error)) => {
                    failures += 1;
                    if !self.back_off(requests, error, failures) {
                        break;
                    }
                }
                Err(Failure::Final(error)) => {
                    self.fail(error);
                    break;
                }
            }
        }
    }

    fn back_off(&self, requests: &Receiver<Action>, error: ClientError, failures: usize) -> bool {
        self.message(&self.target.explain(error).to_string());
        self.pause(requests, self.target.retry_delay(failures))
    }

    fn fail(&self, error: String) {
        let mut shared = lock(&self.shared);
        shared.message.clone_from(&error);
        shared.exit = Some(Err(error));
    }

    fn connect(
        &self,
        requests: &Receiver<Action>,
    ) -> Option<std::result::Result<Client, ClientError>> {
        let (sender, connected) = mpsc::sync_channel(1);
        let target = self.target.clone();
        let spawned = thread::Builder::new()
            .name("muxy-tui-connect".into())
            .spawn(move || {
                let _ = sender.send(target.connect(Start::IfNeeded));
            });
        if let Err(error) = spawned {
            return Some(Err(error.into()));
        }
        loop {
            match connected.recv_timeout(POLL) {
                Ok(result) => return Some(result),
                Err(RecvTimeoutError::Disconnected) => return Some(Err(ClientError::Disconnected)),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if !self.idle(requests, Duration::ZERO) {
                return None;
            }
        }
    }

    fn pause(&self, requests: &Receiver<Action>, delay: Duration) -> bool {
        let deadline = Instant::now() + delay;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            if !self.idle(requests, left.min(POLL)) {
                return false;
            }
        }
    }

    fn idle(&self, requests: &Receiver<Action>, timeout: Duration) -> bool {
        match requests.recv_timeout(timeout) {
            Ok(Action::Detach) | Err(RecvTimeoutError::Disconnected) => return false,
            Ok(action) => {
                if !matches!(action, Action::ListSessions) {
                    self.ordered.fetch_sub(1, Ordering::AcqRel);
                }
                if let Action::Input(input) = action {
                    self.queued_bytes
                        .fetch_sub(input.length(), Ordering::AcqRel);
                }
                self.message("Server is disconnected; the pending action was not applied");
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        !self.stop.load(Ordering::Acquire)
    }

    fn connected(
        &mut self,
        client: &Client,
        requests: &Receiver<Action>,
    ) -> std::result::Result<bool, Failure> {
        self.references = None;
        client.identify(muxy_protocol::ClientKind::Tui)?;
        match client.defer_images() {
            Ok(()) | Err(ClientError::Server(_)) => {}
            Err(error) => return Err(error.into()),
        }
        let mut catalog = client.catalog()?;
        self.load_layout(&catalog)?;
        let opening = self.opening.take();
        let mut refused = None;
        let started = self.store_mut()?.start(&mut catalog, opening, |home| {
            client
                .mutate_project(muxy_protocol::ProjectIntent {
                    operation: OperationId::new(),
                    mutation: muxy_protocol::ProjectMutation::Create(home),
                })
                .and_then(|_| client.catalog())
                .map_err(|error| {
                    let message = format!("Could not create Home: {error}");
                    refused = Some(error);
                    message
                })
        });
        if let Err(message) = started {
            return Err(match refused.map(Failure::from) {
                Some(lost @ Failure::Lost(_)) => lost,
                _ => Failure::Final(message),
            });
        }
        self.settle_missing_sessions(client)?;
        self.close_ended_sessions(&catalog)?;
        self.publish(&catalog);
        {
            let mut shared = lock(&self.shared);
            shared.client = Some(client.clone());
            shared.refresh = true;
            shared.activity_dirty = true;
        }
        self.message("");
        while !self.stop.load(Ordering::Acquire) && client.is_connected() {
            self.close_ended_sessions(&catalog)?;
            let refresh = {
                let mut shared = lock(&self.shared);
                std::mem::take(&mut shared.refresh)
            };
            if refresh || self.store_mut()?.state.catalog_revision > catalog.revision {
                match client.catalog() {
                    Ok(next) => {
                        self.store_mut()?.change(|state| state.reconcile(&next))?;
                        catalog = next;
                        self.publish(&catalog);
                        lock(&self.shared).sessions_dirty = true;
                    }
                    Err(error) => self.message(&error.to_string()),
                }
            }
            if let Err(error) = self.synchronize(client, &catalog) {
                if self.store_mut()?.ready().is_err() {
                    return Err(error.into());
                }
                self.message(&error);
            }
            let sessions_dirty = {
                let project = self.store_mut()?.state.active;
                let mut shared = lock(&self.shared);
                std::mem::take(&mut shared.sessions_dirty) || shared.sessions_project != project
            };
            if sessions_dirty {
                for result in [
                    self.count_hidden_terminals(client, &catalog),
                    self.list_sessions(client, &catalog),
                ] {
                    if let Err(error) = result {
                        self.message(&error);
                    }
                }
            }
            self.refresh_activity(client);
            match requests.recv_timeout(POLL) {
                Ok(Action::Detach) | Err(RecvTimeoutError::Disconnected) => return Ok(true),
                Ok(action) => {
                    let ordered = !matches!(action, Action::ListSessions);
                    let bytes = match &action {
                        Action::Input(input) => input.length(),
                        _ => 0,
                    };
                    if let Err(error) = self.action(action, client, &catalog) {
                        self.message(&error);
                    }
                    self.publish(&catalog);
                    self.queued_bytes.fetch_sub(bytes, Ordering::AcqRel);
                    if ordered {
                        self.ordered.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        Ok(self.stop.load(Ordering::Acquire))
    }

    fn settle_missing_sessions(&mut self, client: &Client) -> std::result::Result<(), Failure> {
        let references = self.store_mut()?.state.session_references();
        let live = client.list_sessions()?;
        let mut stopped = BTreeSet::new();
        for session in references {
            if !live.iter().any(|entry| entry.id == session)
                && !self.store_mut()?.state.has_failed(session)
                && self.settle_ended(client, session, false)?
            {
                stopped.insert(session);
            }
        }
        Ok(self.renew_sessions(&stopped)?)
    }

    fn load_layout(&mut self, catalog: &CatalogPage) -> Result {
        match (&self.store, &self.target) {
            (None, _) => {}
            (Some(store), Target::Ssh { host, .. }) if store.state.server != catalog.server => {
                return Err(format!(
                    "A different Muxy server now runs on {host}. Run muxy --host {host} again to use it."
                ));
            }
            (Some(_), _) => return Ok(()),
        }
        self.store = Some(Store::load(
            &self.target.layout_directory(catalog.server),
            catalog,
        )?);
        Ok(())
    }

    fn action(&mut self, action: Action, client: &Client, catalog: &CatalogPage) -> Result {
        self.close_ended_sessions(catalog)?;
        if matches!(action, Action::CheckClose) {
            return self.check_close(client, catalog);
        }
        if matches!(action, Action::CheckCloseTab) {
            return self.check_close_tab(client, catalog);
        }
        if let Action::Input(input) = action {
            return send_input(&self.shared, &self.input, input);
        }
        if let Action::Mouse(channel, event) = action {
            return self.input.mouse(client.clone(), channel, event);
        }
        if matches!(action, Action::ListSessions) {
            return self.list_sessions(client, catalog);
        }
        self.input.flush()?;
        let (selection, selected_tab) = {
            let shared = lock(&self.shared);
            let state = shared.state.as_ref().ok_or("TUI state is not ready")?;
            let selected = match action {
                Action::SelectPane(project, pane) => Some((project, Some(pane))),
                Action::SelectTab(index) => state.tab_selection(index),
                Action::CycleTab(forward) => state.cycle_selection(forward),
                _ => None,
            };
            (state.selection(), selected)
        };
        self.store_mut()?.change(|state| {
            if !matches!(action, Action::Open(_))
                && let (Some(project), pane) = selection
            {
                state.select((project, pane))?;
            }
            apply(state, action, catalog, selected_tab)
        })?;
        self.message("");
        Ok(())
    }

    fn refresh_activity(&mut self, client: &Client) {
        let dirty = std::mem::take(&mut lock(&self.shared).activity_dirty);
        if dirty {
            let activity = client.activity().unwrap_or_default();
            self.acknowledged
                .retain(|id| activity.events.iter().any(|event| event.id == *id));
            lock(&self.shared).activity = activity;
        }
        let unseen: Vec<u64> = {
            let shared = lock(&self.shared);
            let focused = shared
                .state
                .as_ref()
                .and_then(State::tab)
                .filter(|_| !shared.host_unfocused)
                .and_then(|tab| shared.views.get(&tab.focus))
                .filter(|view| view.channel().is_some())
                .map(|view| view.session);
            shared
                .activity
                .events
                .iter()
                .filter(|event| {
                    !event.read
                        && Some(event.session) == focused
                        && !self.acknowledged.contains(&event.id)
                })
                .map(|event| event.id)
                .collect()
        };
        if !unseen.is_empty() && client.acknowledge_activity(unseen.clone()).is_ok() {
            self.acknowledged.extend(unseen);
        }
    }

    fn check_close(&mut self, client: &Client, catalog: &CatalogPage) -> Result {
        self.input.flush()?;
        let tab = self.store_mut()?.state.tab().ok_or("No pane to close")?;
        let id = tab.focus;
        let session = tab.panes[&id].session;
        if session.is_some() && session == hosting_session(catalog.server) {
            return Err("Cannot close the terminal hosting this TUI".into());
        }
        if self.ends_running_program(client, &[id])? {
            lock(&self.shared).confirm = Some(Closing::Pane(id));
            return Ok(());
        }
        self.action(Action::Close(id), client, catalog)
    }

    fn check_close_tab(&mut self, client: &Client, catalog: &CatalogPage) -> Result {
        self.input.flush()?;
        let tab = self.store_mut()?.state.tab().ok_or("No tab to close")?;
        let focus = tab.focus;
        let host = hosting_session(catalog.server);
        if tab
            .panes
            .values()
            .any(|pane| pane.session.is_some() && pane.session == host)
        {
            return Err("Cannot close the tab hosting this TUI".into());
        }
        let panes: Vec<_> = tab.panes.keys().copied().collect();
        if self.ends_running_program(client, &panes)? {
            lock(&self.shared).confirm = Some(Closing::Tab(focus));
            return Ok(());
        }
        self.action(Action::CloseTab(focus), client, catalog)
    }

    fn ends_running_program(&mut self, client: &Client, panes: &[PaneId]) -> Result<bool> {
        let shown: Vec<_> = self
            .store_mut()?
            .state
            .projects
            .values()
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| &tab.panes)
            .filter_map(|(id, pane)| Some((*id, pane.session?)))
            .collect();
        for (id, session) in sessions_ended_by_closing(&shown, panes) {
            let size = lock(&self.shared)
                .views
                .get(&id)
                .map_or(Size { cols: 80, rows: 24 }, |view| view.viewport);
            let (reply, process) = mpsc::sync_channel(1);
            let tag = lock(&self.shared).start_attach(Attaching::Process(reply));
            match client.attach(tag, session, size) {
                Ok(channel) => {
                    match client.detach(channel) {
                        Ok(()) => {}
                        Err(ClientError::Server(error))
                            if error.code == ErrorCode::UnknownChannel => {}
                        Err(error) => return Err(error.to_string()),
                    }
                    let process = process
                        .recv_timeout(Duration::from_secs(5))
                        .map_err(|_| "lost the connection to the server".to_owned())?;
                    if runs_program(process.as_ref()) {
                        return Ok(true);
                    }
                }
                Err(error) => {
                    lock(&self.shared).cancel_attach(tag);
                    match error {
                        ClientError::Server(error) if error.code == ErrorCode::UnknownSession => {}
                        error => return Err(error.to_string()),
                    }
                }
            }
        }
        Ok(false)
    }

    fn synchronize(&mut self, client: &Client, catalog: &CatalogPage) -> Result {
        self.store_mut()?.ready()?;
        self.remember_folders()?;
        self.sync_references(client)?;
        while let Some(discard) = self.store_mut()?.state.discards.first().copied() {
            match discard {
                Discard::Session(session) => client
                    .close_session(session, self.store_mut()?.state.close_operations[&session]),
                Discard::Creation(operation) => client.cancel_creation(operation),
            }
            .map_err(|error| error.to_string())?;
            self.store_mut()?.change(|state| {
                state.discards.retain(|pending| *pending != discard);
                Ok(())
            })?;
        }
        let viewport = *lock(&self.viewport);
        self.create_pending(client, catalog, viewport)?;
        self.close_ended_sessions(catalog)?;
        self.sync_references(client)?;
        let state = self.store_mut()?.state.clone();
        let regions = crate::ui::layout::panes(&state, viewport);
        let desired: BTreeMap<_, _> = regions
            .iter()
            .filter_map(|area| Some((area.id, crate::ui::layout::terminal_size(area.inner)?)))
            .collect();
        let obsolete: Vec<_> = lock(&self.shared)
            .views
            .iter()
            .filter(|(id, view)| {
                !desired.contains_key(id) && (!view.ended || state.pane(**id).is_none())
            })
            .map(|(id, view)| (*id, view.channel()))
            .collect();
        for (id, channel) in obsolete {
            if let Some(channel) = channel {
                let focused = {
                    let mut shared = lock(&self.shared);
                    let focused = shared.focus == Some(channel);
                    if focused {
                        shared.focus = None;
                    }
                    focused
                };
                if focused {
                    self.input
                        .send(client.clone(), channel, b"\x1b[O".to_vec())?;
                }
                self.input.flush()?;
                match client.detach(channel) {
                    Ok(()) => {}
                    Err(ClientError::Server(error)) if error.code == ErrorCode::UnknownChannel => {}
                    Err(error) => return Err(error.to_string()),
                }
            }
            lock(&self.shared).views.remove(&id);
        }
        for (id, size) in desired {
            if self.stop.load(Ordering::Acquire) {
                break;
            }
            self.synchronize_pane(client, catalog, id, size)?;
        }
        self.publish(catalog);
        Ok(())
    }

    fn sync_references(&mut self, client: &Client) -> Result {
        let state = &self.store_mut()?.state;
        let owner = state.layout_id.ok_or("TUI layout identity is missing")?;
        let revision = state.reference_revision;
        let references = state.session_references();
        if self.references.as_ref() != Some(&(revision, references.clone())) {
            if let Err(error) =
                client.sync_layout_references(Some(owner), revision, references.clone())
            {
                client.disconnect();
                return Err(error.to_string());
            }
            self.references = Some((revision, references));
        }
        Ok(())
    }

    fn create_pending(&mut self, client: &Client, catalog: &CatalogPage, viewport: Rect) -> Result {
        let state = self.store_mut()?.state.clone();
        let regions = crate::ui::layout::panes(&state, viewport);
        for (project, layout) in state.projects {
            let folder = catalog
                .projects
                .iter()
                .find(|candidate| candidate.id == project)
                .map(|candidate| &candidate.directory);
            for tab in layout.tabs {
                for (id, mut pane) in tab.panes {
                    if self.stop.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if pane.creation.is_none() || pane.error.is_some() {
                        continue;
                    }
                    let size = regions
                        .iter()
                        .find(|area| area.id == id)
                        .and_then(|area| crate::ui::layout::terminal_size(area.inner))
                        .unwrap_or(Size { cols: 80, rows: 24 });
                    self.create_pane(client, (project, folder), id, size, &mut pane)?;
                }
            }
        }
        Ok(())
    }

    fn synchronize_pane(
        &mut self,
        client: &Client,
        catalog: &CatalogPage,
        id: PaneId,
        size: Size,
    ) -> Result {
        let Some(pane) = self.store_mut()?.state.pane_mut(id).cloned() else {
            return Ok(());
        };
        if pane.error.is_some() || pane.creation.is_some() {
            return Ok(());
        }
        let Some(session) = pane.session else {
            return Ok(());
        };
        if Some(session) == hosting_session(catalog.server) {
            return Ok(());
        }
        if pane.failure.is_some() {
            return self.restore_pane(client, id, session, size);
        }
        let existing = lock(&self.shared)
            .views
            .get(&id)
            .filter(|view| view.session == session)
            .map(|view| (view.ended, view.channel(), view.viewport));
        if let Some((ended, channel, viewport)) = existing {
            if ended {
                return Ok(());
            }
            if let Some(channel) = channel {
                if viewport != size {
                    if let Some(view) = lock(&self.shared).views.get_mut(&id) {
                        view.viewport = size;
                        view.terminal.grid.resize(size);
                        view.scroll.bottom();
                    }
                    client
                        .resize(channel, size)
                        .map_err(|error| error.to_string())?;
                }
                return Ok(());
            }
        }
        let tag = {
            let mut shared = lock(&self.shared);
            if shared.is_attaching(id) {
                return Ok(());
            }
            shared.start_attach(Attaching::Pane { id, viewport: size })
        };
        match client.attach(tag, session, size) {
            Ok(_) => Ok(()),
            Err(error) => {
                lock(&self.shared).cancel_attach(tag);
                match error {
                    ClientError::Server(error) if error.code == ErrorCode::UnknownSession => {
                        if self
                            .settle_ended(client, session, true)
                            .map_err(|error| error.to_string())?
                        {
                            client.disconnect();
                            return Ok(());
                        }
                        self.close_ended_sessions(catalog)
                    }
                    error => Err(error.to_string()),
                }
            }
        }
    }

    fn settle_ended(
        &self,
        client: &Client,
        session: SessionId,
        observed: bool,
    ) -> std::result::Result<bool, ClientError> {
        let (reason, ended_this_run) = match client.read_saved_screen(session) {
            Ok(screen) => (screen.reason, screen.ended_this_run),
            Err(ClientError::Server(_)) => (None, false),
            Err(error) => return Err(error),
        };
        let mut shared = lock(&self.shared);
        match reason {
            Some(reason)
                if failed_exit(reason)
                    && (observed || ended_this_run || matches!(reason, ExitReason::Exited(_))) =>
            {
                shared.session_failed(session, reason);
            }
            Some(ExitReason::Exited(_) | ExitReason::Ended) => shared.session_ended(session),
            Some(ExitReason::ServerStopped) => return Ok(true),
            _ if observed => shared.session_ended(session),
            _ => return Ok(true),
        }
        Ok(false)
    }

    fn renew_sessions(&mut self, sessions: &BTreeSet<SessionId>) -> Result {
        self.store_mut()?.change(|state| {
            state.renew_sessions(sessions);
            Ok(())
        })?;
        lock(&self.shared)
            .metadata
            .retain(|session, _| !sessions.contains(session));
        Ok(())
    }

    fn remember_folders(&mut self) -> Result {
        let shared = Arc::clone(&self.shared);
        let store = self.store_mut()?;
        let folders = store.state.moved_folders(|session| {
            lock(&shared)
                .metadata
                .get(&session)
                .map(|metadata| metadata.directory.clone())
        });
        if folders.is_empty() {
            return Ok(());
        }
        store.change(|state| {
            state.move_folders(&folders);
            Ok(())
        })
    }

    fn restore_pane(&self, client: &Client, id: PaneId, session: SessionId, size: Size) -> Result {
        if lock(&self.shared)
            .views
            .get(&id)
            .is_some_and(|view| view.restored && view.viewport == size)
        {
            return Ok(());
        }
        let screen = match client.read_saved_screen(session) {
            Ok(screen) => Some(screen),
            Err(ClientError::Server(_)) => None,
            Err(error) => return Err(error.to_string()),
        };
        let mut shared = lock(&self.shared);
        let last = shared.views.remove(&id);
        shared
            .views
            .insert(id, View::restored(session, size, screen, last));
        Ok(())
    }

    fn create_pane(
        &mut self,
        client: &Client,
        (project, folder): (ProjectId, Option<&ServerPath>),
        id: PaneId,
        size: Size,
        pane: &mut crate::state::Pane,
    ) -> Result<bool> {
        if let Some(operation) = pane.creation {
            match client.create_project_session_with_environment(
                project,
                operation,
                pane.directory.as_path(),
                size,
                BTreeMap::new(),
                None,
                pane.resume_from,
            ) {
                Ok(info) => {
                    self.store_mut()?.change(|state| {
                        if let Some(pane) = state.pane_mut(id)
                            && pane.creation == Some(operation)
                        {
                            pane.session = Some(info.id);
                            pane.creation = None;
                            pane.resume_from = None;
                        }
                        Ok(())
                    })?;
                    pane.session = Some(info.id);
                }
                Err(ClientError::Server(error))
                    if error.code == ErrorCode::BadPath
                        && folder.is_some_and(|folder| *folder != pane.directory) =>
                {
                    self.store_mut()?.change(|state| {
                        if let Some(pane) = state.pane_mut(id)
                            && pane.creation == Some(operation)
                            && let Some(folder) = folder
                        {
                            pane.directory.clone_from(folder);
                            pane.creation = Some(OperationId::new());
                        }
                        Ok(())
                    })?;
                    return Ok(false);
                }
                Err(ClientError::Server(error)) if error.code != ErrorCode::PersistenceFailed => {
                    self.store_mut()?.change(|state| {
                        if let Some(pane) = state.pane_mut(id)
                            && pane.creation == Some(operation)
                        {
                            pane.creation = None;
                            pane.error = Some(error.message.chars().take(512).collect());
                        }
                        Ok(())
                    })?;
                    lock(&self.shared).views.remove(&id);
                    return Ok(false);
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(true)
    }

    fn count_hidden_terminals(&self, client: &Client, catalog: &CatalogPage) -> Result {
        let live = if catalog.projects.iter().any(|project| project.hidden) {
            client.list_sessions().map_err(|error| error.to_string())?
        } else {
            Vec::new()
        };
        lock(&self.shared).hidden_terminals = crate::projects::hidden_terminals(catalog, &live);
        Ok(())
    }

    fn list_sessions(&self, client: &Client, catalog: &CatalogPage) -> Result {
        let Some(project) = self
            .store
            .as_ref()
            .ok_or("TUI state is not ready")?
            .state
            .active
        else {
            let mut shared = lock(&self.shared);
            shared.sessions.clear();
            shared.sessions_project = None;
            return Ok(());
        };
        let references = self
            .store
            .as_ref()
            .ok_or("TUI state is not ready")?
            .state
            .session_references();
        let mut page = client
            .available_project_sessions(project)
            .map_err(|error| error.to_string())?;
        page.sessions.retain(|session| {
            Some(session.info.id) != hosting_session(catalog.server)
                && !references.contains(&session.info.id)
        });
        let mut shared = lock(&self.shared);
        shared.sessions = page.sessions;
        shared.sessions_project = Some(project);
        Ok(())
    }

    fn store_mut(&mut self) -> Result<&mut Store> {
        self.store
            .as_mut()
            .ok_or_else(|| "TUI state is not ready".into())
    }
    fn close_ended_sessions(&mut self, catalog: &CatalogPage) -> Result {
        let (ended, failed) = {
            let shared = lock(&self.shared);
            (shared.ended.clone(), shared.failed.clone())
        };
        if ended.is_empty() && failed.is_empty() {
            return Ok(());
        }
        self.store_mut()?.change(|state| {
            state.fail_sessions(&failed);
            state.close_sessions(&ended);
            Ok(())
        })?;
        if !failed.is_empty() {
            self.references = None;
        }
        {
            let mut shared = lock(&self.shared);
            shared.ended.retain(|session| !ended.contains(session));
            shared
                .failed
                .retain(|session, _| !failed.contains_key(session));
        }
        self.publish(catalog);
        Ok(())
    }
    fn message(&self, text: &str) {
        lock(&self.shared).say(text);
    }
    fn publish(&self, catalog: &CatalogPage) {
        let mut shared = lock(&self.shared);
        shared.state = self.store.as_ref().map(|store| store.state.clone());
        let ended = shared.ended.clone();
        let failed = shared.failed.clone();
        if let Some(state) = &mut shared.state {
            state.fail_sessions(&failed);
            state.close_sessions(&ended);
        }
        let references = shared
            .state
            .as_ref()
            .map_or_default(State::session_references);
        shared
            .sessions
            .retain(|session| !references.contains(&session.info.id));
        if shared
            .state
            .as_ref()
            .is_none_or(|state| shared.sessions_project != state.active)
        {
            shared.sessions.clear();
        }
        shared.catalog = Some(catalog.clone());
    }
}

fn apply(
    state: &mut State,
    action: Action,
    catalog: &CatalogPage,
    selected: Option<(ProjectId, Option<PaneId>)>,
) -> Result {
    let host = hosting_session(catalog.server);
    match action {
        Action::Open(id) => state.open(id, catalog)?,
        Action::New(split) => {
            let active = state.active.ok_or("No active project")?;
            let directory = catalog
                .projects
                .iter()
                .find(|project| project.id == active)
                .ok_or("Project is no longer available")?
                .directory
                .clone();
            state.new_pane(split, directory, None)?;
        }
        Action::Existing(session) => {
            if state.session_references().contains(&session.info.id) {
                return Ok(());
            }
            if !matches!(
                session.status,
                muxy_protocol::SessionStatus::Live | muxy_protocol::SessionStatus::Starting
            ) {
                return Err("Terminal has ended".into());
            }
            if Some(session.info.id) == host {
                return Err("Cannot attach the terminal hosting this TUI".into());
            }
            if Some(session.info.project) != state.active {
                return Err("Terminal belongs to another project".into());
            }
            state.new_pane(None, session.info.directory, Some(session.info.id))?;
        }
        Action::Close(id) => {
            if state
                .tab()
                .and_then(|tab| tab.panes.get(&id))
                .is_some_and(|pane| pane.session.is_some() && pane.session == host)
            {
                return Err("Cannot close the terminal hosting this TUI".into());
            }
            state.close(id)?;
        }
        Action::CloseTab(pane) => {
            let hosts = state
                .active_project()
                .and_then(|project| {
                    project
                        .tabs
                        .iter()
                        .find(|tab| tab.panes.contains_key(&pane))
                })
                .is_some_and(|tab| {
                    tab.panes
                        .values()
                        .any(|pane| pane.session.is_some() && pane.session == host)
                });
            if hosts {
                return Err("Cannot close the tab hosting this TUI".into());
            }
            state.close_tab(pane)?;
        }
        Action::MoveTab { pane, forward } => state.move_tab(pane, forward)?,
        Action::RenameTab { pane, ref title } => state.rename_tab(pane, title.clone())?,
        Action::Focus(direction) => state.focus(direction),
        Action::CyclePane(forward) => state.cycle_pane(forward),
        Action::Resize(direction) => state.resize(direction)?,
        Action::Ratio {
            first,
            second,
            ratio,
        } => state.set_ratio(first, second, ratio)?,
        Action::Zoom => {
            if let Some(tab) = state.tab_mut() {
                tab.zoom = !tab.zoom;
            }
        }
        Action::SelectPane(_, _) | Action::SelectTab(_) | Action::CycleTab(_) => {
            if let Some(selected) = selected {
                state.select(selected)?;
            }
        }
        Action::ListSessions
        | Action::Detach
        | Action::Input(_)
        | Action::Mouse(..)
        | Action::CheckClose
        | Action::CheckCloseTab => {}
    }
    Ok(())
}

fn send_input(shared: &Mutex<Shared>, writer: &InputWriter, input: Input) -> Result {
    let shared = lock(shared);
    let Some(view) = shared
        .state
        .as_ref()
        .and_then(|state| state.tab())
        .and_then(|tab| shared.views.get(&tab.focus))
        .filter(|view| !view.ended)
    else {
        return Ok(());
    };
    let Some((client, channel)) = shared.client.clone().zip(view.channel()) else {
        return Ok(());
    };
    let modes = view.terminal.grid.modes;
    drop(shared);
    let bytes = input.encode(modes);
    if !bytes.is_empty() {
        writer.send(client, channel, bytes)?;
    }
    Ok(())
}
