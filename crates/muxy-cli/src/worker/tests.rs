use std::error::Error;
use std::path::PathBuf;

use muxy_protocol::transport::{LocalStream, socket_pair};
use muxy_protocol::wire::{Decoder, Encoder};
use muxy_protocol::{
    ActivitySnapshot, AttachSnapshot, CONTROL, Cursor, CursorShape, ErrorReply, ExitReason,
    Graphics, Message, Modes, ProjectDescriptor, ProjectSessions, ReplyBody, RequestBody, Row, Run,
    SavedScreen, ServerIdentity, ServerInfo, ServerPath, SessionClient, SessionInfo, Style,
    WireCatalogPage,
};

use super::*;

const DEADLINE: Duration = Duration::from_secs(10);

type Test = std::result::Result<(), Box<dyn Error>>;

#[derive(Clone)]
struct Server {
    identity: ServerIdentity,
    project: ProjectDescriptor,
    session: SessionId,
    ended: Arc<Mutex<Option<ExitReason>>>,
    closed: Arc<Mutex<Vec<SessionId>>>,
    references: Arc<Mutex<Vec<SessionId>>>,
    this_run: Arc<AtomicBool>,
    unsaved: Arc<AtomicBool>,
}

struct Connection {
    client: Client,
    events: Arc<Mutex<Encoder<LocalStream>>>,
}

impl Server {
    fn new() -> std::result::Result<Self, Box<dyn Error>> {
        Ok(Self {
            identity: ServerIdentity::new(),
            project: ProjectDescriptor::home(ServerPath::from("/work")),
            session: SessionId::new(7).ok_or("session")?,
            ended: Arc::default(),
            closed: Arc::default(),
            references: Arc::default(),
            this_run: Arc::default(),
            unsaved: Arc::default(),
        })
    }

    fn connect(&self) -> std::result::Result<Connection, Box<dyn Error>> {
        let (client, stream) = socket_pair()?;
        let mut requests = Decoder::new(stream.try_clone()?);
        let events = Arc::new(Mutex::new(Encoder::new(stream)));
        let replies = Arc::clone(&events);
        let server = self.clone();
        thread::spawn(move || {
            if requests.next().is_err() {
                return;
            }
            let hello = Message::HelloReply {
                versions: muxy_protocol::SUPPORTED.to_vec(),
                server: ServerInfo::current(),
                features: Vec::new(),
            };
            if lock(&replies).send(CONTROL, &hello).is_err() {
                return;
            }
            while let Ok((_, message)) = requests.next() {
                let Message::Request { id, body } = message else {
                    continue;
                };
                let body = server.reply(&body);
                if lock(&replies)
                    .send(CONTROL, &Message::Reply { id, body })
                    .is_err()
                {
                    return;
                }
            }
        });
        Ok(Connection {
            client: Client::from_stream(Box::new(client))?,
            events,
        })
    }

    fn info(&self) -> SessionInfo {
        SessionInfo {
            project: self.project.id,
            id: self.session,
            directory: self.project.directory.clone(),
        }
    }

