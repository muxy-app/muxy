use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use muxy_app_core::terminal::HistoryRequest;
use muxy_app_core::{PaneId, failed_exit};
use muxy_client::{AttachedTerminal, Attachment, Client, ClientError, ClientEvent, RunGrid};
pub(crate) use muxy_core::sync::lock;
use muxy_protocol::{
    ActivitySnapshot, CatalogPage, ChannelId, Cursor, CursorShape, ExitReason, ForegroundProcess,
    Graphics, InputModes, MetadataEvent, MouseEvent, ProjectSession, Row, SavedScreen, SessionId,
    SessionMetadata, Size,
};

use crate::scroll::Scroll;
use crate::state::{Result, State};

#[derive(Clone, Debug)]
pub(crate) struct View {
    pub session: SessionId,
    pub terminal: AttachedTerminal,
    pub live: bool,
    pub process: Option<ForegroundProcess>,
    pub input: InputModes,
    pub title: String,
    pub viewport: Size,
    pub ended: bool,
    pub restored: bool,
    pub scroll: Scroll,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum History {
    Live(ChannelId),
    Saved(SessionId),
}

impl View {
    pub(crate) fn attached(session: SessionId, viewport: Size, attachment: Attachment) -> Self {
        let mut terminal = attachment.terminal;
        terminal.grid.history.clear();
        terminal.grid.graphics = Graphics::default();
        Self {
            session,
            terminal,
            live: true,
            process: attachment.process,
            input: InputModes::default(),
            title: attachment.title,
            viewport,
            ended: false,
            restored: false,
            scroll: Scroll::default(),
        }
    }

    pub(crate) fn restored(
        session: SessionId,
        viewport: Size,
        screen: Option<SavedScreen>,
        last: Option<Self>,
    ) -> Self {
        let mut screen = screen
            .or_else(|| last.as_ref().map(Self::last_screen))
            .unwrap_or_else(|| SavedScreen {
                graphics: Graphics::default(),
                size: viewport,
                rows: Vec::new(),
                cursor: Cursor {
                    shape: CursorShape::default(),
                    row: 0,
                    col: 0,
                    visible: false,
                },
                reason: None,
                ended_this_run: false,
            });
        screen.graphics = Graphics::default();
        end_below_output(&mut screen.rows, viewport);
        let (title, process) = last.map_or_default(|view| (view.title, view.process));
        Self {
            session,
            terminal: AttachedTerminal::new(ChannelId(0), RunGrid::from_saved(screen)),
            live: false,
            process,
            input: InputModes::default(),
            title,
            viewport,
            ended: true,
            restored: true,
            scroll: Scroll::default(),
        }
    }

    fn last_screen(&self) -> SavedScreen {
        let grid = &self.terminal.grid;
        SavedScreen {
            graphics: Graphics::default(),
            size: grid.size,
            rows: (0..)
                .zip(&grid.rows)
                .map(|(index, runs)| Row {
                    index,
                    runs: runs.clone(),
                })
                .collect(),
            cursor: grid.cursor,
            reason: None,
            ended_this_run: false,
        }
    }

    pub(crate) fn start(&self, height: usize) -> usize {
        if self.restored && !self.scroll.is_active() {
            self.terminal.grid.rows.len().saturating_sub(height)
        } else {
            self.scroll.start(&self.terminal.grid, height)
        }
    }

    pub(crate) fn channel(&self) -> Option<ChannelId> {
        self.live.then(|| self.terminal.channel())
    }

    pub(crate) fn history(&self) -> Option<History> {
        if self.ended {
            Some(History::Saved(self.session))
        } else {
            self.channel().map(History::Live)
        }
    }

