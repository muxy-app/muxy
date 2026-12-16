use super::*;
use muxy_protocol::{ServerInfo, UnreadableFile};

#[test]
fn a_restarted_server_lists_its_existing_sessions_once() {
    let (mut h, project) = home();
    h.identify(vec![]);
    h.event(LOCAL, ClientEvent::SessionsChanged { revision: 100 });
    h.emit(LOCAL, listing(project, 100, vec![]));
    assert_eq!(h.listings(), 1);
    h.event(LOCAL, ClientEvent::Disconnected);
    h.send(Msg::Server(ServerCmd::Connect(LOCAL)));
    h.identify(vec![]);
    assert_eq!(h.listings(), 1);
    h.reply(
        LOCAL,
        1,
        Update::Event(ClientEvent::SessionsChanged { revision: 110 }),
    );
    h.emit(LOCAL, listing(project, 5, vec![]));
    assert_eq!(h.listings(), 0);
}

#[test]
fn requests_lost_when_the_server_stops_show_no_banner() {
    let mut h = Harness::new(stub_boot(empty()));
    h.identify(vec![]);
    h.emit(
        LOCAL,
        Update::ReferencesSynced(Err(ClientError::Disconnected)),
    );
    h.emit(LOCAL, Update::Catalog(Err(ClientError::Disconnected)));
    h.event(LOCAL, ClientEvent::Disconnected);
    assert!(h.desktop.model.servers[&LOCAL].disconnected());
    assert_eq!(h.desktop.model.problems.error, None);
    h.emit(LOCAL, Update::Catalog(Err(ClientError::Timeout)));
    assert!(h.desktop.model.problems.error.is_some());
}

fn kept(name: &str) -> UnreadableFile {
    UnreadableFile {
        kept_as: ServerPath::from(format!("/state/{name}.unreadable-1")),
        error: "expected value".into(),
    }
}

fn replacement(h: &mut Harness, catalog: &CatalogPage) {
    let mut info = ServerInfo::current();
    info.unreadable = vec![kept("catalog.json"), kept("remote.json")];
    h.emit(LOCAL, Update::ServerInfo(info, vec![]));
    h.emit(LOCAL, Update::Connected(vec![]));
    h.emit(LOCAL, Update::Catalog(Ok(catalog.clone())));
    let notice = h
        .desktop
        .model
        .problems
        .notice
        .take()
        .and_then(|(_, body)| body);
    assert!(notice.is_some_and(|body| body.ends_with("catalog.json.unreadable-1")));
}

#[test]
fn a_replaced_catalog_brings_the_servers_fresh_projects_with_one_notice() {
    let mut h = Harness::new(stub_boot(empty()));
    h.emit(LOCAL, Update::Connected(vec![]));
    let mut known = page(1, 40);
    known
        .projects
        .push(ProjectDescriptor::new(known.home_directory.clone(), []));
    h.emit(LOCAL, Update::Catalog(Ok(known.clone())));
    assert!(h.state().project(known.projects[0].id).is_some());
    let mut fresh = page(2, 1);
    fresh
        .projects
        .push(ProjectDescriptor::new(fresh.home_directory.clone(), []));
    replacement(&mut h, &fresh);
    let error = h
        .desktop
        .model
        .problems
        .error
        .as_ref()
        .expect("remote warning");
    assert!(error.ends_with("remote.json.unreadable-1") && !error.contains("catalog.json"));
    assert!(h.saved().project(fresh.projects[0].id).is_some());
    assert!(h.state().project(known.projects[0].id).is_none());
    h.emit(LOCAL, Update::Connected(vec![]));
    h.emit(LOCAL, Update::Catalog(Ok(fresh)));
    assert_eq!(h.desktop.model.problems.notice, None);
}

#[test]
fn a_first_catalog_names_the_catalog_the_server_kept() {
    let mut h = Harness::new(stub_boot(empty()));
    let catalog = page(2, 1);
    replacement(&mut h, &catalog);
    assert_eq!(h.saved().server_identity(LOCAL), Some(catalog.server));
}

#[test]
fn an_unconfigured_servers_last_project_is_not_a_tab_target() {
    let remote = ServerId::new();
    let (catalog, id) = remote_catalog();
    let mut state = empty();
    state.apply_catalog(remote, &catalog).expect("catalog");
    state.open_terminal_tab(id).expect("tab");
    let active = state.window().active_pane;
    let mut fake = stub_boot(state);
    fake.boot.fresh = true;
    let mut h = Harness::new(fake);
    assert_eq!(h.state().current_project_id(), None);
    assert_eq!(h.state().window().active_pane, None);
    h.desktop.model.settings.servers.push(entry(remote));
    h.project(ProjectCmd::Refresh);
    assert_eq!(h.state().current_project_id(), Some(id));
    assert_eq!(h.state().window().active_pane, active);
    h.desktop.model.settings.servers.clear();
    h.project(ProjectCmd::Refresh);
    assert_eq!(h.state().current_project_id(), None);
    h.project(ProjectCmd::Add(LOCAL, directory()));
    assert!(h.current().server_id.is_local());
    assert_eq!(h.saved().project(id).expect("saved").tabs.len(), 1);
}