    fn reply(&self, request: &RequestBody) -> ReplyBody {
        let ended = *lock(&self.ended);
        match request {
            RequestBody::IdentifyClient(kind) => ReplyBody::ClientIdentified(SessionClient {
                id: muxy_protocol::ClientId::new(),
                kind: *kind,
            }),
            RequestBody::DeferImages => ReplyBody::ImagesDeferred,
            RequestBody::ReadCatalog { .. } => ReplyBody::Catalog(WireCatalogPage {
                server: self.identity,
                home: self.project.id,
                revision: 1,
                projects: vec![self.project.clone()],
                next: None,
                legacy_home: None,
                home_placeholder: None,
                home_children: None,
                home_directory: Some(self.project.directory.clone()),
            }),
            RequestBody::ListSessions => {
                ReplyBody::Sessions(ended.map_or_else(|| vec![self.info()], |_| Vec::new()))
            }
            RequestBody::CreateSession { .. } => ReplyBody::SessionCreated(self.info()),
            RequestBody::Attach { .. } if ended.is_some() => ReplyBody::Error(ErrorReply {
                code: ErrorCode::UnknownSession,
                message: "session ended".into(),
            }),
            RequestBody::Attach { size, .. } => ReplyBody::Attached {
                snapshot: Box::new(AttachSnapshot {
                    graphics: Graphics::default(),
                    prompts: Vec::new(),
                    channel: ChannelId(1),
                    size: *size,
                    rows: screen(*size, "running"),
                    cursor: cursor(),
                    modes: Modes::default(),
                    title: String::new(),
                    directory: self.project.directory.clone(),
                    history: Vec::new(),
                    history_cursor: None,
                    history_total: 0,
                    links: None,
                    history_graphics: None,
                }),
                process: None,
            },
            RequestBody::ReadSavedScreen(_) if self.unsaved.load(Ordering::Acquire) => {
                ReplyBody::Error(ErrorReply {
                    code: ErrorCode::SavedContentUnavailable,
                    message: "not saved".into(),
                })
            }
            RequestBody::ReadSavedScreen(_) => {
                let size = Size { cols: 40, rows: 10 };
                ReplyBody::SavedScreen(SavedScreen {
                    graphics: Graphics::default(),
                    size,
                    rows: screen(size, "problem"),
                    cursor: cursor(),
                    reason: ended,
                    ended_this_run: self.this_run.load(Ordering::Acquire),
                })
            }
            RequestBody::SyncSessionReferences { sessions, .. } => {
                lock(&self.references).clone_from(sessions);
                ReplyBody::SessionReferencesSynced
            }
            RequestBody::ListProjectSessions { .. } => {
                ReplyBody::ProjectSessions(ProjectSessions {
                    revision: 1,
                    sessions: Vec::new(),
                    next: None,
                })
            }
            RequestBody::ReadActivity => ReplyBody::Activity(ActivitySnapshot::default()),
            RequestBody::CloseSession { session, .. } => {
                lock(&self.closed).push(*session);
                ReplyBody::SessionClosed
            }
            _ => ReplyBody::Error(ErrorReply {
                code: ErrorCode::Unsupported,
                message: "unsupported".into(),
            }),
        }
    }

    fn end(&self, connection: &Connection, reason: ExitReason) -> Test {
        *lock(&self.ended) = Some(reason);
        lock(&self.references).clear();
        lock(&connection.events).send(
            CONTROL,
            &Message::SessionEnded {
                session: self.session,
                reason,
            },
        )?;
        Ok(())
    }
}

fn screen(size: Size, text: &str) -> Vec<Row> {
    (0..size.rows)
        .map(|index| Row {
            index,
            runs: if index == 0 {
                vec![Run {
                    text: text.into(),
                    width: u16::try_from(text.len()).unwrap_or_default(),
                    style: Style::default(),
                }]
            } else {
                Vec::new()
            },
        })
        .collect()
}

fn cursor() -> Cursor {
    Cursor {
        shape: CursorShape::default(),
        row: 1,
        col: 0,
        visible: true,
    }
}

fn start(directory: &tempfile::TempDir, client: Client) -> Result<Worker> {
    let target = Target::Local {
        profile: directory.path().to_owned(),
        executable: PathBuf::new(),
    };
    Worker::start(target, Some(client), Rect::new(0, 0, 40, 10), None)
}