    fn metadata(&mut self, event: MetadataEvent) {
        match event {
            MetadataEvent::Title(title) => self.title = title,
            MetadataEvent::InputModes(input) => self.input = input,
            MetadataEvent::ForegroundProcess { name, is_shell } => {
                self.process = Some(ForegroundProcess { name, is_shell });
            }
            _ => {}
        }
    }
}

fn end_below_output(rows: &mut Vec<Row>, viewport: Size) {
    let written = |row: &Row| row.runs.iter().any(|run| !run.text.trim().is_empty());
    let output = rows.iter().rposition(written).map_or(0, |last| last + 1);
    rows.truncate(output.max(usize::from(viewport.rows)));
    if rows.last().is_some_and(written) {
        rows.push(Row {
            index: 0,
            runs: Vec::new(),
        });
    }
}

pub(crate) enum Attaching {
    Pane { id: PaneId, viewport: Size },
    Process(SyncSender<Option<ForegroundProcess>>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Closing {
    Pane(PaneId),
    Tab(PaneId),
}

impl Closing {
    pub(crate) fn pane(self) -> PaneId {
        match self {
            Self::Pane(pane) | Self::Tab(pane) => pane,
        }
    }
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Shared {
    pub server: String,
    pub client: Option<Client>,
    pub state: Option<State>,
    pub catalog: Option<CatalogPage>,
    pub sessions: Vec<ProjectSession>,
    pub sessions_dirty: bool,
    pub hidden_terminals: BTreeMap<muxy_protocol::ProjectId, usize>,
    pub sessions_project: Option<muxy_protocol::ProjectId>,
    pub views: BTreeMap<PaneId, View>,
    pub message: String,
    pub message_id: u64,
    pub refresh: bool,
    pub exit: Option<Result>,
    pub confirm: Option<Closing>,
    pub focus: Option<ChannelId>,
    pub host_unfocused: bool,
    pub ended: BTreeSet<SessionId>,
    pub failed: BTreeMap<SessionId, ExitReason>,
    pub metadata: BTreeMap<SessionId, SessionMetadata>,
    pub activity: ActivitySnapshot,
    pub activity_dirty: bool,
    pub clipboard: Option<String>,
    attaching: BTreeMap<u64, Attaching>,
    next_tag: u64,
    last_channel: u32,
}

impl Shared {
    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.message = text.into();
        self.message_id = self.message_id.wrapping_add(1);
    }

    fn accepts_clipboard(&self, channel: ChannelId) -> bool {
        self.views
            .values()
            .any(|view| view.channel() == Some(channel) && !view.ended)
    }

    pub(crate) fn queue_clipboard(&mut self, channel: ChannelId, text: String) {
        if self.accepts_clipboard(channel)
            && !text.is_empty()
            && text.len() <= muxy_protocol::MAX_CLIPBOARD_TEXT
        {
            self.clipboard = Some(text);
        }
    }

    pub(crate) fn session_exited(&mut self, session: SessionId, reason: ExitReason) {
        match reason {
            ExitReason::ServerStopped => {}
            _ if failed_exit(reason) => self.session_failed(session, reason),
            _ => self.session_ended(session),
        }
    }

    pub(crate) fn session_failed(&mut self, session: SessionId, reason: ExitReason) {
        self.failed.insert(session, reason);
        if let Some(state) = &mut self.state {
            state.fail_sessions(&self.failed);
        }
        self.sessions.retain(|entry| entry.info.id != session);
        self.metadata.remove(&session);
        for (pane, view) in &mut self.views {
            if view.session != session || view.ended {
                continue;
            }
            if view.channel().is_some() && self.focus == view.channel() {
                self.focus = None;
            }
            if self.confirm.is_some_and(|closing| closing.pane() == *pane) {
                self.confirm = None;
            }
            view.live = false;
            view.ended = true;
            view.scroll.bottom();
        }
    }

    pub(crate) fn session_ended(&mut self, session: SessionId) {
        self.ended.insert(session);
        if let Some(state) = &mut self.state {
            state.close_sessions(&self.ended);
        }
        self.sessions.retain(|entry| entry.info.id != session);
        self.metadata.remove(&session);
        let removed: Vec<_> = self
            .views
            .iter()
            .filter(|(_, view)| view.session == session)
            .map(|(pane, view)| (*pane, view.channel()))
            .collect();
        for (pane, channel) in removed {
            self.views.remove(&pane);
            if channel.is_some() && self.focus == channel {
                self.focus = None;
            }
            if self.confirm.is_some_and(|closing| closing.pane() == pane) {
                self.confirm = None;
            }
        }
    }

    pub(crate) fn start_attach(&mut self, attaching: Attaching) -> u64 {
        let tag = self.next_tag;
        self.next_tag = self.next_tag.wrapping_add(1);
        self.attaching.insert(tag, attaching);
        tag
    }

    pub(crate) fn cancel_attach(&mut self, tag: u64) {
        self.attaching.remove(&tag);
    }

    pub(crate) fn is_attaching(&self, pane: PaneId) -> bool {
        self.attaching
            .values()
            .any(|attaching| matches!(attaching, Attaching::Pane { id, .. } if *id == pane))
    }

    fn attached(
        &mut self,
        tag: u64,
        session: SessionId,
        attachment: Attachment,
    ) -> Option<ChannelId> {
        let channel = attachment.terminal.channel();
        self.last_channel = self.last_channel.max(channel.0);
        match self.attaching.remove(&tag) {
            Some(Attaching::Pane { id, viewport }) => {
                if !self.ended.contains(&session) && !self.failed.contains_key(&session) {
                    self.views
                        .insert(id, View::attached(session, viewport, attachment));
                }
                None
            }
            Some(Attaching::Process(reply)) => {
                let _ = reply.send(attachment.process);
                None
            }
            None => Some(channel),
        }
    }

    pub(crate) fn disconnected(&mut self) {
        self.client = None;
        self.sessions.clear();
        self.sessions_project = None;
        self.sessions_dirty = true;
        self.hidden_terminals.clear();
        self.focus = None;
        self.attaching.clear();
        self.last_channel = 0;
        self.activity_dirty = true;
        for view in self.views.values_mut() {
            view.live = false;
            view.scroll.bottom();
        }
    }
}

pub(super) fn reader(client: Client, shared: Arc<Mutex<Shared>>) -> Result<JoinHandle<()>> {
    let events = client.events().ok_or("Connection events already taken")?;
    thread::Builder::new()
        .name("muxy-tui-events".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                let mut state = lock(&shared);
                let mut ack = None;
                let mut stray = None;
                match event {
                    ClientEvent::Attached {
                        tag,
                        session,
                        attachment,
                    } => stray = state.attached(tag, session, *attachment),
                    ClientEvent::SessionMetadata { session, metadata } => {
                        state.metadata.insert(session, metadata);
                    }
                    ClientEvent::ActivityChanged { .. } => state.activity_dirty = true,
                    ClientEvent::Frame { channel, mut frame } => {
                        frame.graphics = None;
                        if let Some(view) = state
                            .views
                            .values_mut()
                            .find(|view| view.channel() == Some(channel))
                        {
                            if frame.reset {
                                view.scroll.bottom();
                            }
                            ack = Some((channel, view.terminal.apply(&frame)));
                        } else if channel.0 <= state.last_channel {
                            ack = Some((channel, frame.seq));
                        }
                    }
                    ClientEvent::Metadata { channel, event } => {
                        if let Some(view) = state
                            .views
                            .values_mut()
                            .find(|view| view.channel() == Some(channel))
                        {
                            view.metadata(event);
                        }
                    }
                    ClientEvent::ClipboardWrite { channel, write } => {
                        if state.accepts_clipboard(channel)
                            && let Some(text) = write.take()
                        {
                            state.queue_clipboard(channel, text);
                        }
                    }
                    ClientEvent::FilesChanged { .. }
                    | ClientEvent::GitChanged { .. }
                    | ClientEvent::RemoteAccessChanged { .. }
                    | ClientEvent::Progress { .. } => (),
                    ClientEvent::CatalogChanged { .. } => state.refresh = true,
                    ClientEvent::SessionsChanged { .. } => state.sessions_dirty = true,
                    ClientEvent::SessionEnded { session, reason } => {
                        state.session_exited(session, reason);
                        state.refresh = true;
                    }
                    ClientEvent::Disconnected | ClientEvent::ServerRestarting => {
                        state.disconnected();
                        break;
                    }
                }
                drop(state);
                if let Some(channel) = stray {
                    client.detach_async(channel).on_complete(drop);
                }
                if ack.is_some_and(|(channel, seq)| client.ack(channel, seq).is_err()) {
                    client.disconnect();
                    break;
                }
            }
        })
        .map_err(|error| error.to_string())
}

enum Input {
    Bytes {
        client: Client,
        channel: ChannelId,
        bytes: Vec<u8>,
    },
    Mouse {
        client: Client,
        channel: ChannelId,
        event: MouseEvent,
    },
    Flush(SyncSender<()>),
}

pub(crate) struct InputWriter {
    sender: Option<SyncSender<Input>>,
    queued: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
}

impl InputWriter {
    pub(crate) fn new(shared: Arc<Mutex<Shared>>) -> Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<Input>(1024);
        let queued = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&queued);
        let worker = thread::Builder::new()
            .name("muxy-tui-input".into())
            .spawn(move || {
                while let Ok(input) = receiver.recv() {
                    let (client, channel, bytes) = match input {
                        Input::Bytes {
                            client,
                            channel,
                            bytes,
                        } => (client, channel, bytes),
                        Input::Mouse {
                            client,
                            channel,
                            event,
                        } => {
                            if let Err(error) = client.send_mouse(channel, event) {
                                lock(&shared).say(error.to_string());
                            }
                            continue;
                        }
                        Input::Flush(done) => {
                            let _ = done.send(());
                            continue;
                        }
                    };
                    for chunk in bytes.chunks(muxy_protocol::MAX_INPUT) {
                        if let Err(error) = client.send_input(channel, chunk) {
                            lock(&shared).say(error.to_string());
                            break;
                        }
                    }
                    count.fetch_sub(bytes.len(), Ordering::AcqRel);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            sender: Some(sender),
            queued,
            worker: Some(worker),
        })
    }

