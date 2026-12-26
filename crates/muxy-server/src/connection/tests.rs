use std::sync::{Arc, mpsc};

use crate::{Registry, ServerSettings};

use super::Connection;

#[test]
fn a_phone_that_connects_first_never_receives_desktop_notifications() {
    let (sender, _events) = mpsc::channel();
    let registry = Registry::new(ServerSettings::default(), sender);
    let project = crate::test_support::add_project(&registry);
    let session = muxy_protocol::SessionId::new(1).expect("nonzero");
    registry.activity.update(
        muxy_protocol::AgentActivity {
            session,
            project,
            provider: muxy_protocol::AgentProvider::Claude,
            state: muxy_protocol::AgentState::Blocked,
            title: None,
        },
        false,
    );
    let events: Vec<_> = registry
        .activity
        .snapshot()
        .events
        .iter()
        .map(|event| event.id)
        .collect();
    let phone = Arc::new(Connection::for_device(
        Arc::clone(&registry.notifier),
        muxy_protocol::DeviceId::new(),
        muxy_protocol::DeviceKind::Phone,
    ));
    registry.notifier.register(&phone);
    let desktop = Arc::new(Connection::new(Arc::clone(&registry.notifier)));
    desktop.identify(muxy_protocol::ClientKind::Desktop);
    registry.notifier.register(&desktop);
    assert_ne!(events, Vec::<u64>::new());
    assert_eq!(registry.claim_activity(&phone, &events), Vec::<u64>::new());
    assert_eq!(registry.claim_activity(&desktop, &events), events);
}

#[test]
fn a_catalog_change_reaches_a_watching_connection_which_is_otherwise_quiet()
-> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;

    use muxy_protocol::wire::{Decoder, Encoder, WireError};
    use muxy_protocol::{CONTROL, Message, ProjectMutation, ReplyBody, RequestBody, RequestId};

    let (sender, _requests) = mpsc::channel();
    let registry = Arc::new(Registry::new(ServerSettings::default(), sender));
    let project = crate::test_support::add_project(&registry);
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    let serving = Arc::clone(&registry);
    let connection = std::thread::spawn(move || super::serve(Box::new(server), serving));
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut decoder = Decoder::new(client.try_clone()?);
    let mut encoder = Encoder::new(client.try_clone()?);
    encoder.send(
        CONTROL,
        &Message::Hello {
            versions: muxy_protocol::SUPPORTED.to_vec(),
        },
    )?;
    assert!(matches!(
        decoder.next()?,
        (CONTROL, Message::HelloReply { .. })
    ));
    let id = RequestId(1);
    encoder.send(
        CONTROL,
        &Message::Request {
            id,
            body: RequestBody::ReadCatalog {
                after: None,
                revision: None,
            },
        },
    )?;
    match decoder.next()? {
        (
            CONTROL,
            Message::Reply {
                id: replied,
                body: ReplyBody::Catalog(_),
            },
        ) if replied == id => {}
        other => return Err(format!("expected the catalog, got {other:?}").into()),
    }

    let revision = registry.mutate_project(&muxy_protocol::ProjectIntent {
        operation: muxy_protocol::OperationId::new(),
        mutation: ProjectMutation::Patch {
            project,
            patch: muxy_protocol::ProjectPatch::Name("Renamed".into()),
        },
    })?;
    assert_eq!(
        decoder.next()?,
        (
            CONTROL,
            Message::Changed {
                topic: muxy_protocol::Topic::Catalog,
                revision
            }
        )
    );
    assert!(matches!(
        decoder.next()?,
        (
            CONTROL,
            Message::Changed {
                topic: muxy_protocol::Topic::Sessions,
                ..
            }
        )
    ));

    client.set_read_timeout(Some(Duration::from_millis(300)))?;
    match decoder.next() {
        Err(WireError::Io(error))
            if matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) => {}
        other => return Err(format!("an idle connection sent {other:?}").into()),
    }
    client.shutdown(std::net::Shutdown::Both)?;
    connection
        .join()
        .map_err(|_| "connection panicked")?
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[test]
fn every_session_ended_reaches_connections_before_they_close_at_shutdown()
-> Result<(), Box<dyn std::error::Error>> {
    let (sender, _requests) = mpsc::channel();
    let registry = Registry::new(
        ServerSettings {
            default_shell: Some(crate::test_support::shell()),
            ..ServerSettings::default()
        },
        sender,
    );
    let connection = Arc::new(Connection::new(Arc::clone(&registry.notifier)));
    registry.notifier.register(&connection);
    let project = crate::test_support::add_project(&registry);
    let size = muxy_protocol::Size { cols: 80, rows: 24 };
    let mut sessions: Vec<_> = (0..8)
        .map(|_| {
            registry
                .create_project_session(
                    project,
                    muxy_protocol::OperationId::new(),
                    &crate::test_support::folder(),
                    size,
                )
                .map(|info| info.id)
        })
        .collect::<Result<_, _>>()?;
    registry.shutdown();
    registry.wait_stopped();
    registry.close_connections();
    let mut ended: Vec<_> = connection
        .take_control()
        .into_iter()
        .filter_map(|message| match message {
            muxy_protocol::Message::SessionEnded { session, .. } => Some(session),
            _ => None,
        })
        .collect();
    sessions.sort();
    ended.sort();
    assert_eq!(ended, sessions);
    Ok(())
}