#[test]
#[cfg(unix)]
fn project_edits_wait_until_the_server_they_were_made_for_answers() {
    let (mut h, id, api) = remote_project();

    let edits = |h: &mut Harness| {
        h.take_work(id)
            .iter()
            .filter(|(_, w)| matches!(w, Work::MutateProject(_)))
            .count()
    };
    h.event(id, ClientEvent::Disconnected);
    h.project(ProjectCmd::Edit(api, ProjectPatch::Name("renamed".into())));
    assert_eq!(h.saved().project_intents(id).len(), 1);
    h.emit(id, Update::Connected(vec![]));
    h.project(ProjectCmd::Add(LOCAL, directory()));
    assert_eq!(edits(&mut h), 0);
    h.emit(id, Update::Catalog(Ok(page(3, 1))));
    assert!(h.desktop.model.servers[&id].error.is_some());
    h.project(ProjectCmd::Add(LOCAL, directory()));
    assert_eq!(edits(&mut h), 0);
    assert_eq!(h.saved().project_intents(id).len(), 1);
    let mut known = page(2, 1);
    known
        .projects
        .push(h.state().project(api).expect("api").descriptor());
    h.event(id, ClientEvent::Disconnected);
    h.send(Msg::Server(ServerCmd::Connect(id)));
    h.emit(id, Update::Connected(vec![]));
    h.emit(id, Update::Catalog(Ok(known)));
    assert_eq!(edits(&mut h), 1);
}

#[cfg(unix)]
fn attached_pair() -> (Harness, ServerId, PaneId, PaneId) {
    let (mut h, id, api) = remote_project();
    let local_pane = h
        .desktop
        .model
        .state
        .prepare_quick_terminal()
        .expect("local");
    h.ack_all(LOCAL);
    h.project(ProjectCmd::Select(api));
    h.desktop
        .model
        .state
        .open_terminal_tab(api)
        .expect("remote");
    let remote_pane = h.state().window().active_pane.expect("remote");
    for (owner, pane) in [(LOCAL, local_pane), (id, remote_pane)] {
        h.session(SessionCmd::Attach(pane, SIZE));
        h.attached(owner, pane, session(1), true);
        let work = h.take_work(owner);
        assert!(
            work.iter()
                .any(|(_, w)| matches!(w, Work::Attach { pane: target, .. } if *target == pane))
        );
        assert!(
            work.iter()
                .any(|(_, w)| matches!(w, Work::References(s) if *s == [session(1)]))
        );
    }
    (h, id, local_pane, remote_pane)
}

#[test]
#[cfg(unix)]
fn a_remote_going_offline_leaves_local_panes_live_and_reconnects_when_opened() {
    let (mut h, id, a, b) = attached_pair();
    let api = h.current().id;
    let home = h.state().home_project(LOCAL).expect("local").id;
    h.event(id, ClientEvent::Disconnected);
    assert!(matches!(
        h.desktop.model.pane_runtime[&b].screen,
        Some(Screen::Snapshot(_))
    ));
    assert!(matches!(
        h.desktop.model.pane_runtime[&a].screen,
        Some(Screen::Live(..))
    ));
    assert!(h.desktop.model.servers[&id].disconnected());
    h.project(ProjectCmd::Select(home));
    h.project(ProjectCmd::Select(api));
    h.advance(Duration::from_secs(10));
    assert!(matches!(h.take_work(id).as_slice(), [(2, Work::Connect)]));
}

#[test]
#[cfg(unix)]
fn panes_with_the_same_session_and_channel_on_two_servers_stay_apart() {
    use muxy_protocol::{ExitReason, MetadataEvent, Modes, Run, ScreenFrame, Style};
    let (mut h, id, a, b) = attached_pair();
    let channel = ChannelId(1);
    let frame = ScreenFrame {
        size: SIZE,
        graphics: None,
        seq: 7,
        reset: false,
        cursor: screen().cursor,
        modes: Modes::default(),
        rows: vec![Row {
            index: 0,
            runs: vec![Run {
                text: "remote".into(),
                width: 6,
                style: Style::default(),
            }],
        }],
    };
    h.event(id, ClientEvent::Frame { channel, frame });
    let row = |pane| match &h.desktop.model.pane_runtime[&pane].screen {
        Some(Screen::Live(_, terminal)) => terminal.grid.row_text(0),
        _ => String::new(),
    };
    assert_eq!(row(b), "remote");
    assert_eq!(row(a), "");
    let title = h.state().pane(a).expect("local").title.clone();
    h.event(
        id,
        ClientEvent::Metadata {
            channel,
            event: MetadataEvent::Title("remote task".into()),
        },
    );
    assert_eq!(h.state().pane(b).expect("remote").title, "remote task");
    assert_eq!(h.state().pane(a).expect("local").title, title);
    for pane in [a, b] {
        h.session(SessionCmd::Bytes(pane, b"typed".to_vec()));
    }
    for owner in [id, LOCAL] {
        let work = h.take_work(owner);
        assert_eq!(
            work.iter()
                .filter(|(_, w)| matches!(w, Work::Input(c, bytes) if *c == channel && bytes == b"typed"))
                .count(),
            1
        );
        assert_eq!(
            work.iter()
                .any(|(_, w)| matches!(w, Work::Ack(c, 7) if *c == channel)),
            owner == id
        );
    }
    h.event(
        id,
        ClientEvent::SessionEnded {
            session: session(1),
            reason: ExitReason::Ended,
        },
    );
    assert_eq!(h.saved().pane_server(b), None);
    assert_eq!(h.state().pane_session(a), Some((LOCAL, session(1))));
    assert!(
        h.take_work(id)
            .iter()
            .any(|(_, w)| matches!(w, Work::References(list) if list.is_empty()))
    );
    assert!(
        !h.take_work(LOCAL)
            .iter()
            .any(|(_, w)| matches!(w, Work::References(_)))
    );
}