    pub(crate) fn send(&self, client: Client, channel: ChannelId, bytes: Vec<u8>) -> Result {
        let length = bytes.len();
        self.queued
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count
                    .checked_add(length)
                    .filter(|count| *count <= 16 * muxy_protocol::MAX_INPUT)
            })
            .map_err(|_| "Input buffer is full; wait before sending more text")?;
        if self
            .sender
            .as_ref()
            .ok_or("Input writer stopped")?
            .try_send(Input::Bytes {
                client,
                channel,
                bytes,
            })
            .is_err()
        {
            self.queued.fetch_sub(length, Ordering::AcqRel);
            return Err("Input buffer is full; wait before sending more text".into());
        }
        Ok(())
    }

    pub(crate) fn mouse(&self, client: Client, channel: ChannelId, event: MouseEvent) -> Result {
        self.sender
            .as_ref()
            .ok_or("Input writer stopped")?
            .try_send(Input::Mouse {
                client,
                channel,
                event,
            })
            .map_err(|_| "Input buffer is full; wait before sending more input".into())
    }

    pub(crate) fn flush(&self) -> Result {
        let (done, finished) = mpsc::sync_channel(1);
        self.sender
            .as_ref()
            .ok_or("Input writer stopped")?
            .try_send(Input::Flush(done))
            .map_err(|_| "Input is busy; wait before changing panes")?;
        finished
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| "Input writer did not finish pending text".into())
    }
}

