#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::error::Error;
use std::io::{self, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use muxy_protocol::{
    AttachSnapshot, ChannelId, ErrorCode, ExitReason, HistoryCursor, HistoryPage, InputModes,
    MetadataEvent, SavedScreen, ScreenFrame, SearchPage, SessionInfo, Size, TerminalColors,
};
use muxy_terminal::Terminal;
use muxy_terminal::pty::{ExitStatus, Pty, PtyEvent};

use crate::archive::{Archive, bound_history_page, history_range};
use crate::error::ServerError;
use crate::search::Search;
use crate::session::metadata::{self, Metadata};
use crate::session::{
    AttachmentEvent, AttachmentId, AttachmentSink, SessionCommand, SessionHandle,
};
use crate::spawn::Shell;

const TICK: Duration = Duration::from_millis(16);
const SETTLE: Duration = Duration::from_millis(2);
const SYNC_TIMEOUT: Duration = Duration::from_secs(1);
const CHECKPOINT: Duration = Duration::from_secs(1);
const CANCEL: &[u8] = b"\x18";
const METADATA_POLL: Duration = Duration::from_millis(100);
const HANG_UP_GRACE: Duration = Duration::from_secs(2);

type Fault = Box<dyn Error + Send + Sync>;

struct InputWrite {
    bytes: Vec<u8>,
    reply: Option<Sender<Result<(), ServerError>>>,
}

impl From<Vec<u8>> for InputWrite {
    fn from(bytes: Vec<u8>) -> Self {
        Self { bytes, reply: None }
    }
}

#[derive(Debug)]
pub(crate) enum OwnerEvent {
    Command(SessionCommand),
    Pty(PtyEvent),
    WriteFailed(io::Error),
}

impl From<PtyEvent> for OwnerEvent {
    fn from(event: PtyEvent) -> Self {
        Self::Pty(event)
    }
}

enum Wake {
    Event(OwnerEvent),
    Tick,
    Checkpoint,
    Metadata,
    Orphaned,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum OutputState {
    Open,
    Closed,
}

struct Attachment {
    sink: AttachmentSink,
    seq: u64,
    shares: bool,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "Pending work flags and the application's cursor mode are independent states"
)]
struct Owner {
    info: SessionInfo,
    shell: Shell,
    terminal: Terminal,
    metadata: Metadata,
    published: std::sync::Arc<super::Published>,
    activity: std::sync::Arc<crate::activity::Activity>,
    detector: crate::detection::Detector,
    detection_dirty: bool,
    next_detection: Instant,
    detection_screen: String,
    detection_progress: String,
    tab_title: String,
    program_group: Option<u32>,
    program_reports: u64,
    seen_reports: u64,
    size: Size,
    events: Receiver<OwnerEvent>,
    input: Sender<InputWrite>,
    attachments: HashMap<AttachmentId, Attachment>,
    output_pending: bool,
    resize_pending: bool,
    compress_pending: bool,
    history_total: u64,
    history_generation: u64,
    input_modes: InputModes,
    cursor_blinking: bool,
    links: Vec<muxy_protocol::LinkRow>,
    graphics: muxy_protocol::Graphics,
    full_graphics: muxy_protocol::Graphics,
    prompts: Vec<u16>,
    frame_state: Option<(muxy_protocol::Cursor, muxy_protocol::Modes)>,
    next_tick: Option<Instant>,
    settle_deadline: Option<Instant>,
    tick_deferred: bool,
    synchronized_since: Option<Instant>,
    output_state: OutputState,
    archive: Archive,
    resume: crate::resume::Tracker,
    next_checkpoint: Option<Instant>,
    next_metadata: Instant,
}

#[allow(
    clippy::too_many_arguments,
    reason = "Session startup receives owned terminal resources and shared server services"
)]
pub(crate) fn start(
    info: SessionInfo,
    mut shell: Shell,
    size: Size,
    history_budget_bytes: usize,
    archive: Archive,
    colors: Option<TerminalColors>,
    resume: crate::resume::Tracker,
    activity: std::sync::Arc<crate::activity::Activity>,
    notifier: std::sync::Arc<crate::notifier::Notifier>,
    on_exit: impl FnOnce(ExitReason) + Send + 'static,
) -> Result<SessionHandle, ServerError> {
    let id = info.id.get();
    let (sender, receiver) = mpsc::channel();
    let (ready_sender, ready) = mpsc::channel();
    shell
        .pty
        .start_reader(sender.clone())
        .map_err(ServerError::spawn_failed)?;

    let published = std::sync::Arc::new(super::Published::new(&info, notifier));
    let owner_published = std::sync::Arc::clone(&published);
    let session = info.clone();
    let failed = sender.clone();
    thread::Builder::new()
        .name(format!("session-{id}"))
        .spawn(move || {
            let terminal =
                match Terminal::new(size, history_budget_bytes).and_then(|mut terminal| {
                    if let Some(colors) = colors {
                        set_colors(&mut terminal, &colors)?;
                    }
                    Ok(terminal)
                }) {
                    Ok(terminal) => terminal,
                    Err(error) => {
                        let _ = shell.pty.kill();
                        let _ = shell.pty.wait();
                        let _ = ready_sender.send(Err(ServerError::spawn_failed(error)));
                        return;
                    }
                };
            let input = match start_input(&mut shell.pty, failed) {
                Ok(input) => input,
                Err(error) => {
                    let _ = shell.pty.kill();
                    let _ = shell.pty.wait();
                    let _ = ready_sender.send(Err(error));
                    return;
                }
            };
            let _ = ready_sender.send(Ok(()));
            let owner = Owner {
                metadata: Metadata::new(session.directory.clone()),
                published: owner_published,
                activity,
                detector: crate::detection::Detector::default(),
                detection_dirty: true,
                next_detection: Instant::now(),
                detection_screen: String::new(),
                detection_progress: String::new(),
                tab_title: String::new(),
                program_group: None,
                program_reports: 0,
                seen_reports: 0,
                info: session,
                shell,
                terminal,
                size,
                events: receiver,
                input,
                attachments: HashMap::new(),
                output_pending: false,
                resize_pending: false,
                compress_pending: false,
                history_total: 0,
                history_generation: 0,
                input_modes: InputModes::default(),
                cursor_blinking: true,
                links: Vec::new(),
                graphics: muxy_protocol::Graphics::default(),
                full_graphics: muxy_protocol::Graphics::default(),
                prompts: Vec::new(),
                frame_state: None,
                next_tick: None,
                settle_deadline: None,
                tick_deferred: false,
                synchronized_since: None,
                output_state: OutputState::Open,
                archive,
                resume,
                next_checkpoint: Some(Instant::now() + CHECKPOINT),
                next_metadata: Instant::now(),
            };
            on_exit(owner.run());
        })
        .map_err(ServerError::spawn_failed)?;

    ready
        .recv()
        .map_err(|_| ServerError::spawn_failed("session thread stopped before it was ready"))??;
    Ok(SessionHandle::new(info, sender, published))
}

