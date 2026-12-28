#![cfg_attr(windows, allow(dead_code, unused_imports))]

use super::*;
use muxy_app_core::settings::ServerEntry;
use muxy_protocol::{ChannelId, ProjectDescriptor, ServerPath};
use muxy_ui::runtime;
use std::time::Duration;

pub(super) fn entry(id: ServerId, name: &str) -> ServerEntry {
    ServerEntry {
        id,
        name: name.into(),
        ssh: "dev@box".into(),
        ssh_command: None,
        identity_file: None,
        password_login: false,
        group: None,
        paired: None,
    }
}

pub(super) fn descriptor(id: ProjectId, directory: &str, name: &str) -> ProjectDescriptor {
    ProjectDescriptor {
        id,
        home: false,
        directory: ServerPath(directory.as_bytes().to_vec()),
        name: name.into(),
        icon: None,
        logo: None,
        color: "#808080".into(),
        kind: None,
        parent_id: None,
        hidden: false,
    }
}

pub(super) fn page(identity: u128, projects: &[(ProjectId, &str)]) -> muxy_protocol::CatalogPage {
    muxy_protocol::CatalogPage {
        server: muxy_protocol::ServerIdentity::from_u128(identity),
        home_directory: ServerPath(b"/home/dev".to_vec()),
        revision: 1,
        projects: projects
            .iter()
            .map(|(id, name)| {
                let directory = if *name == "Home" {
                    "/home/dev".to_owned()
                } else {
                    format!("/home/dev/{name}")
                };
                descriptor(*id, &directory, name)
            })
            .collect(),
        next: None,
    }
}

pub(super) fn connect_remote(
    model: &mut AppModel,
    server: ServerId,
    sessions: Vec<SessionInfo>,
    projects: &[(ProjectId, &str)],
    cx: &mut Context<AppModel>,
) {
    model.connect_on_demand(server, cx);
    let generation = model.generation(server);
    model.receive((server, generation, Update::Connected(sessions)), cx);
    model.receive(
        (server, generation, Update::Catalog(Ok(page(2, projects)))),
        cx,
    );
    assert!(model.state.server_home_directory(server).is_some());
}

fn frame(text: &str) -> muxy_protocol::ScreenFrame {
    muxy_protocol::ScreenFrame {
        size: Size { cols: 80, rows: 24 },
        graphics: None,
        seq: 7,
        reset: false,
        rows: vec![muxy_protocol::Row {
            index: 0,
            runs: vec![muxy_protocol::Run {
                text: text.into(),
                width: u16::try_from(text.len()).expect("width"),
                style: muxy_protocol::Style::default(),
            }],
        }],
        cursor: muxy_protocol::Cursor {
            shape: muxy_protocol::CursorShape::default(),
            row: 0,
            col: 0,
            visible: true,
        },
        modes: muxy_protocol::Modes::default(),
    }
}

fn first_row(model: &AppModel, pane: PaneId, cx: &runtime::App) -> String {
    model.grids[&pane]
        .view
        .read(cx)
        .grid
        .as_ref()
        .expect("grid")
        .row_text(0)
}

pub(super) fn from(server: ServerId, update: Update) -> (ServerId, u64, Update) {
    (server, 1, update)
}

fn attach_local_and_remote(
    model: &mut AppModel,
    remote: ServerId,
    session: SessionId,
    cx: &mut Context<AppModel>,
) -> (PaneId, PaneId) {
    connect_local(model, cx);
    let api = ProjectId::new();
    connect_remote(model, remote, vec![], &[(api, "api")], cx);
    model.select_project(api, cx);
    model.new_tab(cx);
    let remote_pane = model.active_pane().expect("remote pane");
    let local_pane = model.state.ensure_quick_terminal();
    model.quick.visible = true;
    model.sync_visible(cx);
    for (server, pane) in [(ServerId::local(), local_pane), (remote, remote_pane)] {
        model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        let attached = Update::Attached {
            pane,
            session,
            attachment: attachment(),
            created: true,
        };
        model.receive(from(server, attached), cx);
    }
    (local_pane, remote_pane)
}