impl Drop for InputWriter {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Fetch {
    client: Client,
    pane: PaneId,
    history: History,
    request: HistoryRequest,
}

pub(crate) struct Fetcher {
    sender: Option<SyncSender<Fetch>>,
    worker: Option<JoinHandle<()>>,
}

impl Fetcher {
    pub(crate) fn new(shared: Arc<Mutex<Shared>>) -> Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<Fetch>(64);
        let worker = thread::Builder::new()
            .name("muxy-tui-history".into())
            .spawn(move || {
                while let Ok(fetch) = receiver.recv() {
                    let mut next = Some(fetch);
                    while let Some(fetch) = next.take() {
                        let HistoryRequest {
                            before, max_rows, ..
                        } = fetch.request;
                        let result = match fetch.history {
                            History::Live(channel) => {
                                fetch.client.history_page(channel, before, max_rows)
                            }
                            History::Saved(session) => {
                                fetch.client.saved_history_page(session, before, max_rows)
                            }
                        };
                        let mut state = lock(&shared);
                        let Some(view) = state
                            .views
                            .get_mut(&fetch.pane)
                            .filter(|view| view.history() == Some(fetch.history))
                        else {
                            continue;
                        };
                        let height = usize::from(view.viewport.rows);
                        next = view
                            .scroll
                            .receive(fetch.request, result, height)
                            .map(|request| Fetch { request, ..fetch });
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
        })
    }

    pub(crate) fn fetch(&self, shared: &mut Shared, pane: PaneId, request: HistoryRequest) {
        let Some(history) = shared.views.get(&pane).and_then(View::history) else {
            return;
        };
        let sent = shared.client.clone().is_some_and(|client| {
            self.sender.as_ref().is_some_and(|sender| {
                sender
                    .try_send(Fetch {
                        client,
                        pane,
                        history,
                        request,
                    })
                    .is_ok()
            })
        });
        if !sent && let Some(view) = shared.views.get_mut(&pane) {
            let height = usize::from(view.viewport.rows);
            view.scroll
                .receive(request, Err(ClientError::Disconnected), height);
        }
    }
}

impl Drop for Fetcher {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxy_client::RunGrid;
    use muxy_protocol::{Cursor, CursorShape, Modes};