fn wait(what: &str, mut ready: impl FnMut() -> bool) -> Test {
    let deadline = Instant::now() + DEADLINE;
    while !ready() {
        if Instant::now() >= deadline {
            return Err(format!("timed out waiting for {what}").into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn panes(worker: &Worker) -> Vec<PaneId> {
    lock(&worker.shared)
        .state
        .as_ref()
        .and_then(State::tab)
        .map_or_default(|tab| tab.panes.keys().copied().collect())
}

fn shows(worker: &Worker, text: &str) -> bool {
    lock(&worker.shared).views.values().any(|view| {
        view.terminal
            .grid
            .rows
            .iter()
            .flatten()
            .any(|run| run.text == text)
    })
}

fn connected(worker: &Worker) -> Test {
    wait("the connection", || lock(&worker.shared).client.is_some())
}

#[test]
fn a_failed_shell_keeps_its_pane_and_last_output_until_it_is_closed() -> Test {
    for reason in [ExitReason::Exited(1), ExitReason::Signaled(9)] {
        let directory = tempfile::tempdir()?;
        let server = Server::new()?;
        let connection = server.connect()?;
        let worker = start(&directory, connection.client.clone())?;
        wait("the running shell", || shows(&worker, "running"))?;
        let pane = panes(&worker);

        server.end(&connection, reason)?;

        wait("the last output", || shows(&worker, "problem"))?;
        assert_eq!(panes(&worker), pane, "{reason:?}");
        wait("the saved output to be kept", || {
            *lock(&server.references) == [server.session]
        })?;
        drop(worker);

        let worker = start(&directory, server.connect()?.client)?;
        connected(&worker)?;
        wait("the output after a restart", || shows(&worker, "problem"))?;
        assert_eq!(panes(&worker), pane, "{reason:?}");
        assert_eq!(*lock(&server.closed), []);

        worker.send(Action::CheckClose)?;
        wait("the pane to close", || panes(&worker).is_empty())?;
        wait("the server to drop the session", || {
            *lock(&server.closed) == [server.session]
        })?;
    }
    Ok(())
}

#[test]
fn a_failed_shell_keeps_its_last_screen_when_the_server_could_not_save_it() -> Test {
    let directory = tempfile::tempdir()?;
    let server = Server::new()?;
    server.unsaved.store(true, Ordering::Release);
    let connection = server.connect()?;
    let worker = start(&directory, connection.client.clone())?;
    wait("the running shell", || shows(&worker, "running"))?;

    server.end(&connection, ExitReason::Exited(1))?;

    wait("the pane to settle", || {
        lock(&worker.shared)
            .views
            .values()
            .any(|view| view.restored)
    })?;
    assert!(shows(&worker, "running"));
    Ok(())
}

#[test]
fn a_smaller_pane_still_shows_the_last_output_above_a_free_row() -> Test {
    let server = Server::new()?;
    let saved = Size { cols: 40, rows: 10 };
    let mut rows = screen(saved, "first");
    rows[9].runs = screen(saved, "problem").remove(0).runs;
    let height = 4;
    let view = View::restored(
        server.session,
        Size {
            cols: 40,
            rows: height,
        },
        Some(SavedScreen {
            graphics: Graphics::default(),
            size: saved,
            rows,
            cursor: cursor(),
            reason: Some(ExitReason::Exited(1)),
            ended_this_run: false,
        }),
        None,
    );
    let shown: Vec<String> = (0..usize::from(height))
        .map(|y| {
            view.terminal
                .grid
                .content_row(view.start(usize::from(height)) + y)
                .unwrap_or_default()
                .iter()
                .map(|run| run.text.as_str())
                .collect()
        })
        .collect();

    assert_eq!(shown[2..], ["problem", ""]);
    Ok(())
}

#[test]
fn a_shell_that_ended_while_away_keeps_its_pane_only_if_it_is_known_to_have_failed() -> Test {
    for (reason, this_run, kept) in [
        (ExitReason::Exited(1), false, true),
        (ExitReason::Exited(0), true, false),
        (ExitReason::Signaled(9), false, false),
        (ExitReason::Signaled(9), true, true),
        (ExitReason::Ended, true, false),
    ] {
        let directory = tempfile::tempdir()?;
        let server = Server::new()?;
        let worker = start(&directory, server.connect()?.client)?;
        wait("the running shell", || shows(&worker, "running"))?;
        drop(worker);
        *lock(&server.ended) = Some(reason);
        server.this_run.store(this_run, Ordering::Release);

        let worker = start(&directory, server.connect()?.client)?;
        connected(&worker)?;

        assert_eq!(panes(&worker).len(), usize::from(kept), "{reason:?}");
        if kept {
            wait("the last output", || shows(&worker, "problem"))?;
        }
    }
    Ok(())
}