#[muxy_ui::test]
fn an_unconfigured_servers_last_project_is_not_a_tab_target(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let id = ProjectId::new();
    let mut state = AppState::bootstrap().expect("state");
    state
        .apply_catalog(remote, &page(2, &[(id, "Work")]))
        .expect("catalog");
    state.open_terminal_tab(id).expect("tab");
    let active = state.window().active_pane;
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert!(model.state.current_project().is_none());
        assert!(model.state.window().active_pane.is_none());
        model.settings.servers.push(entry(remote, "box"));
        model.sync_visible(cx);
        assert_eq!(model.state.current_project_id(), Some(id));
        assert_eq!(model.state.window().active_pane, active);
        model.settings.servers.clear();
        model.sync_visible(cx);
        assert!(model.state.current_project().is_none());
        model.new_tab(cx);
        assert_eq!(model.state.project(id).expect("saved layout").tabs.len(), 1);
        assert!(
            model
                .state
                .current_project()
                .is_some_and(|p| p.server_id.is_local())
        );
    });
}

#[cfg(unix)]
#[muxy_ui::test]
fn panes_with_the_same_session_and_channel_on_two_servers_stay_apart(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let state = state_with_project();
    let (boot, local_work, remotes) = remote_boot(state, vec![entry(remote, "box")]);
    let (view, cx) = launch(boot, cx);
    let session = SessionId::new(1).expect("session");
    let (local_pane, remote_pane) = view.update(cx, |model, cx| {
        attach_local_and_remote(model, remote, session, cx)
    });
    let remote_work = remotes.borrow_mut().remove(&remote).expect("remote worker");
    let (local, remote_sent) = (drain_work(&local_work), drain_work(&remote_work));
    let attached = |work: &[Work]| -> Vec<PaneId> {
        work.iter()
            .filter_map(|work| match work {
                Work::Attach { pane, .. } => Some(*pane),
                _ => None,
            })
            .collect()
    };
    assert_eq!(attached(&local), [local_pane]);
    assert_eq!(attached(&remote_sent), [remote_pane]);
    let lists = |work: &[Work], sessions: &[SessionId]| {
        work.iter()
            .any(|work| matches!(work, Work::References(listed) if listed == sessions))
    };
    assert!(lists(&local, &[session]) && lists(&remote_sent, &[session]));

    view.update(cx, |model, cx| {
        let before = first_row(model, local_pane, cx);
        let output = ClientEvent::Frame {
            channel: ChannelId(1),
            frame: frame("remote output"),
        };
        model.receive(from(remote, Update::Event(output)), cx);
        assert!(first_row(model, remote_pane, cx).starts_with("remote output"));
        assert_eq!(first_row(model, local_pane, cx), before);
        for pane in [local_pane, remote_pane] {
            model.grids[&pane].view.update(cx, |_, cx| {
                cx.emit(PaneEvent::Input(ChannelId(1), b"typed".to_vec()));
            });
        }
    });
    let (local, remote_sent) = (drain_work(&local_work), drain_work(&remote_work));
    let typed = |work: &[Work]| {
        work.iter()
            .filter(|work| matches!(work, Work::Input(ChannelId(1), bytes) if bytes == b"typed"))
            .count()
    };
    assert_eq!((typed(&local), typed(&remote_sent)), (1, 1));
    let acked = |work: &[Work]| work.iter().any(|work| matches!(work, Work::Ack(..)));
    assert!(acked(&remote_sent) && !acked(&local));

    view.update(cx, |model, cx| {
        let ended = ClientEvent::SessionEnded {
            session,
            reason: ExitReason::Ended,
        };
        model.receive(from(remote, Update::Event(ended)), cx);
        assert_eq!(model.state.pane_server(remote_pane), None);
        assert_eq!(
            model.state.pane_session(local_pane),
            Some((ServerId::local(), session))
        );
    });
    let (local, remote_sent) = (drain_work(&local_work), drain_work(&remote_work));
    assert!(lists(&remote_sent, &[]));
    assert!(!local.iter().any(|work| matches!(work, Work::References(_))));
}

#[cfg(unix)]
struct Scene {
    _local_work: std::sync::mpsc::Receiver<(u64, Work)>,
    remotes: Remotes,
    remote: ServerId,
    local_home: ProjectId,
    api: ProjectId,
    remote_pane: PaneId,
}

