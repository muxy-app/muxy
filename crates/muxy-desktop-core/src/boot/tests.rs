use super::*;
use std::error::Error;
use std::time::Duration;

use muxy_protocol::wire::{Decoder, Encoder};
use muxy_protocol::{
    CONTROL, ClientId, ErrorReply, Message, ReplyBody, RequestBody, SUPPORTED, ServerInfo,
    SessionClient,
};

type TestResult = Result<(), Box<dyn Error + Send + Sync>>;

#[test]
fn a_terminal_and_its_frames_pass_running_requests_while_other_events_wait() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    delivery.pending = 2;
    let pane = PaneId::new();
    delivery.start(&attach_work(7, pane));
    let catalog = ClientEvent::CatalogChanged { revision: 1 };
    assert!(delivery.event(catalog.clone())?.is_empty());
    assert!(matches!(
        delivery.event(attached_event(7, ChannelId(1))?)?.as_slice(),
        [Update::Attached { pane: attached, created: true, .. }] if *attached == pane
    ));
    assert!(matches!(
        delivery.event(frame_event(ChannelId(1)))?.as_slice(),
        [Update::Event(ClientEvent::Frame {
            channel: ChannelId(1),
            ..
        })]
    ));
    assert!(delivery.event(ClientEvent::Disconnected)?.is_empty());
    assert!(delivery.flush().is_empty());
    assert!(delivery.complete(None).is_empty());
    let ready = delivery.complete(None);
    assert!(matches!(
        ready.as_slice(),
        [Update::Event(event), Update::Event(ClientEvent::Disconnected), Update::Flushed] if *event == catalog
    ));
    Ok(())
}

#[test]
fn events_wait_for_a_terminal_whose_attach_returned_first() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    delivery.pending = 1;
    delivery.start(&attach_work(3, PaneId::new()));
    assert!(delivery.complete(None).is_empty());
    let session = SessionId::from(std::num::NonZeroU64::MIN);
    let ended = ClientEvent::SessionEnded {
        session,
        reason: muxy_protocol::ExitReason::Ended,
    };
    assert!(delivery.flush().is_empty());
    let ready = delivery.event(attached_event(3, ChannelId(1))?)?;
    assert!(matches!(
        ready.as_slice(),
        [Update::Attached { .. }, Update::Flushed]
    ));
    assert!(matches!(
        delivery.event(ended.clone())?.as_slice(),
        [Update::Event(event)] if *event == ended
    ));
    Ok(())
}

#[test]
fn a_session_that_ends_after_its_terminal_arrived_closes_while_requests_run() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    delivery.pending = 2;
    delivery.start(&attach_work(5, PaneId::new()));
    let session = SessionId::from(std::num::NonZeroU64::MIN);
    let ended = ClientEvent::SessionEnded {
        session,
        reason: muxy_protocol::ExitReason::Ended,
    };
    delivery.event(attached_event(5, ChannelId(1))?)?;
    assert!(matches!(
        delivery.event(ended.clone())?.as_slice(),
        [Update::Event(event)] if *event == ended
    ));
    Ok(())
}

#[test]
fn a_terminal_nobody_waits_for_is_detached_and_a_close_check_reads_its_process() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    assert!(delivery.event(attached_event(9, ChannelId(4))?)?.is_empty());
    assert_eq!(delivery.take_strays(), [ChannelId(4)]);
    let check = CloseCheckId::new();
    delivery.pending = 1;
    delivery.start(&Work::CheckClose {
        check,
        session: SessionId::from(std::num::NonZeroU64::MIN),
        size: Size { cols: 80, rows: 24 },
    });
    assert!(matches!(
        delivery.event(attached_event(check.tag(), ChannelId(5))?)?.as_slice(),
        [Update::CloseChecked { check: checked, result: Ok(None), .. }] if *checked == check
    ));
    assert_eq!(delivery.take_strays(), []);
    Ok(())
}

#[test]
fn a_failed_attach_stops_waiting_for_its_terminal() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    let pane = PaneId::new();
    delivery.pending = 1;
    delivery.start(&attach_work(2, pane));
    delivery.complete(Some(Update::AttachFailed {
        pane,
        session: None,
        created: false,
        error: ClientError::Timeout,
    }));
    assert!(matches!(delivery.flush().as_slice(), [Update::Flushed]));
    assert!(delivery.event(attached_event(2, ChannelId(1))?)?.is_empty());
    assert_eq!(delivery.take_strays(), [ChannelId(1)]);
    Ok(())
}

fn attach_work(tag: u64, pane: PaneId) -> Work {
    Work::Attach {
        tag,
        pane,
        project: muxy_protocol::ProjectId::new(),
        session: None,
        directory: PathBuf::from("/tmp"),
        size: Size { cols: 80, rows: 24 },
        environment: BTreeMap::new(),
        colors: None,
        resume_from: None,
    }
}

