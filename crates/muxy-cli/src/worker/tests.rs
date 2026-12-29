use std::error::Error;
use std::path::PathBuf;

use muxy_protocol::transport::{LocalListener, LocalStream, socket_pair};
use muxy_protocol::wire::{Decoder, Encoder};
use muxy_protocol::{
    ActivitySnapshot, AttachSnapshot, CONTROL, Cursor, CursorShape, ErrorReply, ExitReason,
    Graphics, Message, Modes, OperationId, ProjectDescriptor, ProjectMutation, ProjectSessions,
    ReplyBody, RequestBody, Row, Run, SavedScreen, ServerIdentity, ServerInfo, ServerPath,
    SessionClient, SessionInfo, SessionMetadata, Style, WireCatalogPage,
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
    created: Arc<Mutex<Vec<Creation>>>,
    refused: Arc<Mutex<Vec<OperationId>>>,
    stopping: Arc<AtomicBool>,
    interrupt: Arc<Mutex<Option<Interrupt>>>,
    homeless: Arc<AtomicBool>,
    added: Arc<Mutex<Vec<ProjectDescriptor>>>,
}

#[derive(Clone, Copy)]
struct Interrupt {
    at: fn(&RequestBody) -> bool,
    silent: bool,
}

#[derive(Debug, PartialEq)]
struct Creation {
    directory: ServerPath,
    resume_from: Option<SessionId>,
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
            created: Arc::default(),
            refused: Arc::default(),
            stopping: Arc::default(),
            interrupt: Arc::default(),
            homeless: Arc::default(),
            added: Arc::default(),
        })
    }

    fn connect(&self) -> std::result::Result<Connection, Box<dyn Error>> {
        let (client, stream) = socket_pair()?;
        let events = self.serve(stream)?;
        Ok(Connection {
            client: Client::from_stream(Box::new(client))?,
            events,
        })
    }

    fn serve(&self, stream: LocalStream) -> std::io::Result<Arc<Mutex<Encoder<LocalStream>>>> {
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
                let interrupt = lock(&server.interrupt).take_if(|interrupt| (interrupt.at)(&body));
                match interrupt {
                    Some(Interrupt { silent: true, .. }) => continue,
                    Some(_) => return,
                    None => {}
                }
                let body = server.reply(&body);
                if lock(&replies)
                    .send(CONTROL, &Message::Reply { id, body })
                    .is_err()
                {
                    return;
                }
            }
        });
        Ok(events)
    }

    fn listen(&self, directory: &tempfile::TempDir) -> std::io::Result<()> {
        let listener = LocalListener::bind(directory.path().join("server.sock"))?;
        let server = self.clone();
        thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                let _ = server.serve(stream);
            }
        });
        Ok(())
    }

    fn info(&self, id: SessionId) -> SessionInfo {
        SessionInfo {
            project: self.project.id,
            id,
            directory: self.project.directory.clone(),
        }
    }

    fn live(&self) -> Vec<SessionId> {
        let ended = lock(&self.ended).is_some();
        (0..lock(&self.created).len())
            .map(|index| self.numbered(index))
            .filter(|session| !ended || *session != self.session)
            .collect()
    }

    fn numbered(&self, index: usize) -> SessionId {
        SessionId::new(self.session.get() + index as u64).unwrap_or(self.session)
    }

    fn create(
        &self,
        operation: OperationId,
        directory: &ServerPath,
        resume_from: Option<SessionId>,
    ) -> ReplyBody {
        let refusal = if lock(&self.refused).contains(&operation) {
            Some(ErrorCode::BadRequest)
        } else if self.stopping.load(Ordering::Acquire) {
            Some(ErrorCode::SpawnFailed)
        } else if directory.as_path().ends_with("gone") {
            Some(ErrorCode::BadPath)
        } else {
            None
        };
        if let Some(code) = refusal {
            lock(&self.refused).push(operation);
            return ReplyBody::Error(ErrorReply {
                code,
                message: "not started".into(),
            });
        }
        let mut created = lock(&self.created);
        let id = self.numbered(created.len());
        created.push(Creation {
            directory: directory.clone(),
            resume_from,
        });
        ReplyBody::SessionCreated(self.info(id))
    }

    fn catalog(&self) -> ReplyBody {
        let home_directory = if self.homeless.load(Ordering::Acquire) {
            ServerPath::from("/home")
        } else {
            self.project.directory.clone()
        };
        let mut projects = lock(&self.added).clone();
        projects.push(self.project.clone());
        projects.sort_by_key(|project| project.id);
        ReplyBody::Catalog(WireCatalogPage {
            server: self.identity,
            home: self.project.id,
            revision: 1,
            projects,
            next: None,
            legacy_home: None,
            home_placeholder: None,
            home_children: None,
            home_directory: Some(home_directory),
        })
    }

    fn mutate(&self, mutation: &ProjectMutation) -> ReplyBody {
        let ProjectMutation::Create(project) = mutation else {
            return ReplyBody::Error(ErrorReply {
                code: ErrorCode::Unsupported,
                message: "unsupported".into(),
            });
        };
        lock(&self.added).push(project.clone());
        ReplyBody::ProjectMutated { revision: 1 }
    }

    fn reply(&self, request: &RequestBody) -> ReplyBody {
        let ended = *lock(&self.ended);
        match request {
            RequestBody::IdentifyClient(kind) => ReplyBody::ClientIdentified(SessionClient {
                id: muxy_protocol::ClientId::new(),
                kind: *kind,
            }),
            RequestBody::DeferImages => ReplyBody::ImagesDeferred,
            RequestBody::Detach { .. } => ReplyBody::Detached,
            RequestBody::ReadCatalog { .. } => self.catalog(),
            RequestBody::MutateProject(intent) => self.mutate(&intent.mutation),
            RequestBody::ListSessions => {
                ReplyBody::Sessions(self.live().into_iter().map(|id| self.info(id)).collect())
            }
            RequestBody::CreateSession {
                operation,
                directory,
                resume_from,
                ..
            } => self.create(*operation, directory, *resume_from),
            RequestBody::Attach { session, .. } if ended.is_some() && *session == self.session => {
                ReplyBody::Error(ErrorReply {
                    code: ErrorCode::UnknownSession,
                    message: "session ended".into(),
                })
            }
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

fn session(worker: &Worker, pane: PaneId) -> Option<SessionId> {
    lock(&worker.shared)
        .state
        .as_ref()
        .and_then(|state| state.pane(pane))
        .and_then(|pane| pane.session)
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
    let pane = panes(&worker);
    let views = || {
        lock(&worker.shared)
            .views
            .keys()
            .copied()
            .collect::<Vec<_>>()
    };

    worker.send(Action::New(None))?;
    wait("the second tab", || {
        panes(&worker) != pane && views().iter().any(|id| panes(&worker).contains(id))
    })?;
    worker.send(Action::CycleTab(true))?;
    wait("the first tab", || {
        panes(&worker) == pane && views() == pane
    })?;
    assert!(shows(&worker, "running"));

    worker.send(Action::CheckClose)?;
    wait("the last screen to go with its pane", || {
        views().iter().all(|id| !pane.contains(id))
    })?;
    Ok(())
}

fn smaller_pane_after_output(height: u16) -> std::result::Result<View, Box<dyn Error>> {
    let saved = Size { cols: 40, rows: 10 };
    let mut rows = screen(saved, "first");
    rows[9].runs = screen(saved, "problem").remove(0).runs;
    Ok(View::restored(
        Server::new()?.session,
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
    ))
}

fn visible(view: &View, height: u16) -> Vec<String> {
    let grid = view.scroll.grid(&view.terminal.grid);
    (0..usize::from(height))
        .map(|y| {
            grid.content_row(view.start(usize::from(height)) + y)
                .unwrap_or_default()
                .iter()
                .map(|run| run.text.as_str())
                .collect()
        })
        .collect()
}

#[test]
fn a_smaller_pane_still_shows_the_last_output_above_a_free_row() -> Test {
    let view = smaller_pane_after_output(4)?;

    assert_eq!(visible(&view, 4)[2..], ["problem", ""]);
    Ok(())
}

#[test]
fn a_last_screen_without_saved_history_can_still_be_scrolled_back() -> Test {
    let mut view = smaller_pane_after_output(4)?;
    let request = view
        .scroll
        .by(20, &view.terminal.grid, 4)
        .ok_or("no history request")?;

    let next = view.scroll.receive(
        request,
        Err(ClientError::Server(ErrorReply {
            code: ErrorCode::SavedContentUnavailable,
            message: "not saved".into(),
        })),
        4,
    );

    assert_eq!(next, None);
    assert_eq!(visible(&view, 4)[0], "first");
    Ok(())
}

#[test]
fn a_server_stop_keeps_the_pane_and_starts_a_new_shell_in_its_last_folder() -> Test {
    for (folder, started_in) in [("/work/nested", "/work/nested"), ("/work/gone", "/work")] {
        let directory = tempfile::tempdir()?;
        let server = Server::new()?;
        let connection = server.connect()?;
        let worker = start(&directory, connection.client.clone())?;
        wait("the running shell", || shows(&worker, "running"))?;
        let pane = panes(&worker);
        lock(&connection.events).send(
            CONTROL,
            &Message::SessionMetadata {
                session: server.session,
                metadata: SessionMetadata {
                    title: String::new(),
                    directory: ServerPath::from(folder),
                    process: None,
                },
            },
        )?;
        wait("the folder to be remembered", || {
            lock(&worker.shared)
                .state
                .as_ref()
                .and_then(|state| state.pane(pane[0]))
                .is_some_and(|pane| pane.directory == ServerPath::from(folder))
        })?;

        server.end(&connection, ExitReason::ServerStopped)?;
        lock(&connection.events).send(CONTROL, &Message::ServerRestarting)?;

        wait("the disconnect", || lock(&worker.shared).client.is_none())?;
        assert_eq!(panes(&worker), pane);
        assert_eq!(session(&worker, pane[0]), Some(server.session));
        assert!(shows(&worker, "running"));
        drop(worker);

        let worker = start(&directory, server.connect()?.client)?;
        wait("the new shell", || {
            session(&worker, pane[0]).is_some_and(|session| session != server.session)
        })?;
        assert_eq!(panes(&worker), pane);
        assert_eq!(
            lock(&server.created).last(),
            Some(&Creation {
                directory: ServerPath::from(started_in),
                resume_from: Some(server.session),
            })
        );
        assert_eq!(*lock(&server.closed), []);
    }
    Ok(())
}

#[test]
fn a_shell_that_could_not_start_again_is_retried_on_the_next_connection() -> Test {
    let directory = tempfile::tempdir()?;
    let server = Server::new()?;
    let worker = start(&directory, server.connect()?.client)?;
    wait("the running shell", || shows(&worker, "running"))?;
    let pane = panes(&worker);
    drop(worker);
    *lock(&server.ended) = Some(ExitReason::ServerStopped);
    server.stopping.store(true, Ordering::Release);

    let worker = start(&directory, server.connect()?.client)?;
    wait("the refusal", || {
        lock(&worker.shared)
            .state
            .as_ref()
            .and_then(|state| state.pane(pane[0]))
            .is_some_and(|pane| pane.error.is_some())
    })?;
    drop(worker);
    server.stopping.store(false, Ordering::Release);

    let worker = start(&directory, server.connect()?.client)?;
    wait("the new shell", || {
        session(&worker, pane[0]).is_some_and(|session| session != server.session)
    })?;
    assert_eq!(panes(&worker), pane);
    assert_eq!(
        lock(&server.created)
            .last()
            .and_then(|creation| creation.resume_from),
        Some(server.session)
    );
    Ok(())
}

#[test]
fn a_shell_that_could_not_start_again_replaces_its_old_screen_with_the_error() -> Test {
    let directory = tempfile::tempdir()?;
    let server = Server::new()?;
    let connection = server.connect()?;
    let worker = start(&directory, connection.client.clone())?;
    wait("the running shell", || shows(&worker, "running"))?;
    let pane = panes(&worker);
    server.listen(&directory)?;
    server.stopping.store(true, Ordering::Release);

    server.end(&connection, ExitReason::ServerStopped)?;
    lock(&connection.events).send(CONTROL, &Message::ServerRestarting)?;

    wait("the refusal", || {
        lock(&worker.shared)
            .state
            .as_ref()
            .and_then(|state| state.pane(pane[0]))
            .is_some_and(|pane| pane.error.is_some())
    })?;
    assert!(!shows(&worker, "running"));
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Returned {
    Failed,
    Closed,
    Renewed,
}

#[test]
fn a_shell_that_ended_while_away_is_kept_closed_or_started_again_by_how_it_ended() -> Test {
    for (reason, this_run, returned) in [
        (ExitReason::Exited(1), false, Returned::Failed),
        (ExitReason::Exited(0), true, Returned::Closed),
        (ExitReason::Signaled(9), false, Returned::Renewed),
        (ExitReason::Signaled(9), true, Returned::Failed),
        (ExitReason::Ended, true, Returned::Closed),
        (ExitReason::ServerStopped, false, Returned::Renewed),
    ] {
        let directory = tempfile::tempdir()?;
        let server = Server::new()?;
        let worker = start(&directory, server.connect()?.client)?;
        wait("the running shell", || shows(&worker, "running"))?;
        let pane = panes(&worker);
        drop(worker);
        *lock(&server.ended) = Some(reason);
        server.this_run.store(this_run, Ordering::Release);

        let worker = start(&directory, server.connect()?.client)?;
        connected(&worker)?;

        match returned {
            Returned::Failed => {
                assert_eq!(panes(&worker), pane, "{reason:?}");
                wait("the last output", || shows(&worker, "problem"))?;
            }
            Returned::Closed => assert_eq!(panes(&worker), [], "{reason:?}"),
            Returned::Renewed => {
                wait("the new shell", || {
                    session(&worker, pane[0]).is_some_and(|session| session != server.session)
                })?;
                assert_eq!(panes(&worker), pane, "{reason:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_connection_lost_or_timed_out_while_it_is_set_up_is_retried() -> Test {
    let identify: fn(&RequestBody) -> bool =
        |request| matches!(request, RequestBody::IdentifyClient(_));
    let catalog: fn(&RequestBody) -> bool =
        |request| matches!(request, RequestBody::ReadCatalog { .. });
    let sessions: fn(&RequestBody) -> bool = |request| matches!(request, RequestBody::ListSessions);
    let saved_screen: fn(&RequestBody) -> bool =
        |request| matches!(request, RequestBody::ReadSavedScreen(_));
    for (step, at, silent) in [
        ("identify", identify, false),
        ("catalog", catalog, false),
        ("sessions", sessions, false),
        ("saved screen", saved_screen, false),
        ("catalog timeout", catalog, true),
    ] {
        let directory = tempfile::tempdir()?;
        let server = Server::new()?;
        server.listen(&directory)?;
        let connection = server.connect()?;
        let worker = start(&directory, connection.client.clone())?;
        wait("the running shell", || shows(&worker, "running"))?;
        *lock(&server.ended) = Some(ExitReason::Exited(1));
        *lock(&server.interrupt) = Some(Interrupt { at, silent });

        connection.client.disconnect();

        wait(step, || {
            let shared = lock(&worker.shared);
            shared.exit.is_some() || lock(&server.interrupt).is_none() && shared.client.is_some()
        })?;
        assert_eq!(lock(&worker.shared).exit, None, "{step}");
        wait("the last output", || shows(&worker, "problem"))?;
    }
    Ok(())
}

#[test]
fn a_connection_lost_while_home_is_created_is_retried() -> Test {
    let directory = tempfile::tempdir()?;
    let server = Server::new()?;
    server.homeless.store(true, Ordering::Release);
    *lock(&server.interrupt) = Some(Interrupt {
        at: |request| matches!(request, RequestBody::MutateProject(_)),
        silent: false,
    });
    server.listen(&directory)?;

    let worker = start(&directory, server.connect()?.client)?;

    wait("the connection", || {
        let shared = lock(&worker.shared);
        shared.exit.is_some() || shared.client.is_some()
    })?;
    assert_eq!(lock(&worker.shared).exit, None);
    assert_eq!(lock(&server.added).len(), 1);
    Ok(())
}

#[test]
fn a_different_server_after_a_reconnect_stops_the_terminal_ui() -> Test {
    let directory = tempfile::tempdir()?;
    let connection = Server::new()?.connect()?;
    let worker = start(&directory, connection.client.clone())?;
    wait("the running shell", || shows(&worker, "running"))?;
    Server::new()?.listen(&directory)?;

    connection.client.disconnect();

    wait("the terminal UI to stop", || {
        lock(&worker.shared).exit.is_some()
    })?;
    assert!(matches!(lock(&worker.shared).exit, Some(Err(_))));
    Ok(())
}