#[cfg(unix)]
fn show_local_and_remote(
    cx: &mut TestAppContext,
) -> (Scene, Entity<AppModel>, &mut VisualTestContext) {
    let remote = ServerId::new();
    let mut state = state_with_project();
    let local_home = project_id(&state);
    state.open_terminal_tab(local_home).expect("local tab");
    let session = SessionId::new(42).expect("session");
    let local_pane = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(local_pane, Some(session))
        .expect("session");
    let (mut boot, local_work, remotes) = remote_boot(state, vec![entry(remote, "box")]);
    boot.settings.appearance.sidebar_expanded = true;
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(600.0)));
    let scene = view.update(cx, |model, cx| {
        let sessions = vec![SessionInfo {
            project: local_home,
            id: session,
            directory: ServerPath(b"/tmp".to_vec()),
        }];
        model.receive(from(ServerId::local(), Update::Connected(sessions)), cx);
        acknowledge_catalog(model, cx);
        let api = ProjectId::new();
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        model.select_project(api, cx);
        model.new_tab(cx);
        let remote_pane = model.active_pane().expect("remote pane");
        let assigned = model.state.set_pane_session(remote_pane, Some(session));
        assigned.expect("session");
        Scene {
            _local_work: local_work,
            remotes,
            remote,
            local_home,
            api,
            remote_pane,
        }
    });
    redraw(cx);
    (scene, view, cx)
}

#[cfg(unix)]
#[muxy_ui::test]
fn a_remote_going_offline_leaves_local_panes_live_and_reconnects_when_opened(
    cx: &mut TestAppContext,
) {
    let (scene, view, cx) = show_local_and_remote(cx);
    let remote_work = scene
        .remotes
        .borrow_mut()
        .remove(&scene.remote)
        .expect("remote worker");
    view.update(cx, |model, cx| {
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive(from(scene.remote, offline), cx);
        assert!(model.ready(ServerId::local()));
        assert_eq!(
            model.connection(scene.remote),
            ConnectionState::Disconnected
        );
        let remote_pane = model.grids[&scene.remote_pane].view.read(cx).state;
        assert_eq!(remote_pane, PaneState::Disconnected);
        assert_eq!(model.status(cx), PaneState::Disconnected);
        model.select_project(scene.local_home, cx);
        assert_eq!(model.status(cx), PaneState::Live);
        drain_work(&remote_work);
        model.select_project(scene.api, cx);
        assert_eq!(model.connection(scene.remote), ConnectionState::Connecting);
    });
    assert!(
        remote_work
            .try_iter()
            .any(|(generation, work)| generation == 2 && matches!(work, Work::Connect))
    );
}

#[muxy_ui::test]
fn a_terminal_that_lost_its_server_says_so_over_its_last_screen_and_reconnects(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let session = SessionId::new(1).expect("session");
    let pane = view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.new_tab(cx);
        let pane = model.active_pane().expect("pane");
        model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        let attached = Update::Attached {
            pane,
            session,
            attachment: attachment(),
            created: true,
        };
        model.receive(local(1, attached), cx);
        pane
    });
    redraw(cx);
    let notice = |cx: &mut VisualTestContext| {
        redraw(cx);
        cx.debug_bounds(format!("pane-offline-{pane}").leak())
            .is_some()
    };
    assert!(!notice(cx));

    view.update(cx, |model, cx| {
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive(local(1, offline), cx);
    });
    assert!(notice(cx));

    let _ = drain_work(&requests);
    click(cx, format!("pane-connect-{pane}").leak());
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::Connect))
    );

    view.update(cx, connect_local);
    assert!(!notice(cx));
}

fn connections_requested(
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    cx: &mut VisualTestContext,
) -> usize {
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    drain_work(requests)
        .iter()
        .filter(|work| matches!(work, Work::Connect))
        .count()
}

#[muxy_ui::test]
fn a_local_server_that_crashed_is_reconnected_until_it_answers(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let socket = boot.state_path.with_file_name("server.sock");
    let (view, cx) = launch(boot, cx);
    view.update(cx, connect_local);
    drain_work(&requests);

    std::fs::write(&socket, "").expect("left behind by the crash");
    view.update(cx, |model, cx| {
        model.quitting = Quitting::Update;
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive(local(1, offline), cx);
    });
    assert_eq!(connections_requested(&requests, cx), 0);
    view.update(cx, |model, _| model.quitting = Quitting::Idle);
    assert_eq!(connections_requested(&requests, cx), 1);

    view.update(cx, |model, cx| {
        let refused = Update::ConnectFailed("refused".into(), None);
        model.receive(local(2, refused), cx);
        assert_eq!(model.visible_error(), None, "nobody asked for this attempt");
    });
    assert_eq!(connections_requested(&requests, cx), 1);

    view.update(cx, connect_local);
    drain_work(&requests);
    assert_eq!(connections_requested(&requests, cx), 0);
}