fn set_colors(
    terminal: &mut Terminal,
    colors: &TerminalColors,
) -> Result<(), muxy_terminal::TerminalError> {
    terminal.set_defaults(colors)
}

fn start_input(
    pty: &mut Pty,
    events: Sender<OwnerEvent>,
) -> Result<Sender<InputWrite>, ServerError> {
    let mut writer = pty.take_writer().map_err(ServerError::spawn_failed)?;
    let (input, pending) = mpsc::channel::<InputWrite>();
    thread::Builder::new()
        .name(format!("session-{}-input", pty.child_pid()))
        .spawn(move || {
            for input in pending {
                let result = writer.write_all(&input.bytes);
                if let Some(reply) = input.reply {
                    let acknowledgement = result.as_ref().copied().map_err(|error| {
                        ServerError::new(
                            ErrorCode::BadRequest,
                            format!("terminal input write failed: {error}"),
                        )
                    });
                    let _ = reply.send(acknowledgement);
                }
                if let Err(error) = result {
                    let _ = events.send(OwnerEvent::WriteFailed(error));
                    break;
                }
            }
        })
        .map_err(ServerError::spawn_failed)?;
    Ok(input)
}

impl Owner {
    fn run(mut self) -> ExitReason {
        let reason = self.serve().unwrap_or_else(|_| {
            let _ = self.shell.pty.kill();
            self.shell.pty.wait().map_or(ExitReason::Ended, exit_reason)
        });
        self.drain_output();
        self.update_metadata();
        self.resume.ended(reason);
        self.activity.remove(self.info.id);
        self.checkpoint(Some(reason));
        for attachment in self.attachments.values_mut() {
            attachment.sink.send(AttachmentEvent::Ended(reason));
        }
        reason
    }