#[test]
fn connections_of_one_owner_share_its_references_until_the_last_one_closes()
-> Result<(), Box<dyn std::error::Error>> {
    use muxy_protocol::{Message, OperationId};

    let (sender, _requests) = mpsc::channel();
    let registry = Registry::new(
        ServerSettings {
            default_shell: Some(crate::test_support::shell()),
            ..ServerSettings::default()
        },
        sender,
    );
    let connect = || {
        let connection = Arc::new(Connection::new(Arc::clone(&registry.notifier)));
        registry.notifier.register(&connection);
        connection
    };
    let introduced = |connection: &Connection| {
        connection
            .take_control()
            .iter()
            .filter(|message| matches!(message, Message::SessionMetadata { .. }))
            .count()
    };
    let project = crate::test_support::add_project(&registry);
    let session = registry
        .create_project_session(
            project,
            OperationId::new(),
            &crate::test_support::folder(),
            muxy_protocol::Size { cols: 80, rows: 24 },
        )?
        .id;
    let owner = Some(OperationId::new());
    let (first, second) = (connect(), connect());

    registry.set_references(&first, owner, 2, &[session]);
    registry.set_references(&second, owner, 1, &[]);
    assert!(first.references(session, false) && second.references(session, false));
    assert_eq!((introduced(&first), introduced(&second)), (1, 1));

    registry.set_references(&first, owner, 3, &[]);
    registry.set_references(&first, owner, 4, &[session]);
    assert_eq!((introduced(&first), introduced(&second)), (1, 1));
    registry.set_references(&second, owner, 5, &[]);
    assert!(!first.references(session, false));

    let other = Some(OperationId::new());
    registry.set_references(&second, other, 1, &[session]);
    assert!(second.references(session, false) && !first.references(session, false));

    for connection in [&first, &second] {
        connection.close();
        registry.connection_closed(connection);
    }
    let returning = connect();
    registry.set_references(&returning, owner, 1, &[session]);
    assert!(returning.references(session, false));
    registry.shutdown();
    registry.wait_stopped();
    Ok(())
}