fn attached_event(
    tag: u64,
    channel: ChannelId,
) -> Result<ClientEvent, Box<dyn Error + Send + Sync>> {
    let Update::Attached {
        session,
        mut attachment,
        ..
    } = attachment_update(channel)?
    else {
        return Err("expected an attachment".into());
    };
    attachment.process = None;
    Ok(ClientEvent::Attached {
        tag,
        session,
        attachment: Box::new(attachment),
    })
}

fn attachment_update(channel: ChannelId) -> Result<Update, Box<dyn Error + Send + Sync>> {
    let snapshot = Message::samples()
        .into_iter()
        .find_map(|message| match message {
            Message::Reply {
                body: ReplyBody::Attached { snapshot, .. },
                ..
            } => Some(snapshot),
            _ => None,
        })
        .ok_or("missing attachment sample")?;
    Ok(Update::Attached {
        pane: PaneId::new(),
        session: SessionId::from(std::num::NonZeroU64::MIN),
        attachment: Attachment {
            terminal: muxy_client::AttachedTerminal::new(
                channel,
                muxy_client::RunGrid::from_snapshot(&snapshot),
            ),
            server_input: false,
            title: snapshot.title,
            directory: snapshot.directory,
            process: None,
        },
        created: true,
    })
}

fn frame_event(channel: ChannelId) -> ClientEvent {
    ClientEvent::Frame {
        channel,
        frame: muxy_protocol::ScreenFrame {
            size: Size { cols: 80, rows: 24 },
            graphics: None,
            seq: 1,
            reset: false,
            rows: Vec::new(),
            cursor: muxy_protocol::Cursor {
                shape: muxy_protocol::CursorShape::default(),
                row: 0,
                col: 0,
                visible: true,
            },
            modes: muxy_protocol::Modes::default(),
        },
    }
}

#[test]
fn events_that_wait_fold_into_the_one_already_waiting_for_the_same_thing() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    delivery.pending = 1;
    let session = SessionId::from(std::num::NonZeroU64::MIN);
    let project = muxy_protocol::ProjectId::new();
    let progress = |percent| ClientEvent::Progress {
        session,
        progress: muxy_protocol::SessionProgress {
            progress: Some(muxy_protocol::TerminalProgress {
                state: muxy_protocol::ProgressState::Running,
                percent: Some(percent),
            }),
            completed: 0,
        },
    };
    let files = |path: &str| ClientEvent::FilesChanged {
        project,
        changes: muxy_protocol::FileChanges {
            paths: vec![muxy_protocol::ServerPath::from(path)],
            rescan: false,
        },
    };
    for event in [
        ClientEvent::SessionsChanged { revision: 4 },
        progress(10),
        files("a"),
        ClientEvent::GitChanged { project },
        ClientEvent::SessionsChanged { revision: 3 },
        progress(20),
        files("b"),
        ClientEvent::GitChanged { project },
        ClientEvent::CatalogChanged { revision: 1 },
    ] {
        assert!(delivery.event(event)?.is_empty());
    }
    let ready: Vec<_> = delivery
        .complete(None)
        .into_iter()
        .filter_map(|update| match update {
            Update::Event(event) => Some(event),
            _ => None,
        })
        .collect();
    let mut combined = files("a");
    combined.merge(files("b"));
    assert_eq!(
        ready,
        [
            ClientEvent::SessionsChanged { revision: 4 },
            progress(20),
            combined,
            ClientEvent::GitChanged { project },
            ClientEvent::CatalogChanged { revision: 1 },
        ]
    );
    Ok(())
}

#[test]
fn a_deferred_server_stop_leaves_its_panes_for_the_next_restore() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    delivery.pending = 1;
    let session = SessionId::from(std::num::NonZeroU64::new(7).ok_or("zero session")?);
    let stopped = ClientEvent::SessionEnded {
        session,
        reason: muxy_protocol::ExitReason::ServerStopped,
    };
    assert!(delivery.event(stopped.clone())?.is_empty());
    let ready = delivery.complete(None);
    assert!(
        ready
            .iter()
            .any(|update| matches!(update, Update::Event(event) if *event == stopped))
    );
    assert!(
        !ready
            .iter()
            .any(|update| matches!(update, Update::CloseSessionPanes(_)))
    );
    Ok(())
}

#[test]
fn a_deferred_failed_exit_leaves_its_panes_to_show_the_output() -> TestResult {
    for reason in [
        muxy_protocol::ExitReason::Exited(1),
        muxy_protocol::ExitReason::Signaled(9),
    ] {
        let mut delivery = delivery::Delivery::default();
        delivery.pending = 1;
        let session = SessionId::from(std::num::NonZeroU64::new(7).ok_or("zero session")?);
        let failed = ClientEvent::SessionEnded { session, reason };
        assert!(delivery.event(failed.clone())?.is_empty());
        let ready = delivery.complete(None);
        assert!(
            ready
                .iter()
                .any(|update| matches!(update, Update::Event(event) if *event == failed))
        );
    }
    Ok(())
}