    fn view(channel: u32) -> View {
        let grid = RunGrid {
            graphics: Graphics::default(),
            prompts: BTreeSet::default(),
            prompt_state: muxy_client::ScreenPrompts::default(),
            links: muxy_client::ScreenLinks::default(),
            size: Size { cols: 2, rows: 1 },
            rows: vec![Vec::new()],
            cursor: Cursor {
                shape: CursorShape::default(),
                row: 0,
                col: 0,
                visible: true,
            },
            modes: Modes::default(),
            history: std::collections::VecDeque::default(),
            history_cursor: None,
            history_total: 0,
            history_fresh: true,
        };
        View {
            session: SessionId::new(1).unwrap(),
            terminal: AttachedTerminal::new(ChannelId(channel), grid),
            live: true,
            process: None,
            input: InputModes::default(),
            title: String::new(),
            viewport: Size { cols: 2, rows: 1 },
            ended: false,
            restored: false,
            scroll: Scroll::default(),
        }
    }

    fn shared() -> (Shared, PaneId) {
        let mut shared = Shared::default();
        let pane = PaneId::new();
        shared.views.insert(pane, view(7));
        (shared, pane)
    }

    #[test]
    fn clipboard_write_from_a_live_view_is_queued() {
        let (mut shared, _) = shared();
        shared.queue_clipboard(ChannelId(7), "first".into());
        shared.queue_clipboard(ChannelId(7), "second".into());
        assert_eq!(shared.clipboard.as_deref(), Some("second"));
    }

    #[test]
    fn clipboard_write_from_an_unknown_or_ended_view_is_dropped() {
        let (mut shared, pane) = shared();
        shared.queue_clipboard(ChannelId(8), "stray".into());
        assert_eq!(shared.clipboard, None);
        shared.views.get_mut(&pane).unwrap().ended = true;
        shared.queue_clipboard(ChannelId(7), "late".into());
        assert_eq!(shared.clipboard, None);
    }

    #[test]
    fn empty_or_oversized_clipboard_write_is_dropped() {
        let (mut shared, _) = shared();
        shared.queue_clipboard(ChannelId(7), String::new());
        shared.queue_clipboard(
            ChannelId(7),
            "x".repeat(muxy_protocol::MAX_CLIPBOARD_TEXT + 1),
        );
        assert_eq!(shared.clipboard, None);
    }
}