#[muxy_ui::test]
fn a_local_server_that_stopped_cleanly_is_not_started_again(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let socket = boot.state_path.with_file_name("server.sock");
    let (view, cx) = launch(boot, cx);
    view.update(cx, connect_local);
    drain_work(&requests);

    view.update(cx, |model, cx| {
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive(local(1, offline), cx);
    });
    assert_eq!(connections_requested(&requests, cx), 0);
    assert_eq!(connections_requested(&requests, cx), 0);

    std::fs::write(&socket, "").expect("something else started a server");
    assert_eq!(connections_requested(&requests, cx), 1);
}

#[muxy_ui::test]
fn a_local_server_stopped_from_the_app_stays_stopped(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let socket = boot.state_path.with_file_name("server.sock");
    let (view, cx) = launch(boot, cx);
    view.update(cx, connect_local);
    drain_work(&requests);

    std::fs::write(&socket, "").expect("socket");
    view.update(cx, |model, cx| {
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive(local(1, offline), cx);
        let stopped = Update::ServerStopped {
            restart: false,
            result: Ok(()),
        };
        model.receive(local(1, stopped), cx);
    });
    assert_eq!(connections_requested(&requests, cx), 0);
}

#[muxy_ui::test]
fn a_restarted_server_lists_its_existing_sessions_once(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let listings = |requests: &std::sync::mpsc::Receiver<(u64, Work)>| {
        drain_work(requests)
            .iter()
            .filter(|work| matches!(work, Work::ProjectSessions { .. }))
            .count()
    };
    view.update(cx, |model, cx| {
        let home = project_id(&model.state);
        let page = |revision| Update::ProjectSessions {
            project: home,
            result: Ok(muxy_protocol::ProjectSessions {
                revision,
                sessions: Vec::new(),
                next: None,
            }),
        };
        connect_local(model, cx);
        let changed = ClientEvent::SessionsChanged { revision: 100 };
        model.receive(local(1, Update::Event(changed)), cx);
        model.receive(local(1, page(100)), cx);
        listings(&requests);
        model.disconnect(ServerId::local(), cx);
        model.connect(cx);
        connect_local(model, cx);
        assert_eq!(listings(&requests), 1);
        model.receive(local(2, page(5)), cx);
        assert_eq!(
            listings(&requests),
            0,
            "a restarted server counts its revisions from the start"
        );
    });
}

fn reconnect(
    model: &mut AppModel,
    server: ServerId,
    catalog: muxy_protocol::CatalogPage,
    cx: &mut Context<AppModel>,
) {
    let generation = model.generation(server);
    let offline = Update::Event(ClientEvent::Disconnected);
    model.receive((server, generation, offline), cx);
    model.connect_server(server, cx);
    let generation = model.generation(server);
    model.receive((server, generation, Update::Connected(vec![])), cx);
    model.receive((server, generation, Update::Catalog(Ok(catalog))), cx);
}

#[cfg(unix)]
#[muxy_ui::test]
fn project_edits_wait_until_the_server_they_were_made_for_answers(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let state = state_with_project();
    let (boot, _local_work, remotes) = remote_boot(state, vec![entry(remote, "box")]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    let edits = || {
        drain_work(&worker)
            .iter()
            .filter(|work| matches!(work, Work::MutateProject(_)))
            .count()
    };
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local_home = project_id(&model.state);
        let api = ProjectId::new();
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive(from(remote, offline), cx);
        assert!(model.edit_project(|state| state.rename_project(api, "renamed"), cx));
        assert_eq!(model.state.project_intents(remote).len(), 1);

        model.connect_server(remote, cx);
        let generation = model.generation(remote);
        model.receive((remote, generation, Update::Connected(vec![])), cx);
        assert!(model.edit_project(|state| state.rename_project(local_home, "Home"), cx));
        assert_eq!(edits(), 0, "the catalog has not shown which server this is");

        let other = page(3, &[]);
        model.receive((remote, generation, Update::Catalog(Ok(other))), cx);
        assert!(model.server_error(remote).is_some());
        assert!(model.edit_project(|state| state.rename_project(local_home, "Home"), cx));
        assert_eq!(edits(), 0, "another server never gets this one's edits");
        assert_eq!(model.state.project_intents(remote).len(), 1);

        reconnect(model, remote, page(2, &[(api, "api")]), cx);
        assert_eq!(edits(), 1, "the server they were made for gets them");
    });
}