#[test]
fn a_full_event_buffer_preserves_the_only_disconnect_after_history_completion() -> TestResult {
    let mut delivery = delivery::Delivery::default();
    delivery.pending = 1;
    for id in 1..=1024 {
        assert!(matches!(
            delivery
                .event(ClientEvent::SessionEnded {
                    session: SessionId::from(std::num::NonZeroU64::new(id).ok_or("zero session")?),
                    reason: muxy_protocol::ExitReason::Ended,
                })?
                .as_slice(),
            [Update::CloseSessionPanes(_)]
        ));
    }
    assert!(delivery.event(ClientEvent::Disconnected)?.is_empty());
    assert!(delivery.flush().is_empty());
    let ready = delivery.complete(Some(Update::History {
        pane: PaneId::new(),
        request: HistoryRequest::recent(),
        result: Err(ClientError::Disconnected),
    }));
    assert!(matches!(ready.first(), Some(Update::History { .. })));
    assert!(matches!(
        &ready[ready.len() - 2..],
        [Update::Event(ClientEvent::Disconnected), Update::Flushed]
    ));
    assert_eq!(ready.len(), 1027);
    assert!(delivery.event(ClientEvent::Disconnected)?.is_empty());
    Ok(())
}

#[test]
fn a_terminal_resized_quickly_sends_one_size_at_a_time_and_ends_on_the_last() {
    let mut resizes = resizes::Resizes::default();
    let size = |cols| Size { cols, rows: 24 };
    let (left, right) = (ChannelId(1), ChannelId(2));
    assert_eq!(resizes.request(left, size(80)), Some(size(80)));
    assert_eq!(resizes.request(right, size(40)), Some(size(40)));
    assert_eq!(resizes.request(left, size(90)), None);
    assert_eq!(resizes.request(left, size(100)), None);
    assert_eq!(resizes.finish(left), Some(size(100)));
    assert_eq!(resizes.request(left, size(110)), None);
    assert_eq!(resizes.finish(left), Some(size(110)));
    assert_eq!(resizes.finish(left), None);
    assert_eq!(resizes.request(left, size(120)), Some(size(120)));
    assert_eq!(resizes.finish(right), None);
    resizes.reset();
    assert_eq!(resizes.request(left, size(130)), Some(size(130)));
}

#[test]
fn resizing_or_detaching_a_session_that_already_ended_shows_no_error() -> TestResult {
    let client = answering_every_request_with(ErrorReply {
        code: ErrorCode::UnknownSession,
        message: "session 7 does not exist".to_owned(),
    })?;
    let target = Target::Local(PathBuf::from("/nonexistent"));
    let size = Size { cols: 80, rows: 24 };
    assert!(resize_error(client.resize(ChannelId(3), size)).is_none());
    assert!(perform(Work::Detach(ChannelId(3)), &client, &target).is_none());
    Ok(())
}

#[test]
fn a_tab_report_the_server_or_the_full_queue_refuses_is_handed_back() -> TestResult {
    let client = answering_every_request_with(ErrorReply {
        code: ErrorCode::PersistenceFailed,
        message: "disk full".to_owned(),
    })?;
    let target = Target::Local(PathBuf::from("/nonexistent"));
    let report = || Work::WorktreeTabs {
        app: muxy_protocol::OperationId::new(),
        worktrees: Vec::new(),
    };
    for update in [
        perform(report(), &client, &target),
        Some(rejected(report(), ClientError::Timeout)),
    ] {
        assert!(matches!(update, Some(Update::WorktreeTabsRejected(_))));
    }
    Ok(())
}

#[test]
fn a_worktree_that_could_not_be_hidden_is_handed_back_with_the_reason() -> TestResult {
    let client = answering_every_request_with(ErrorReply {
        code: ErrorCode::PersistenceFailed,
        message: "disk full".to_owned(),
    })?;
    let target = Target::Local(PathBuf::from("/nonexistent"));
    let worktree = muxy_protocol::ProjectId::new();
    let hide = || Work::HideWorktree {
        project: worktree,
        hidden: true,
    };
    for update in [
        perform(hide(), &client, &target),
        Some(rejected(hide(), ClientError::Timeout)),
    ] {
        assert!(matches!(
            update,
            Some(Update::WorktreeHidden { project, hidden: true, result: Err(_) })
                if project == worktree
        ));
    }
    Ok(())
}

