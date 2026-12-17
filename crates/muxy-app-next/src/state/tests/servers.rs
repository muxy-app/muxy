use super::*;
use muxy_protocol::{ServerInfo, UnreadableFile};

#[test]
fn a_restarted_server_lists_its_existing_sessions_once() {
    let (mut h, project) = home();
    h.identify(vec![]);
    h.event(LOCAL, ClientEvent::SessionsChanged { revision: 100 });
    h.local(listing(project, 100, vec![]));
    assert_eq!(h.listings(), 1);
    h.reconnect();
    h.identify(vec![]);
    assert_eq!(h.listings(), 1);
    h.reply(
        LOCAL,
        1,
        Update::Event(ClientEvent::SessionsChanged { revision: 110 }),
    );
    h.local(listing(project, 5, vec![]));
    assert_eq!(h.listings(), 0);
}

#[test]
fn requests_lost_when_the_server_stops_show_no_banner() {
    let mut h = Harness::new(stub_boot(empty()));
    h.identify(vec![]);
    h.local(Update::ReferencesSynced(Err(ClientError::Disconnected)));
    h.local(Update::Catalog(Err(ClientError::Disconnected)));
    h.event(LOCAL, ClientEvent::Disconnected);
    assert!(h.desktop.model.servers[&LOCAL].disconnected());
    assert_eq!(h.desktop.model.problems.error, None);
    h.local(Update::Catalog(Err(ClientError::Timeout)));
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
    h.local(Update::ServerInfo(info, vec![]));
    h.local(Update::Connected(vec![]));
    h.local(Update::Catalog(Ok(catalog.clone())));
    let (_, notice) = h.desktop.model.problems.notice.take().expect("notice");
    assert!(notice.is_some_and(|body| body.ends_with("catalog.json.unreadable-1")));
}

#[test]
fn a_replaced_catalog_brings_the_servers_fresh_projects_with_one_notice() {
    let mut h = Harness::new(stub_boot(empty()));
    h.local(Update::Connected(vec![]));
    let mut known = page(1, 40);
    known
        .projects
        .push(ProjectDescriptor::new(known.home_directory.clone(), []));
    h.local(Update::Catalog(Ok(known.clone())));
    assert!(h.state().project(known.projects[0].id).is_some());
    let mut fresh = page(2, 1);
    fresh
        .projects
        .push(ProjectDescriptor::new(fresh.home_directory.clone(), []));
    replacement(&mut h, &fresh);
    let problems = &h.desktop.model.problems;
    let error = problems.error.as_ref().expect("remote warning");
    assert!(error.ends_with("remote.json.unreadable-1") && !error.contains("catalog.json"));
    assert!(h.saved().project(fresh.projects[0].id).is_some());
    assert!(h.state().project(known.projects[0].id).is_none());
    h.local(Update::Connected(vec![]));
    h.local(Update::Catalog(Ok(fresh)));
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
        h.sent(id)
            .filter(|w| matches!(w, Work::MutateProject(_)))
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
    let state = &mut h.desktop.model.state;
    let local_pane = state.prepare_quick_terminal().expect("local");
    h.desktop.model.quick.visible = true;
    h.ack_all(LOCAL);
    h.project(ProjectCmd::Select(api));
    h.tab(TabCmd::In(api));
    let remote_pane = h.active();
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
    assert!(matches!(h.runtime(b).screen, Some(Screen::Snapshot(_))));
    assert!(matches!(h.runtime(a).screen, Some(Screen::Live(..))));
    assert!(h.desktop.model.servers[&id].disconnected());
    h.project(ProjectCmd::Select(home));
    h.project(ProjectCmd::Select(api));
    h.advance(Duration::from_secs(10));
    assert!(matches!(h.take_work(id).as_slice(), [(2, Work::Connect)]));
}

#[test]
#[cfg(unix)]
fn panes_with_the_same_session_and_channel_on_two_servers_stay_apart() {
    use muxy_protocol::MetadataEvent;
    let (mut h, id, a, b) = attached_pair();
    let channel = ChannelId(1);
    let frame = row_frame(7, 0, "remote");
    h.event(id, ClientEvent::Frame { channel, frame });
    let row = |pane| match &h.runtime(pane).screen {
        Some(Screen::Live(_, terminal)) => terminal.grid.row_text(0),
        _ => String::new(),
    };
    assert_eq!(row(b), "remote");
    assert_eq!(row(a), "");
    let title = h.state().pane(a).expect("local").title.clone();
    let event = MetadataEvent::Title("remote task".into());
    h.event(id, ClientEvent::Metadata { channel, event });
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
    let reason = ExitReason::Ended;
    let session = session(1);
    h.event(id, ClientEvent::SessionEnded { session, reason });
    assert_eq!(h.saved().pane_server(b), None);
    assert_eq!(h.state().pane_session(a), Some((LOCAL, session)));
    assert!(
        h.sent(id)
            .any(|w| matches!(w, Work::References(list) if list.is_empty()))
    );
    assert!(!sent!(h, Work::References(_)));
}