#[test]
fn local_apps_learn_which_saved_files_the_server_could_not_read()
-> Result<(), Box<dyn std::error::Error>> {
    use std::path::PathBuf;
    use std::time::Duration;

    use muxy_protocol::wire::{Decoder, Encoder};
    use muxy_protocol::{CONTROL, Message};

    let directory = std::env::temp_dir().join(format!(
        "muxy-unreadable-{}",
        muxy_protocol::OperationId::new()
    ));
    let sessions = directory.join("sessions");
    std::fs::create_dir_all(&sessions)?;
    std::fs::write(sessions.join("catalog.json"), "damaged {")?;
    std::fs::write(directory.join("remote.json"), "damaged {")?;
    let (sender, _requests) = mpsc::channel();
    let registry = Arc::new(
        Registry::persistent(ServerSettings::default(), sender, &sessions)?
            .with_remote_access(crate::RemoteAccess::open(directory.join("remote.json"))?),
    );
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    let serving = Arc::clone(&registry);
    let connection = std::thread::spawn(move || super::serve(Box::new(server), serving));
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut decoder = Decoder::new(client.try_clone()?);
    Encoder::new(client.try_clone()?).send(
        CONTROL,
        &Message::Hello {
            versions: muxy_protocol::SUPPORTED.to_vec(),
        },
    )?;
    let (CONTROL, Message::HelloReply { server, .. }) = decoder.next()? else {
        return Err("expected HelloReply".into());
    };
    let mut kept: Vec<_> = server
        .unreadable
        .iter()
        .map(|file| PathBuf::from(file.kept_as.clone()))
        .collect();
    kept.sort();
    assert_eq!(kept.len(), 2);
    assert!(kept[0].starts_with(&directory) && kept[1].starts_with(&sessions));
    for path in kept {
        assert_eq!(std::fs::read_to_string(path)?, "damaged {");
    }
    client.shutdown(std::net::Shutdown::Both)?;
    let _ = connection.join();
    drop(registry);
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

type Wire = (
    muxy_protocol::wire::Encoder<muxy_protocol::transport::LocalStream>,
    muxy_protocol::wire::Decoder<muxy_protocol::transport::LocalStream>,
);

type Serving = std::thread::JoinHandle<Result<(), muxy_protocol::wire::WireError>>;

fn greeted(
    registry: &Arc<Registry>,
    client: &muxy_protocol::transport::LocalStream,
    server: muxy_protocol::transport::LocalStream,
) -> Result<(Wire, Serving), Box<dyn std::error::Error>> {
    use muxy_protocol::wire::{Decoder, Encoder};
    use muxy_protocol::{CONTROL, Message};

    let serving = Arc::clone(registry);
    let connection = std::thread::spawn(move || super::serve(Box::new(server), serving));
    client.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut decoder = Decoder::new(client.try_clone()?);
    let mut encoder = Encoder::new(client.try_clone()?);
    encoder.send(
        CONTROL,
        &Message::Hello {
            versions: muxy_protocol::SUPPORTED.to_vec(),
        },
    )?;
    assert!(matches!(
        decoder.next()?,
        (CONTROL, Message::HelloReply { .. })
    ));
    Ok(((encoder, decoder), connection))
}

fn listed_name(
    (encoder, decoder): &mut Wire,
    project: muxy_protocol::ProjectId,
    id: u32,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    use muxy_protocol::{CONTROL, Message, ReplyBody, RequestBody, RequestId};

    encoder.send(
        CONTROL,
        &Message::Request {
            id: RequestId(id),
            body: RequestBody::ListProjectSessions {
                project,
                after: None,
                revision: None,
            },
        },
    )?;
    loop {
        match decoder.next()? {
            (
                CONTROL,
                Message::Reply {
                    body: ReplyBody::ProjectSessions(page),
                    ..
                },
            ) => return Ok(page.sessions.into_iter().find_map(|listed| listed.name)),
            (CONTROL, Message::Changed { .. }) => {}
            other => return Err(format!("expected sessions, got {other:?}").into()),
        }
    }
}

#[test]
fn a_session_name_reaches_listing_clients_with_a_sessions_change()
-> Result<(), Box<dyn std::error::Error>> {
    use muxy_protocol::{CONTROL, Message, ReplyBody, RequestBody, RequestId, SessionId, Topic};

    let (sender, _requests) = mpsc::channel();
    let registry = Arc::new(Registry::new(ServerSettings::default(), sender));
    let project = crate::test_support::add_project(&registry);
    let session = SessionId::new(1).expect("nonzero");
    registry.catalog.reserve(
        muxy_protocol::OperationId::new(),
        &muxy_protocol::SessionInfo {
            project,
            id: session,
            directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
        },
    )?;
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    let (mut wire, connection) = greeted(&registry, &client, server)?;
    assert_eq!(listed_name(&mut wire, project, 1)?, None);

    wire.0.send(
        CONTROL,
        &Message::Request {
            id: RequestId(2),
            body: RequestBody::SetSessionName {
                session,
                name: Some("API server".into()),
                replacing: None,
            },
        },
    )?;
    let (mut replied, mut changed) = (false, false);
    while !(replied && changed) {
        match wire.1.next()? {
            (
                CONTROL,
                Message::Reply {
                    body: ReplyBody::SessionNameSet,
                    ..
                },
            ) => replied = true,
            (
                CONTROL,
                Message::Changed {
                    topic: Topic::Sessions,
                    ..
                },
            ) => changed = true,
            (CONTROL, Message::Changed { .. }) => {}
            other => return Err(format!("expected the name to be set, got {other:?}").into()),
        }
    }
    assert_eq!(
        listed_name(&mut wire, project, 3)?.as_deref(),
        Some("API server")
    );

    client.shutdown(std::net::Shutdown::Both)?;
    connection
        .join()
        .map_err(|_| "connection panicked")?
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_metadata_watcher_hears_titles_of_sessions_it_does_not_show()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    use muxy_protocol::{CONTROL, Message, ReplyBody, RequestBody, RequestId};

    let directory = std::env::temp_dir().join(format!(
        "muxy-metadata-{}",
        muxy_protocol::OperationId::new()
    ));
    std::fs::create_dir(&directory)?;
    let shell = directory.join("shell");
    std::fs::write(
        &shell,
        "#!/bin/sh\nprintf '\\033]0;lazygit\\007'\nexec /bin/sleep 60\n",
    )?;
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700))?;
    let (sender, _requests) = mpsc::channel();
    let registry = Arc::new(Registry::new(
        ServerSettings {
            default_shell: Some(shell),
            shell_integration: false,
            ..ServerSettings::default()
        },
        sender,
    ));
    let project = crate::test_support::add_project(&registry);
    let info = registry.create_project_session(
        project,
        muxy_protocol::OperationId::new(),
        &directory,
        muxy_protocol::Size { cols: 80, rows: 24 },
    )?;
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    let ((mut encoder, mut decoder), connection) = greeted(&registry, &client, server)?;
    encoder.send(
        CONTROL,
        &Message::Request {
            id: RequestId(1),
            body: RequestBody::WatchSessionMetadata,
        },
    )?;
    let (mut watched, mut titled) = (false, false);
    while !(watched && titled) {
        match decoder.next()? {
            (
                CONTROL,
                Message::Reply {
                    body: ReplyBody::SessionMetadataWatched,
                    ..
                },
            ) => watched = true,
            (CONTROL, Message::SessionMetadata { session, metadata }) if session == info.id => {
                titled |= metadata.title == "lazygit";
            }
            (CONTROL, Message::Changed { .. }) => {}
            other => return Err(format!("expected session metadata, got {other:?}").into()),
        }
    }
    let shown = registry
        .notifier
        .connections()
        .iter()
        .any(|connection| connection.references(info.id, true));
    assert!(!shown, "watching is not showing the session");

    registry.end(info.id)?;
    loop {
        match decoder.next()? {
            (CONTROL, Message::SessionEnded { session, .. }) if session == info.id => break,
            (CONTROL, Message::SessionMetadata { .. } | Message::Changed { .. }) => {}
            other => return Err(format!("expected the session to end, got {other:?}").into()),
        }
    }
    client.shutdown(std::net::Shutdown::Both)?;
    connection
        .join()
        .map_err(|_| "connection panicked")?
        .map_err(|error| error.to_string())?;
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_session_the_cli_creates_answers_color_queries_with_the_desktop_colors()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU32;
    use std::time::{Duration, Instant};

    use muxy_protocol::{ClientKind, RequestBody, RequestId, TerminalColors};

    let directory =
        std::env::temp_dir().join(format!("muxy-colors-{}", muxy_protocol::ProjectId::new()));
    std::fs::create_dir(&directory)?;
    let reply = directory.join("reply");
    let shell = directory.join("shell");
    std::fs::write(
        &shell,
        format!(
            "#!/bin/sh\nstty raw -echo\nprintf '\\033]11;?\\033\\\\'\nexec cat > '{}'\n",
            reply.display()
        ),
    )?;
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700))?;
    let (sender, _requests) = mpsc::channel();
    let registry = Registry::new(
        ServerSettings {
            default_shell: Some(shell),
            shell_integration: false,
            ..ServerSettings::default()
        },
        sender,
    );
    let request = |connection: &Arc<Connection>, body| {
        super::reader::ordered_request(
            body,
            RequestId(1),
            &registry,
            connection,
            &Mutex::default(),
            &AtomicU32::default(),
        )
    };
    let connect = |kind| {
        let connection = Arc::new(Connection::new(Arc::clone(&registry.notifier)));
        connection.identify(kind);
        registry.notifier.register(&connection);
        connection
    };
    let desktop = connect(ClientKind::Desktop);
    request(
        &desktop,
        RequestBody::SetTerminalColors(TerminalColors {
            background: [0x12, 0x34, 0x56],
            ..TerminalColors::default()
        }),
    )?;
    let project = crate::test_support::add_project(&registry);
    let cli = connect(ClientKind::Cli);
    request(
        &cli,
        RequestBody::CreateSession {
            project,
            operation: muxy_protocol::OperationId::new(),
            directory: muxy_protocol::ServerPath::from(crate::test_support::folder().as_path()),
            size: muxy_protocol::Size { cols: 80, rows: 24 },
            environment: std::collections::BTreeMap::new(),
            colors: None,
            resume_from: None,
        },
    )?;

    let deadline = Instant::now() + Duration::from_secs(10);
    let answer = loop {
        let answer = std::fs::read_to_string(&reply).unwrap_or_default();
        if answer.contains('\\') || Instant::now() > deadline {
            break answer;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    registry.shutdown();
    registry.wait_stopped();
    let _ = std::fs::remove_dir_all(&directory);
    assert!(answer.contains("rgb:1212/3434/5656"), "{answer:?}");
    Ok(())
}

#[test]
fn a_resize_is_answered_while_a_slow_request_holds_the_ordered_worker()
-> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;

    use muxy_protocol::wire::{Decoder, Encoder};
    use muxy_protocol::{
        CONTROL, ChannelId, ErrorCode, Message, ReplyBody, RequestBody, RequestId, Size,
    };

    let (sender, _requests) = mpsc::channel();
    let registry = Arc::new(Registry::new(ServerSettings::default(), sender));
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    let serving = Arc::clone(&registry);
    let connection = std::thread::spawn(move || super::serve(Box::new(server), serving));
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut decoder = Decoder::new(client.try_clone()?);
    let mut encoder = Encoder::new(client.try_clone()?);
    encoder.send(
        CONTROL,
        &Message::Hello {
            versions: muxy_protocol::SUPPORTED.to_vec(),
        },
    )?;
    assert!(matches!(
        decoder.next()?,
        (CONTROL, Message::HelloReply { .. })
    ));

    let held = registry.session_operation();
    let (discard, resize) = (RequestId(1), RequestId(2));
    encoder.send(
        CONTROL,
        &Message::Request {
            id: discard,
            body: RequestBody::DiscardSession(muxy_protocol::SessionId::new(9).ok_or("zero")?),
        },
    )?;
    encoder.send(
        CONTROL,
        &Message::Request {
            id: resize,
            body: RequestBody::Resize {
                channel: ChannelId(1),
                size: Size { cols: 80, rows: 24 },
            },
        },
    )?;
    match decoder.next()? {
        (
            CONTROL,
            Message::Reply {
                id,
                body: ReplyBody::Error(error),
            },
        ) if id == resize && error.code == ErrorCode::UnknownChannel => {}
        other => return Err(format!("expected the resize reply first, got {other:?}").into()),
    }
    drop(held);
    match decoder.next()? {
        (CONTROL, Message::Reply { id, .. }) if id == discard => {}
        other => return Err(format!("expected the discard reply, got {other:?}").into()),
    }

    client.shutdown(std::net::Shutdown::Both)?;
    connection
        .join()
        .map_err(|_| "connection panicked")?
        .map_err(|error| error.to_string())?;
    Ok(())
}