#[muxy_ui::test]
fn requests_lost_when_the_server_stops_show_no_banner(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let lost = muxy_client::ClientError::Disconnected;
        model.receive(local(1, Update::ReferencesSynced(Err(lost))), cx);
        let lost = muxy_client::ClientError::Disconnected;
        model.receive(local(1, Update::Catalog(Err(lost))), cx);
        model.receive(local(1, Update::Event(ClientEvent::Disconnected)), cx);
        assert_eq!(model.error, None);
        assert_eq!(
            model.connection(ServerId::local()),
            ConnectionState::Disconnected
        );

        let timeout = Update::Catalog(Err(muxy_client::ClientError::Timeout));
        model.receive(local(1, timeout), cx);
        assert!(
            model
                .error
                .as_deref()
                .is_some_and(|error| error.starts_with("Could not refresh projects"))
        );
    });
}

#[muxy_ui::test]
fn a_replaced_catalog_brings_the_servers_fresh_projects_with_one_notice(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let project = ProjectId::new();
        model.receive(local(1, Update::Connected(Vec::new())), cx);
        let mut known = page(1, &[(project, "api")]);
        known.revision = 40;
        model.receive(local(1, Update::Catalog(Ok(known))), cx);
        assert!(model.state.project(project).is_some());

        let kept = |name: &str| muxy_protocol::UnreadableFile {
            kept_as: ServerPath::from(format!("/state/{name}.unreadable-1")),
            error: "expected value".into(),
        };
        let info = muxy_protocol::ServerInfo {
            unreadable: vec![kept("catalog.json"), kept("remote.json")],
            ..muxy_protocol::ServerInfo::current()
        };
        model.receive(local(1, Update::ServerInfo(info, Vec::new())), cx);
        model.receive(local(1, Update::Connected(Vec::new())), cx);
        let reported = model.error.clone().unwrap_or_default();
        assert!(reported.ends_with("/state/remote.json.unreadable-1"));
        assert!(!reported.contains("catalog.json"));

        let fresh = ProjectId::from_u128(9);
        model.receive(
            local(1, Update::Catalog(Ok(page(2, &[(fresh, "fresh")])))),
            cx,
        );
        assert!(model.state.project(fresh).is_some());
        assert!(model.state.project(project).is_none());
        assert_eq!(model.error_detail, None);
        let fresh_list = "The server started with a fresh project list";
        assert!(model.problems().any(|problem| {
            problem.title == fresh_list
                && problem
                    .detail
                    .is_some_and(|detail| detail.ends_with("/state/catalog.json.unreadable-1"))
        }));

        model.kept_problems.clear();
        model.receive(local(1, Update::Connected(Vec::new())), cx);
        model.receive(
            local(1, Update::Catalog(Ok(page(2, &[(fresh, "fresh")])))),
            cx,
        );
        assert!(!model.problems().any(|problem| problem.title == fresh_list));
        assert!(model.state.project(fresh).is_some());
    });
}

#[muxy_ui::test]
fn a_first_catalog_names_the_catalog_the_server_kept(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let info = muxy_protocol::ServerInfo {
            unreadable: vec![muxy_protocol::UnreadableFile {
                kept_as: ServerPath::from("/state/catalog.json.unreadable-1"),
                error: "expected value".into(),
            }],
            ..muxy_protocol::ServerInfo::current()
        };
        model.receive(local(1, Update::ServerInfo(info, Vec::new())), cx);
        model.receive(local(1, Update::Connected(Vec::new())), cx);
        let project = ProjectId::new();
        model.receive(
            local(1, Update::Catalog(Ok(page(2, &[(project, "api")])))),
            cx,
        );
        assert!(model.state.project(project).is_some());
        assert!(model.problems().any(|problem| {
            problem
                .detail
                .is_some_and(|detail| detail.ends_with("/state/catalog.json.unreadable-1"))
        }));
    });
}