    #[allow(
        clippy::too_many_lines,
        reason = "One exhaustive dispatch preserves ordering between terminal input and PTY output"
    )]
    fn serve(&mut self) -> Result<ExitReason, Fault> {
        loop {
            match self.next_wake() {
                Wake::Event(OwnerEvent::Pty(PtyEvent::Output(bytes))) => self.feed(&bytes)?,
                Wake::Event(OwnerEvent::Pty(PtyEvent::Closed)) => {
                    self.output_state = OutputState::Closed;
                }
                Wake::Event(OwnerEvent::WriteFailed(error)) => return Err(error.into()),
                Wake::Event(OwnerEvent::Command(SessionCommand::Input(bytes))) => {
                    self.input.send(bytes.into())?;
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::TerminalInput(input))) => {
                    self.terminal_input(input)?;
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::WriteInput { bytes, reply })) => {
                    self.input.send(InputWrite {
                        bytes,
                        reply: Some(reply),
                    })?;
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::ClearScreen { reply })) => {
                    let result = self.clear_screen().map_err(|error| {
                        ServerError::new(ErrorCode::BadRequest, format!("terminal clear: {error}"))
                    });
                    let _ = reply.send(result);
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::CellSize(cell))) => {
                    self.shell.pty.set_cell_size(cell)?;
                    self.terminal.set_cell_size(cell)?;
                    self.output_pending = true;
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::Mouse(event))) => {
                    let bytes = self.terminal.encode_mouse(&event)?;
                    if !bytes.is_empty() {
                        self.input.send(bytes.into())?;
                    }
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::SetColors(colors))) => {
                    set_colors(&mut self.terminal, &colors)?;
                    let answers = self.terminal.take_pty_output();
                    if !answers.is_empty() {
                        self.input.send(answers.into())?;
                    }
                    self.output_pending = true;
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::ResizeAttachment { id, size })) => {
                    self.resize(size)?;
                    self.broadcast_frame(Some(id))?;
                    self.output_pending = false;
                    self.resize_pending = false;
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::Attach {
                    id,
                    channel,
                    size,
                    sink,
                })) => self.attach(id, channel, size, sink)?,
                Wake::Event(OwnerEvent::Command(SessionCommand::AttachWithoutResize {
                    id,
                    channel,
                    sink,
                })) => self.attach(id, channel, self.size, sink)?,
                Wake::Event(OwnerEvent::Command(SessionCommand::HistoryPage {
                    before,
                    max_rows,
                    reply,
                })) => {
                    let _ = reply.send(self.history_page(before, max_rows));
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::Detach(id))) => {
                    self.detach(id);
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::ImageFrames {
                    image,
                    keys,
                    reply,
                })) => {
                    let frames = self.terminal.image_frames(image, &keys).map_err(|error| {
                        ServerError::new(ErrorCode::BadRequest, format!("image frames: {error}"))
                    });
                    let _ = reply.send(frames);
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::Search {
                    query,
                    ignore_case,
                    before,
                    max_results,
                    reply,
                })) => {
                    let _ = reply.send(self.search(&query, ignore_case, before, max_results));
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::End)) => {
                    return self.terminate(ExitReason::Ended);
                }
                Wake::Event(OwnerEvent::Command(SessionCommand::Stop)) => {
                    return self.terminate(ExitReason::ServerStopped);
                }
                Wake::Tick => self.tick()?,
                Wake::Checkpoint => self.checkpoint(None),
                Wake::Metadata => self.update_metadata(),
                Wake::Orphaned => return self.terminate(ExitReason::ServerStopped),
            }
            if self.output_state == OutputState::Closed
                && let Some(status) = self.shell.pty.try_wait()
            {
                return Ok(exit_reason(status));
            }
            if self.next_tick.is_none() && self.has_pending_work() {
                self.next_tick = Some(Instant::now() + TICK);
            }
        }
    }

    fn next_wake(&self) -> Wake {
        let now = Instant::now();
        if self.next_tick.is_some_and(|tick| tick <= now) {
            return Wake::Tick;
        }
        if self
            .next_checkpoint
            .is_some_and(|checkpoint| checkpoint <= now)
        {
            return Wake::Checkpoint;
        }
        if self.next_metadata <= now {
            return Wake::Metadata;
        }
        let deadline = self
            .next_tick
            .unwrap_or(self.next_metadata)
            .min(self.next_checkpoint.unwrap_or(self.next_metadata))
            .min(self.next_metadata);
        let received = self
            .events
            .recv_timeout(deadline.saturating_duration_since(now));
        match received {
            Ok(event) => Wake::Event(event),
            Err(RecvTimeoutError::Timeout) if Some(deadline) == self.next_checkpoint => {
                Wake::Checkpoint
            }
            Err(RecvTimeoutError::Timeout) if deadline == self.next_metadata => Wake::Metadata,
            Err(RecvTimeoutError::Timeout) => Wake::Tick,
            Err(RecvTimeoutError::Disconnected) => Wake::Orphaned,
        }
    }

    fn has_pending_work(&self) -> bool {
        self.output_pending
            || self.resize_pending
            || self.compress_pending
            || self.output_state == OutputState::Closed
    }

    fn feed(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        self.detection_dirty = true;
        self.terminal.feed(bytes);
        for report in self.terminal.take_resume_reports() {
            self.resume.report(&report, metadata::process_folder);
        }
        if self.terminal.program_reports() != self.program_reports {
            self.program_reports = self.terminal.program_reports();
            self.program_group = metadata::foreground_group(&self.shell);
        }
        if self.terminal.synchronized_output()? {
            self.synchronized_since.get_or_insert_with(Instant::now);
        } else {
            self.synchronized_since = None;
            if self.tick_deferred {
                self.next_tick = Some(Instant::now());
            }
        }
        let answers = self.terminal.take_pty_output();
        if !answers.is_empty() {
            self.input.send(answers.into())?;
        }
        self.output_pending = true;
        self.compress_pending = true;
        let now = Instant::now();
        self.settle(now);
        self.next_checkpoint.get_or_insert(now + CHECKPOINT);
        Ok(())
    }

    fn settle(&mut self, now: Instant) {
        if self.next_tick.is_none() {
            self.settle_deadline = Some(now + TICK);
        }
        if let Some(deadline) = self.settle_deadline {
            self.next_tick = Some((now + SETTLE).min(deadline));
        }
    }

    fn terminal_input(&mut self, input: muxy_protocol::TerminalInput) -> Result<(), Fault> {
        use muxy_protocol::TerminalInput;
        let bytes = match input {
            TerminalInput::Key(event) => self.terminal.encode_key(event)?,
            TerminalInput::Paste(bytes) => self.terminal.encode_paste(bytes)?,
            TerminalInput::Focus(focused) => self.terminal.encode_focus(focused)?,
            TerminalInput::ClearScreen => return self.clear_screen(),
        };
        if !bytes.is_empty() {
            self.input.send(bytes.into())?;
        }
        Ok(())
    }

    fn clear_screen(&mut self) -> Result<(), Fault> {
        if self.terminal.clear_screen()? {
            self.resize_pending = true;
            self.output_pending = true;
            self.detection_dirty = true;
            self.next_checkpoint = Some(Instant::now());
            let redraw = self.terminal.take_pty_output();
            if !redraw.is_empty() {
                self.input.send(redraw.into())?;
            }
        }
        Ok(())
    }

    fn resize(&mut self, size: Size) -> Result<(), Fault> {
        self.shell.pty.resize(size.into())?;
        self.terminal.resize(size)?;
        self.size = size;
        self.resize_pending = true;
        self.next_checkpoint
            .get_or_insert_with(|| Instant::now() + CHECKPOINT);
        Ok(())
    }

    fn attach(
        &mut self,
        id: AttachmentId,
        channel: ChannelId,
        size: Size,
        mut sink: AttachmentSink,
    ) -> Result<(), Fault> {
        if self.attachments.is_empty() && size != self.size {
            self.resize(size)?;
        }
        self.update_metadata();
        self.update_cursor_blinking()?;
        if self.attachments.is_empty() {
            self.terminal.take_changed_rows()?;
            self.links = self.terminal.screen_links();
            self.prompts = self.terminal.screen_prompts()?;
            self.frame_state = Some((self.terminal.cursor()?, self.terminal.modes()?));
        } else {
            self.broadcast_frame(None)?;
        }
        self.output_pending = false;
        self.resize_pending = false;
        let history = self.history_page(HistoryCursor(0), 200)?;
        let screen = history
            .screen
            .ok_or_else(|| io::Error::other("fresh history has no screen"))?;
        let shares = sink.shares_images();
        let graphics = if shares {
            self.terminal.full_graphics()?
        } else {
            screen.graphics
        };
        let snapshot = AttachSnapshot {
            links: history.links,
            graphics: graphics.clone(),
            prompts: history.prompts,
            channel,
            size: self.size,
            rows: screen.rows,
            cursor: screen.cursor,
            modes: self.terminal.modes()?,
            title: self.metadata.title.clone(),
            directory: self.metadata.directory.clone(),
            history: history.rows,
            history_cursor: history.next,
            history_total: history.total_rows,
            history_graphics: history.graphics,
        };
        if sink.send(AttachmentEvent::Snapshot {
            snapshot: Box::new(snapshot),
            process: self.metadata.process.clone(),
        }) {
            sink.send(AttachmentEvent::Metadata(MetadataEvent::InputModes(
                self.terminal.input_modes()?,
            )));
            sink.send(AttachmentEvent::Metadata(MetadataEvent::CursorBlinking(
                self.cursor_blinking,
            )));
            sink.send(AttachmentEvent::Metadata(MetadataEvent::Links {
                seq: 0,
                rows: self.links.clone(),
            }));
            if shares {
                self.full_graphics = graphics;
            } else {
                self.graphics = graphics;
            }
            self.attachments.insert(
                id,
                Attachment {
                    sink,
                    seq: 1,
                    shares,
                },
            );
        }
        Ok(())
    }

    fn history_page(
        &mut self,
        before: HistoryCursor,
        max_rows: u16,
    ) -> Result<HistoryPage, ServerError> {
        let terminal_error = |error| {
            ServerError::new(
                ErrorCode::HistoryUnavailable,
                format!("terminal history: {error}"),
            )
        };
        let generation = self.terminal.history_generation().map_err(terminal_error)?;
        let total = self.terminal.history_rows().map_err(terminal_error)?;
        let (range, mut next) = history_range(self.info.id, generation, before, max_rows, total)?;
        let requested = range.len();
        self.compress_pending = true;
        let muxy_terminal::TerminalHistory {
            rows: history,
            mut prompts,
            mut links,
            graphics,
        } = self
            .terminal
            .history_with_links(range)
            .map_err(terminal_error)?;
        if history.len() < requested {
            let kept = u16::try_from(history.len()).unwrap_or(max_rows);
            next = history_range(self.info.id, generation, before, kept, total)?.1;
        }
        let screen = if before.0 == 0 {
            links.extend(
                self.terminal
                    .read_screen_links(muxy_protocol::MAX_LINK_SPANS)
                    .map_err(terminal_error)?
                    .into_iter()
                    .filter_map(|mut row| {
                        row.row = u16::try_from(history.len() + usize::from(row.row)).ok()?;
                        Some(row)
                    }),
            );
            prompts.extend(
                self.terminal
                    .screen_prompts()
                    .map_err(terminal_error)?
                    .into_iter()
                    .filter_map(|row| u16::try_from(history.len() + usize::from(row)).ok()),
            );
            Some(SavedScreen {
                graphics: self.terminal.graphics().map_err(terminal_error)?,
                size: self.size,
                rows: self.terminal.screen().map_err(terminal_error)?,
                cursor: self.terminal.cursor().map_err(terminal_error)?,
                reason: None,
                ended_this_run: false,
            })
        } else {
            None
        };
        bound_history_page(
            self.info.id,
            generation,
            before,
            HistoryPage {
                links: Some(links),
                prompts,
                rows: history,
                next,
                total_rows: total as u64,
                screen,
                graphics,
            },
        )
    }

    fn update_cursor_blinking(&mut self) -> Result<(), Fault> {
        let blinking = self.terminal.cursor_blinking()?;
        if blinking != self.cursor_blinking {
            self.cursor_blinking = blinking;
            self.attachments.retain(|_, attachment| {
                attachment
                    .sink
                    .send(AttachmentEvent::Metadata(MetadataEvent::CursorBlinking(
                        blinking,
                    )))
            });
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<(), Fault> {
        let now = Instant::now();
        self.settle_deadline = None;
        if self.terminal.synchronized_output()? {
            let since = self.synchronized_since.get_or_insert(now);
            if now.duration_since(*since) < SYNC_TIMEOUT {
                self.tick_deferred = true;
                self.next_tick = Some(*since + SYNC_TIMEOUT);
                return Ok(());
            }
            self.terminal.end_synchronized_output()?;
        }
        self.tick_deferred = false;
        self.synchronized_since = None;
        self.next_tick = Some(now + TICK);
        self.update_metadata();
        let modes = self.terminal.input_modes()?;
        if modes != self.input_modes {
            self.input_modes = modes;
            self.attachments.retain(|_, attachment| {
                attachment
                    .sink
                    .send(AttachmentEvent::Metadata(MetadataEvent::InputModes(modes)))
            });
        }
        self.update_cursor_blinking()?;
        if self.output_pending || self.resize_pending {
            self.broadcast_frame(None)?;
            self.output_pending = false;
            self.resize_pending = false;
        } else if self.compress_pending {
            self.terminal.compress_idle()?;
            self.compress_pending = false;
        }
        if !self.has_pending_work() {
            self.next_tick = None;
        }
        Ok(())
    }

    fn search(
        &mut self,
        query: &str,
        ignore_case: bool,
        before: HistoryCursor,
        max_results: u16,
    ) -> Result<SearchPage, ServerError> {
        let failed =
            |error| ServerError::new(ErrorCode::HistoryUnavailable, format!("search: {error}"));
        let history_rows = self.terminal.history_rows().map_err(failed)?;
        let search = Search {
            session: self.info.id,
            generation: self.terminal.history_generation().map_err(failed)?,
            query,
            ignore_case,
            before,
            max_results,
            history_rows,
            screen_rows: usize::from(self.size.rows),
        };
        let range = search.range()?;
        self.compress_pending = true;
        let history = self
            .terminal
            .history(range.start.min(history_rows)..range.end.min(history_rows))
            .map_err(failed)?;
        let screen = if range.end > history_rows {
            self.terminal.screen().map_err(failed)?
        } else {
            Vec::new()
        };
        search.scan(|index| {
            Ok(if index < history_rows {
                &history[index - range.start].runs
            } else {
                &screen[index - history_rows].runs
            })
        })
    }

    fn update_metadata(&mut self) {
        let terminal = self.terminal.take_events();
        for event in &terminal {
            if let muxy_terminal::TerminalEvent::Progress(progress) = event {
                use muxy_protocol::ProgressState;
                self.detection_progress = progress.progress.map_or_else(
                    || "4;0;0".into(),
                    |p| match p.state {
                        ProgressState::Running => {
                            format!("4;1;{}", p.percent.map_or(-1, i16::from))
                        }
                        ProgressState::Indeterminate | ProgressState::Unrecognized(_) => {
                            "4;1;-1".into()
                        }
                        ProgressState::Error => "4;2".into(),
                        ProgressState::Paused => "4;4".into(),
                    },
                );
                self.published.set_progress(*progress);
            }
        }
        let events = self.metadata.update(&self.shell, terminal);
        self.resume.refresh();
        if self.metadata.agent == Some(muxy_protocol::AgentProvider::Claude)
            && let Some(pid) = self.metadata.agent_pid
        {
            self.resume.claude(pid);
        }
        if events.iter().any(|event| {
            matches!(
                event,
                MetadataEvent::Title(_)
                    | MetadataEvent::Directory(_)
                    | MetadataEvent::ForegroundProcess { .. }
            )
        }) {
            self.published.set_metadata(muxy_protocol::SessionMetadata {
                title: self.metadata.title.clone(),
                directory: self.metadata.directory.clone(),
                process: self.metadata.process.clone(),
            });
        }
        for event in events {
            self.attachments.retain(|_, attachment| {
                attachment
                    .sink
                    .send(AttachmentEvent::Metadata(event.clone()))
            });
        }
        let (agent, status) = crate::detection::reporting_agent(
            self.metadata.agent,
            self.detector.provider,
            self.reported_status(),
        );
        if agent != self.detector.provider {
            self.detection_dirty = true;
            self.detection_progress.clear();
        }
        let now = Instant::now();
        if now >= self.next_detection {
            self.next_detection = now + METADATA_POLL;
            self.seen_reports = self.terminal.program_reports();
            self.track_agent_tabs(agent);
            if let Some(agent) = agent {
                let completed = if let Some(status) = status {
                    self.detector.report_with_background(
                        agent,
                        status.state,
                        self.activity.agent_tab_busy(self.info.id),
                    )
                } else {
                    self.detect_on_screen(agent, now)
                };
                if let Some(provider) = self.detector.provider {
                    self.activity.update(
                        muxy_protocol::AgentActivity {
                            session: self.info.id,
                            project: self.published.project(),
                            provider,
                            state: self.detector.state,
                            title: None,
                        },
                        completed,
                    );
                }
            } else {
                self.detector = crate::detection::Detector::default();
                self.detection_screen.clear();
                self.activity.clear_agent(self.info.id);
            }
        }
        self.next_metadata = Instant::now()
            + if agent.is_some() {
                METADATA_POLL
            } else {
                Duration::from_secs(1)
            };
    }

    fn reported_status(&mut self) -> Option<muxy_terminal::ProgramStatus> {
        let group = metadata::foreground_group(&self.shell);
        let shell = self.metadata.shell_foreground;
        if shell || group != self.program_group {
            self.terminal.end_program_status();
        }
        let unseen = self.terminal.program_reports() != self.seen_reports;
        let reporter_running = !shell && self.program_group == group;
        self.terminal
            .program_status()
            .filter(|_| group.is_some() && (unseen || reporter_running))
    }

    fn detect_on_screen(&mut self, agent: muxy_protocol::AgentProvider, now: Instant) -> bool {
        if self.detection_dirty && !self.terminal.synchronized_output().unwrap_or(true) {
            if let Ok(screen) = self.terminal.detection_text() {
                self.detection_screen = screen;
            }
            self.detection_dirty = false;
        }
        self.detector.update_with_background(
            Some(agent),
            self.detection_screen.clone(),
            &self.metadata.title,
            &self.detection_progress,
            self.activity.agent_tab_busy(self.info.id),
            now,
        )
    }

    fn track_agent_tabs(&mut self, agent: Option<muxy_protocol::AgentProvider>) {
        let Some(provider) = agent.filter(|agent| crate::agent_tabs::supported(*agent)) else {
            self.tab_title.clear();
            self.activity.leave_agent_tabs(self.info.id);
            return;
        };
        if self.tab_title != self.metadata.title {
            if !self.tab_title.is_empty() {
                self.detector.forget_cycle();
            }
            self.tab_title.clone_from(&self.metadata.title);
        }
        self.activity.observe_agent_tabs(
            self.info.id,
            crate::agent_tabs::Pane {
                provider,
                project: self.published.project(),
                directory: String::from_utf8_lossy(&self.metadata.directory.0).into_owned(),
                title: self.metadata.title.clone(),
            },
        );
    }

    fn refresh_graphics(&mut self) -> Result<(bool, bool), Fault> {
        let fitted = if self
            .attachments
            .values()
            .any(|attachment| !attachment.shares)
        {
            let graphics = self.terminal.graphics()?;
            let changed = graphics != self.graphics || self.resize_pending;
            self.graphics = graphics;
            changed
        } else {
            false
        };
        let full = if self
            .attachments
            .values()
            .any(|attachment| attachment.shares)
        {
            let graphics = self.terminal.full_graphics()?;
            let changed = graphics != self.full_graphics || self.resize_pending;
            self.full_graphics = graphics;
            changed
        } else {
            self.release_full_graphics();
            false
        };
        Ok((fitted, full))
    }

    fn detach(&mut self, id: AttachmentId) {
        self.attachments.remove(&id);
        if !self
            .attachments
            .values()
            .any(|attachment| attachment.shares)
        {
            self.release_full_graphics();
        }
    }

    fn release_full_graphics(&mut self) {
        self.full_graphics = muxy_protocol::Graphics::default();
        self.terminal.release_full_graphics();
    }

    fn broadcast_frame(&mut self, resized: Option<AttachmentId>) -> Result<(), Fault> {
        if self.attachments.is_empty() {
            return Ok(());
        }
        let total_rows = self.terminal.history_rows()? as u64;
        let generation = self.terminal.history_generation()?;
        if total_rows != self.history_total || generation != self.history_generation {
            self.history_total = total_rows;
            self.history_generation = generation;
            self.attachments.retain(|_, attachment| {
                attachment
                    .sink
                    .send(AttachmentEvent::Metadata(MetadataEvent::History {
                        total_rows,
                    }))
            });
        }
        let (fitted_changed, full_changed) = self.refresh_graphics()?;
        let graphics_changed = fitted_changed || full_changed;
        let frame = ScreenFrame {
            size: self.size,
            graphics: None,
            seq: 0,
            reset: self.resize_pending,
            rows: self.terminal.take_changed_rows()?,
            cursor: self.terminal.cursor()?,
            modes: self.terminal.modes()?,
        };
        let links = self.terminal.screen_links();
        let prompts = self.terminal.screen_prompts()?;
        let prompts_changed = self.prompts != prompts;
        self.prompts = prompts;
        let links_changed = self.links != links;
        self.links = links;
        let state = (frame.cursor, frame.modes);
        if !graphics_changed
            && !links_changed
            && !prompts_changed
            && !frame.reset
            && frame.rows.is_empty()
            && self.frame_state == Some(state)
        {
            return Ok(());
        }
        self.frame_state = Some(state);
        self.attachments.retain(|id, attachment| {
            let graphics = if attachment.shares {
                full_changed.then(|| self.full_graphics.clone())
            } else {
                fitted_changed.then(|| self.graphics.clone())
            };
            let frame = ScreenFrame {
                seq: attachment.seq,
                graphics,
                ..frame.clone()
            };
            if prompts_changed || frame.reset {
                attachment
                    .sink
                    .send(AttachmentEvent::Metadata(MetadataEvent::ScreenPrompts {
                        seq: frame.seq,
                        rows: self.prompts.clone(),
                    }));
            }
            if links_changed || frame.reset {
                attachment
                    .sink
                    .send(AttachmentEvent::Metadata(MetadataEvent::Links {
                        seq: frame.seq,
                        rows: self.links.clone(),
                    }));
            }
            attachment.seq += 1;
            let event = if resized == Some(*id) {
                AttachmentEvent::Resized(frame)
            } else {
                AttachmentEvent::Frame(frame)
            };
            attachment.sink.send(event)
        });
        Ok(())
    }

    fn terminate(&mut self, reason: ExitReason) -> Result<ExitReason, Fault> {
        self.shell.pty.hang_up(HANG_UP_GRACE)?;
        self.shell.pty.wait()?;
        Ok(reason)
    }

    fn drain_output(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.output_state == OutputState::Open {
            match self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(OwnerEvent::Pty(PtyEvent::Output(bytes))) => {
                    self.terminal.feed(&bytes);
                    self.terminal.take_pty_output();
                }
                Ok(OwnerEvent::Pty(PtyEvent::Closed)) => self.output_state = OutputState::Closed,
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    fn checkpoint(&mut self, reason: Option<ExitReason>) {
        self.next_checkpoint = None;
        self.compress_pending = true;
        let mut snapshot = self.terminal.snapshot();
        if reason.is_some() && matches!(snapshot, Ok(None)) {
            self.terminal.feed(CANCEL);
            snapshot = self.terminal.snapshot();
        }
        let result = match snapshot {
            Ok(Some(snapshot)) => self.archive.save(self.info.id, snapshot, reason),
            Ok(None) if reason.is_none() => return,
            Ok(None) => Err(io::Error::other("output ended inside a sequence")),
            Err(error) => Err(io::Error::other(error)),
        };
        if let Err(error) = result {
            log::error!(
                "session {} could not save terminal content: {error}",
                self.info.id.get()
            );
        }
    }
}

fn exit_reason(status: ExitStatus) -> ExitReason {
    match (status.code, status.signal) {
        (Some(code), _) => ExitReason::Exited(code),
        (None, Some(signal)) => ExitReason::Signaled(signal),
        (None, None) => ExitReason::Ended,
    }
}