#[test]
fn terminal_requests_lost_with_the_connection_show_no_error() -> TestResult {
    let client = answering_every_request_with(ErrorReply {
        code: ErrorCode::BadSize,
        message: "bad size".to_owned(),
    })?;
    client.disconnect();
    let target = Target::Local(PathBuf::from("/nonexistent"));
    let size = Size { cols: 80, rows: 24 };
    assert!(resize_error(client.resize(ChannelId(3), size)).is_none());
    assert!(perform(Work::Detach(ChannelId(3)), &client, &target).is_none());
    Ok(())
}

#[test]
fn a_resize_the_server_refuses_for_another_reason_still_shows_an_error() -> TestResult {
    let client = answering_every_request_with(ErrorReply {
        code: ErrorCode::BadSize,
        message: "bad size".to_owned(),
    })?;
    let size = Size { cols: 80, rows: 24 };
    assert!(matches!(
        resize_error(client.resize(ChannelId(3), size)),
        Some(Update::Error(_))
    ));
    Ok(())
}

#[test]
fn a_plain_ssh_startup_keeps_the_extension_connection_non_interactive() -> TestResult {
    let remote = muxy_client::bridge::command(Start::IfNeeded);
    for program in ["ssh", "/usr/bin/ssh"] {
        let saved = SshTarget::custom_command(&format!("{program} dev@box"))?;
        let batch = saved.as_plain_ssh().ok_or("not a plain SSH command")?;
        let (updates, _received) = async_channel::unbounded();
        let (calls, attempts) = mpsc::channel();
        let worker = worker_with_ssh(
            ServerId::new(),
            Target::Ssh(saved),
            updates,
            Arc::new(move |target, start| {
                calls
                    .send((target.clone(), start))
                    .map_err(|_| std::io::Error::other("test SSH listener is closed"))?;
                answer_requests(|request| match request {
                    RequestBody::IdentifyClient(kind) => {
                        ReplyBody::ClientIdentified(SessionClient {
                            id: ClientId::from_u128(1),
                            kind,
                        })
                    }
                    RequestBody::StreamImages => ReplyBody::ImagesStreamed,
                    RequestBody::ListSessions => ReplyBody::Sessions(vec![]),
                    _ => ReplyBody::Error(ErrorReply {
                        code: ErrorCode::Unsupported,
                        message: "unexpected test request".into(),
                    }),
                })
            }),
        )?;
        let attempt = || attempts.recv_timeout(Duration::from_secs(5));
        let send = |generation, request| {
            worker
                .send((generation, request))
                .map_err(|_| "worker stopped")
        };
        send(1, Work::ConnectWithSsh(Box::new(batch)))?;
        let (primary, start) = attempt()?;
        assert_eq!(start, Start::IfNeeded);
        let command = primary.command(remote)?;
        assert_eq!(command.get_program(), program);
        let args: Vec<_> = command.get_args().collect();
        assert!(args.windows(2).any(|pair| pair == ["-o", "BatchMode=yes"]));
        assert!(
            args.windows(3)
                .any(|tail| tail == ["--", "dev@box", remote])
        );

        let (reply, result) = async_channel::bounded(1);
        send(1, Work::ExtensionConnection(reply))?;
        let (extension, start) = attempt()?;
        assert_eq!(start, Start::Never);
        assert_eq!(extension, primary);
        drop(result);

        send(2, Work::Connect)?;
        let (manual, start) = attempt()?;
        assert_eq!(start, Start::IfNeeded);
        let command = manual.command(remote)?;
        assert_eq!(command.get_program(), program);
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["dev@box", remote]);
        send(2, Work::Stop)?;
    }
    Ok(())
}

#[test]
fn fresh_profile_is_true_only_before_state_is_saved() -> TestResult {
    let profile = tempfile::tempdir()?;
    let path = profile.path().join("desktop-state.json");
    assert!(is_fresh_profile(&path));
    store::save(&path, &AppState::bootstrap()?)?;
    assert!(!is_fresh_profile(&path));
    Ok(())
}

fn answering_every_request_with(error: ErrorReply) -> Result<Client, ClientError> {
    answer_requests(move |_| ReplyBody::Error(error.clone()))
}

fn answer_requests(
    answer: impl Fn(RequestBody) -> ReplyBody + Send + 'static,
) -> Result<Client, ClientError> {
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    let mut decoder = Decoder::new(server.try_clone()?);
    let mut encoder = Encoder::new(server);
    thread::spawn(move || {
        if decoder.next().is_err() {
            return;
        }
        let hello = Message::HelloReply {
            versions: SUPPORTED.to_vec(),
            server: ServerInfo::current(),
            features: Vec::new(),
        };
        if encoder.send(CONTROL, &hello).is_err() {
            return;
        }
        while let Ok((_, Message::Request { id, body })) = decoder.next() {
            let reply = Message::Reply {
                id,
                body: answer(body),
            };
            if encoder.send(CONTROL, &reply).is_err() {
                return;
            }
        }
    });
    Client::from_stream(Box::new(client))
}