#[test]
fn failed_restore_save_after_reclaiming_an_alias_allows_reattachment() {
    let alias = ServerId::new();
    let mut state = empty();
    state
        .apply_local_catalog(&page(1, 1), false)
        .expect("local");
    let (mut catalog, project) = remote_catalog();
    catalog.projects[0].directory = directory().as_path().into();
    state
        .apply_provisional_catalog(alias, &catalog)
        .expect("alias");
    state.open_terminal_tab(project).expect("tab");
    let pane = active(&state);
    bind(&mut state, pane, 42);
    let mut h = Harness::new(remote_boot(state, vec![entry(alias)]));
    h.local(Update::Connected(vec![]));
    h.local(Update::Catalog(Ok(catalog)));
    assert!(sent!(h, Work::ReadRestoreSessions));
    h.fail_next_save();
    h.local(Update::RestoreSessions(Ok(vec![info(project, 42)])));
    assert!(h.desktop.model.problems.error.is_some());
    h.session(SessionCmd::Attach(pane, SIZE));
    assert!(sent!(h, Work::Attach { session: Some(id), .. } if id == session(42)));
}

#[test]
fn reconnect_uses_the_known_catalog_and_rejects_pages_older_than_the_last_change() {
    let mut h = Harness::new(stub_boot(empty()));
    h.identify(vec![]);
    h.event(LOCAL, ClientEvent::CatalogChanged { revision: 8 });
    h.reconnect();
    let folder = directory();
    h.project(ProjectCmd::OpenFolders(vec![folder.clone()]));
    assert_eq!(h.current().directory, folder);
    let live = vec![info(h.current().id, 42)];
    h.local(Update::Connected(live.clone()));
    h.take_work(LOCAL);
    h.local(Update::Catalog(Ok(page(1, 7))));
    assert!(sent!(h, Work::ReadCatalog));
    assert_eq!(h.saved().catalog_revision(LOCAL), 1);
    h.event(LOCAL, ClientEvent::Disconnected);
    assert_eq!(h.desktop.model.servers[&LOCAL].catalog.restore, Some(live));
}

#[cfg(unix)]
#[test]
fn remote_files_and_images_wait_for_the_original_channel_and_links_use_its_server() {
    use rune::{ClipboardContent as Clip, ClipboardImage, Mods, PhysicalInput};
    let (h, id, _, pane) = attached_pair();
    let roots = super::super::remote::Roots::new(&h.desktop.model, id);
    let path = "/home/dev/api/src/main.rs";
    let expected = (h.current().id, "src/main.rs".into());
    assert_eq!(roots.locate(path.as_ref()), Some(expected));
    assert!(roots.locate("/etc/hosts".as_ref()).is_none());
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    let owner = input::runtime(&mut h).live().expect("connected");
    let board = rune::clipboard::memory();
    h.rt.use_clipboard(&board);
    let image = ClipboardImage::from_rgba(1, 1, &[0; 4]).expect("image");
    let files = Clip::new("/local").with_files(["/local".into()]);
    let (x, y) = input::grid_origin(&h);
    h.rt.drop_files(files.files().to_vec(), Some((x + 1.0, y + 1.0)));
    for item in [files, Clip::new("").with_image(image)] {
        board.set_content(item);
        h.rt.dispatch_action("paste");
        h.frame(Duration::ZERO);
    }
    input::runtime(&mut h).directory = Some("/home/dev/api".into());
    let Some(Screen::Live(_, terminal)) = &mut input::runtime(&mut h).screen else {
        unreachable!()
    };
    terminal.grid.rows[0] = vec![run("README")];
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
    h.rt.pointer_move(x + 2.0, y + 2.0);
    h.frame(Duration::ZERO);
    let paths = || Ok(vec!["/remote/a b".into()]);
    h.post(Msg::Uploaded(pane, (owner.0, ChannelId(2)), paths()));
    h.frame(Duration::ZERO);
    let receiver = h.requests.borrow_mut().remove(&id).expect("remote");
    let sent = || receiver.try_iter().map(|(_, work)| work);
    let work = sent().collect::<Vec<_>>();
    assert!(!work.iter().any(|w| matches!(w, Work::Input(..))));
    let job = |w: &&Work| matches!(w, Work::ExtensionClient(_));
    assert_eq!(work.iter().filter(job).count(), 4);
    h.post(Msg::Uploaded(pane, owner, paths()));
    h.frame(Duration::ZERO);
    assert!(sent().any(|w| matches!(w, Work::Input(_, bytes) if bytes == b"'/remote/a b'")));
}
