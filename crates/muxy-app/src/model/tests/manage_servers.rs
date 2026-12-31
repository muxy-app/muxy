use super::preferences::settings_tab;
use super::servers::{connect_remote, entry, page};
use super::*;
use crate::model::ServerField;
use crate::views::settings::SettingsEvent;
use muxy_app_core::settings::{ServerEntry, Settings};

mod client_access;
mod commands;
mod forms;
mod groups;
mod keyboard;
mod pairing;
mod tab;
mod updates;

fn boot_with(servers: Vec<ServerEntry>) -> (Boot, std::sync::mpsc::Receiver<(u64, Work)>, Remotes) {
    let (boot, local, remotes) = remote_boot(state_with_project(), servers);
    let path = boot.state_path.with_file_name("settings.toml");
    std::fs::create_dir_all(path.parent().expect("profile")).expect("profile");
    let mut file = Settings::default();
    for server in &boot.settings.servers {
        file.add_server(server.clone(), &path).expect("listed");
    }
    (boot, local, remotes)
}

fn form(name: &str, host: &str) -> ServerFields {
    ServerFields {
        name: name.into(),
        host: host.into(),
        ..ServerFields::default()
    }
}

fn listed(path: &std::path::Path) -> Vec<ServerEntry> {
    Settings::load(path).expect("settings").servers
}

#[muxy_ui::test]
fn a_saved_remote_connects_and_refreshes_the_sidebar_without_opening_tabs(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let mut state = state_with_project();
    state
        .apply_catalog(remote, &page(2, &[]))
        .expect("cached remote catalog");
    let (mut boot, _, remotes) = remote_boot(state, vec![entry(remote, "box")]);
    boot.settings
        .appearance
        .sidebar_servers_expanded
        .insert(remote, true);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    let (generation, request) = worker.try_recv().expect("connect at launch");
    assert!(matches!(request, Work::Connect));

    view.update(cx, |model, cx| {
        assert_eq!(model.status_of(remote), ServerStatus::Connecting);
        model.receive((remote, generation, Update::Connected(vec![])), cx);
        assert_eq!(model.status_of(remote), ServerStatus::Connected);
    });
    let reads_catalog = || {
        drain_work(&worker)
            .iter()
            .any(|work| matches!(work, Work::ReadCatalog))
    };
    assert!(reads_catalog());
    let catalog = muxy_protocol::CatalogPage {
        revision: 2,
        ..page(2, &[(api, "api")])
    };
    view.update(cx, |model, cx| {
        model.receive(
            (remote, generation, Update::Catalog(Ok(catalog.clone()))),
            cx,
        );
        connect_local(model, cx);
    });
    assert!(
        reads_catalog(),
        "retry after learning the local server's identity"
    );
    view.update(cx, |model, cx| {
        model.receive((remote, generation, Update::Catalog(Ok(catalog))), cx);
        let projects = model.sidebar_projects();
        assert!(projects.iter().any(|project| project.id == api));
        assert_eq!(model.status_server(), ServerId::local());
        assert!(
            model
                .state
                .projects()
                .iter()
                .all(|project| project.tabs.is_empty())
        );
    });
}

#[muxy_ui::test]
fn remote_catalogs_use_the_cached_local_identity_after_local_startup_fails(
    cx: &mut TestAppContext,
) {
    let (early, late, alias) = (ServerId::new(), ServerId::new(), ServerId::new());
    let mut state = AppState::bootstrap().expect("state");
    let cached = page(1, &[]);
    state
        .apply_local_catalog(&cached, false)
        .expect("cached local");
    let servers = vec![
        entry(early, "early"),
        entry(late, "late"),
        entry(alias, "alias"),
    ];
    let (boot, _local_worker, remotes) = remote_boot(state, servers);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&early).expect("early worker");
    let early_project = ProjectId::new();
    let early_page = page(2, &[(early_project, "early")]);
    view.update(cx, |model, cx| {
        model.receive((early, 1, Update::Connected(vec![])), cx);
        drain_work(&worker);
        model.receive((early, 1, Update::Catalog(Ok(early_page.clone()))), cx);
        assert!(model.state.server_identity(early).is_none());
        model.receive(local(1, Update::ConnectFailed("offline".into(), None)), cx);
        assert!(
            drain_work(&worker)
                .iter()
                .any(|work| matches!(work, Work::ReadCatalog))
        );
        model.receive((early, 1, Update::Catalog(Ok(early_page.clone()))), cx);
        assert_eq!(model.state.project_server(early_project), Some(early));

        let late_project = ProjectId::new();
        let late_page = page(3, &[(late_project, "late")]);
        model.receive((late, 1, Update::Connected(vec![])), cx);
        model.receive((late, 1, Update::Catalog(Ok(late_page.clone()))), cx);
        assert_eq!(model.state.project_server(late_project), Some(late));

        model.receive((alias, 1, Update::Connected(vec![])), cx);
        model.receive((alias, 1, Update::Catalog(Ok(page(1, &[])))), cx);
        assert!(model.state.server_identity(alias).is_none());
        assert!(model.server_error(alias).is_some());
    });
}

#[muxy_ui::test]
fn local_recovery_reclaims_its_alias_after_a_catalog_timeout(cx: &mut TestAppContext) {
    let (alias, remote) = (ServerId::new(), ServerId::new());
    let mut state = AppState::bootstrap().expect("state");
    state
        .apply_local_catalog(&page(1, &[]), false)
        .expect("cached local");
    let (boot, local_worker, remotes) =
        remote_boot(state, vec![entry(alias, "alias"), entry(remote, "box")]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&alias).expect("alias worker");
    let folder = tempfile::tempdir().expect("local project");
    let replaced = ProjectId::new();
    let mut replacement = page(2, &[(replaced, "app")]);
    replacement.projects[0].directory = folder.path().into();
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        model.receive((alias, 1, Update::Connected(vec![])), cx);
        drain_work(&worker);
        model.receive((alias, 1, Update::Catalog(Ok(replacement.clone()))), cx);
        assert!(model.state.server_identity(alias).is_none());
        model.receive(
            local(1, Update::Catalog(Err(muxy_client::ClientError::Timeout))),
            cx,
        );
        assert!(
            drain_work(&worker)
                .iter()
                .any(|work| matches!(work, Work::ReadCatalog))
        );
        model.receive((alias, 1, Update::Catalog(Ok(replacement.clone()))), cx);
        assert_eq!(model.state.project_server(replaced), Some(alias));
        let tab = model.state.open_terminal_tab(replaced).expect("alias tab");
        let pane = model.state.project(replaced).expect("alias project").tabs[0].panes[0].id;
        let session = SessionId::new(73).expect("live session");
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("alias session");
        let other_project = ProjectId::new();
        let other = page(3, &[(other_project, "other")]);
        model.receive((remote, 1, Update::Connected(vec![])), cx);
        model.receive((remote, 1, Update::Catalog(Ok(other.clone()))), cx);
        assert_eq!(model.state.project_server(other_project), Some(remote));
        model.state = store::load(&model.path).expect("saved fallback catalogs");
        model.receive(local(1, Update::Catalog(Ok(replacement.clone()))), cx);
        assert_eq!(
            model.state.project_server(replaced),
            Some(ServerId::local())
        );
        assert!(
            model
                .state
                .project(replaced)
                .expect("adopted")
                .tabs
                .iter()
                .any(|entry| entry.id == tab)
        );
        assert!(model.state.server_identity(alias).is_none());
        assert!(model.server_error(alias).is_some());
        assert_eq!(model.state.project_server(other_project), Some(remote));
        let requests = drain_work(&local_worker);
        assert!(
            !requests.iter().any(
                |work| matches!(work, Work::ReadEndReason { session: id, .. } if *id == session)
            ),
            "the local handshake predates the alias terminal"
        );
        assert!(
            requests
                .iter()
                .any(|work| matches!(work, Work::ReadRestoreSessions))
        );
        let live = SessionInfo {
            project: replaced,
            id: session,
            directory: folder.path().into(),
        };
        model.receive(local(1, Update::RestoreSessions(Ok(vec![live]))), cx);
        let size = Size { cols: 80, rows: 24 };
        model.start_attach(pane, size, cx);
        assert!(drain_work(&local_worker).iter().any(|work| matches!(
            work,
            Work::Attach { pane: id, session: Some(live), .. } if *id == pane && *live == session
        )));
    });
}

#[muxy_ui::test]
fn a_failed_local_adoption_keeps_the_alias_connected(cx: &mut TestAppContext) {
    let alias = ServerId::new();
    let mut state = AppState::bootstrap().expect("state");
    state
        .apply_local_catalog(&page(1, &[]), false)
        .expect("cached local");
    let replaced = ProjectId::new();
    let replacement = page(2, &[(replaced, "app")]);
    state
        .apply_provisional_catalog(alias, &replacement)
        .expect("saved alias");
    let (boot, local_worker, remotes) = remote_boot(state, vec![entry(alias, "alias")]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&alias).expect("alias worker");
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        model.receive((alias, 1, Update::Connected(vec![])), cx);
        model.receive((alias, 1, Update::Catalog(Ok(replacement.clone()))), cx);
        let path = model.path.clone();
        model.path = path.join("blocked");
        model.receive(local(1, Update::Catalog(Ok(replacement.clone()))), cx);
        assert_eq!(model.state.project_server(replaced), Some(alias));
        assert_eq!(model.status_of(alias), ServerStatus::Connected);
        assert!(
            !drain_work(&worker)
                .iter()
                .any(|work| matches!(work, Work::Disconnect))
        );
        assert_eq!(
            store::load(&path)
                .expect("saved alias")
                .project_server(replaced),
            Some(alias)
        );
        model.path = path;
        model.receive(local(1, Update::Catalog(Ok(replacement.clone()))), cx);
        assert!(
            drain_work(&worker)
                .iter()
                .any(|work| matches!(work, Work::Disconnect))
        );
        assert_eq!(
            store::load(&model.path)
                .expect("saved adoption")
                .project_server(replaced),
            Some(ServerId::local())
        );
        drain_work(&local_worker);
        model.receive(
            local(
                1,
                Update::RestoreSessions(Err(muxy_client::ClientError::Timeout)),
            ),
            cx,
        );
        assert!(
            local_worker
                .try_iter()
                .any(|(generation, work)| generation > 1 && matches!(work, Work::Connect))
        );
        assert_eq!(model.status_of(alias), ServerStatus::Disconnected);
    });
}

#[muxy_ui::test]
fn a_remote_alias_cannot_claim_the_replaced_local_servers_identity_on_launch(
    cx: &mut TestAppContext,
) {
    let remote = ServerId::new();
    let mut state = AppState::bootstrap().expect("state");
    state
        .apply_local_catalog(&page(1, &[]), false)
        .expect("cached local catalog");
    let (boot, _, remotes) = remote_boot(state, vec![entry(remote, "alias")]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    let (generation, request) = worker.try_recv().expect("connect at launch");
    assert!(matches!(request, Work::Connect));

    let project = ProjectId::new();
    let catalog = || Update::Catalog(Ok(page(2, &[(project, "app")])));
    view.update(cx, |model, cx| {
        model.receive((remote, generation, Update::Connected(vec![])), cx);
    });
    drain_work(&worker);
    view.update(cx, |model, cx| {
        model.receive((remote, generation, catalog()), cx);
        model.receive(local(1, Update::Connected(vec![])), cx);
        model.receive(local(1, catalog()), cx);
        assert_eq!(
            model.state.project_server(project),
            Some(ServerId::local()),
            "the local catalog is accepted"
        );
    });
    assert!(
        drain_work(&worker)
            .iter()
            .any(|work| matches!(work, Work::ReadCatalog))
    );
    view.update(cx, |model, cx| {
        model.receive((remote, generation, catalog()), cx);
        assert!(model.state.server_identity(remote).is_none());
        assert!(model.server_error(remote).is_some());
    });
}

#[muxy_ui::test]
fn remote_devices_are_added_edited_and_forgotten_in_settings_and_the_runtime(
    cx: &mut TestAppContext,
) {
    let other = ServerId::new();
    let (boot, _, remotes) = boot_with(vec![entry(other, "other")]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let other_api = ProjectId::new();
    let device = view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.receive((other, 1, Update::Connected(vec![])), cx);
        let catalog = page(3, &[(other_api, "api")]);
        model.receive((other, 1, Update::Catalog(Ok(catalog))), cx);

        let invalid = model.save_remote_server(None, &form("box", "-oProxyCommand=sh"), cx);
        assert!(invalid.is_err());
        assert_eq!(listed(&path).len(), 1);

        let device = model
            .save_remote_server(None, &form(" ", " dev@box "), cx)
            .expect("added");
        let saved = listed(&path);
        let added = saved
            .iter()
            .find(|entry| entry.id == device)
            .expect("saved");
        assert_eq!(
            (added.name.as_str(), added.ssh.as_str()),
            ("dev@box", "dev@box")
        );
        assert_eq!(model.connection(device), ConnectionState::Connecting);
        device
    });
    let first = remotes.borrow_mut().remove(&device).expect("worker");
    assert!(
        first
            .try_iter()
            .any(|(generation, work)| generation == 1 && matches!(work, Work::Connect))
    );

    let device_api = ProjectId::new();
    view.update(cx, |model, cx| {
        connect_remote(model, device, vec![], &[(device_api, "api")], cx);
        drain_work(&first);
        model
            .save_remote_server(Some(device), &form("box", "dev@box"), cx)
            .expect("renamed");
        assert_eq!(model.server_name(device), Some("box"));
        assert!(model.ready(device), "a new name keeps the connection");
        assert!(
            !drain_work(&first)
                .iter()
                .any(|work| matches!(work, Work::Stop | Work::Connect))
        );

        model
            .save_remote_server(Some(device), &form("box", "dev@box2"), cx)
            .expect("moved");
        assert_eq!(listed(&path)[1].ssh, "dev@box2");
        assert_eq!(model.connection(device), ConnectionState::Connecting);
        assert_eq!(model.state.project_server(device_api), Some(device));
    });
    assert!(first.try_iter().any(|(_, work)| matches!(work, Work::Stop)));
    let second = remotes.borrow_mut().remove(&device).expect("new worker");
    assert!(
        second
            .try_iter()
            .any(|(generation, work)| generation == 3 && matches!(work, Work::Connect)),
        "the new worker counts on past the old one's generation"
    );

    view.update(cx, |model, cx| {
        model
            .forget_remote_servers(&[device], cx)
            .expect("forgotten");
        assert!(listed(&path).iter().all(|entry| entry.id != device));
        assert!(model.server_name(device).is_none());
        assert!(model.servers.get(device).is_none());
        assert!(model.state.project(device_api).is_none());
        assert!(model.state.server_home_directory(device).is_none());
        assert!(
            model.state.project(other_api).is_some(),
            "other servers keep their projects"
        );
    });
    assert!(
        second
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Stop))
    );
}

#[muxy_ui::test]
fn the_status_bar_shows_and_restarts_the_current_projects_server(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (boot, local_work, remotes) = boot_with(vec![entry(remote, "box")]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let api = ProjectId::new();
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        model.receive(
            (
                remote,
                1,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        assert_eq!(model.status_server(), ServerId::local());
        model.select_project(api, cx);
        assert_eq!(model.status_server(), remote);
        assert_eq!(model.server_status(), ServerStatus::Connected);
        assert_eq!(model.server_label(remote), "box");
        assert_eq!(
            model.server_version(remote),
            Some(env!("CARGO_PKG_VERSION"))
        );
    });
    let remote_work = remotes.borrow_mut().remove(&remote).expect("worker");
    drain_work(&remote_work);
    drain_work(&local_work);
    cx.simulate_resize(size(px(1000.0), px(700.0)));
    click(cx, "project-connection-status");
    assert!(cx.debug_bounds("server-popover-name").is_some());
    click(cx, "restart-project-server");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Restart");
    cx.run_until_parked();
    assert!(
        drain_work(&remote_work)
            .iter()
            .any(|work| matches!(work, Work::StopServer { restart: true }))
    );
    assert!(
        !drain_work(&local_work)
            .iter()
            .any(|work| matches!(work, Work::StopServer { .. })),
        "this computer's server keeps running"
    );
    view.update(cx, |model, cx| {
        assert_eq!(model.server_status(), ServerStatus::Stopping);
        assert!(!model.server_control_enabled());
        let stopped = Update::ServerStopped {
            restart: true,
            result: Ok(()),
        };
        model.receive((remote, 1, stopped), cx);
        assert_eq!(model.server_status(), ServerStatus::Connecting);
    });
    assert!(
        remote_work
            .try_iter()
            .any(|(generation, work)| generation == 2 && matches!(work, Work::Connect))
    );
}

#[muxy_ui::test]
fn saving_a_device_also_takes_in_devices_edited_by_hand(cx: &mut TestAppContext) {
    let (boot, _, remotes) = boot_with(vec![]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let by_hand = entry(ServerId::new(), "by hand");
    Settings::default()
        .add_server(by_hand.clone(), &path)
        .expect("hand edit");
    let saved = view.update(cx, |model, cx| {
        let saved = model
            .save_remote_server(None, &form("y", "dev@y"), cx)
            .expect("added");
        assert_eq!(
            model.connection(by_hand.id),
            ConnectionState::Disconnected,
            "a server edited in by hand waits to be connected"
        );
        assert_eq!(
            model.connection(saved),
            ConnectionState::Connecting,
            "the one added here connects"
        );
        saved
    });
    let worker = remotes.borrow_mut().remove(&by_hand.id).expect("worker");
    assert!(
        !worker
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Connect))
    );

    Settings::default()
        .remove_servers(&[by_hand.id], &path)
        .expect("hand edit");
    view.update(cx, |model, cx| {
        model
            .save_remote_server(Some(saved), &form("renamed", "dev@y"), cx)
            .expect("renamed");
        assert!(model.servers.get(by_hand.id).is_none());
        assert!(model.servers.get(saved).is_some());
    });
    assert!(
        worker
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Stop))
    );
}

#[muxy_ui::test]
fn settings_server_control_stays_on_this_computer_while_a_remote_project_is_open(
    cx: &mut TestAppContext,
) {
    let remote = ServerId::new();
    let (boot, local_work, remotes) = boot_with(vec![entry(remote, "box")]);
    let (view, cx) = settings_tab(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let api = ProjectId::new();
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        let loaded = muxy_protocol::ServerSettingsDoc {
            default_shell: None,
            history_budget_bytes: 0,
            shell_integration: true,
            resume_programs: None,
            resume_allowlist: None,
        };
        model.receive_server_settings(Ok(loaded), cx);
        model.select_project(api, cx);
        assert_eq!(model.status_server(), remote);
    });
    let remote_work = remotes.borrow_mut().remove(&remote).expect("worker");
    drain_work(&remote_work);
    drain_work(&local_work);
    let settings = view.read_with(cx, |model, _| {
        model.settings_tab.as_ref().expect("settings").view.clone()
    });
    settings.update(cx, |_, cx| {
        cx.emit(SettingsEvent::ServerControl { restart: false });
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Stop");
    cx.run_until_parked();
    assert!(
        drain_work(&local_work)
            .iter()
            .any(|work| matches!(work, Work::StopServer { restart: false }))
    );
    assert!(
        !drain_work(&remote_work)
            .iter()
            .any(|work| matches!(work, Work::StopServer { .. }))
    );
}

#[test]
fn the_editor_builds_ssh_destinations_from_host_user_and_port() {
    let joined = |host, user, port| join_destination(host, user, port);
    assert_eq!(joined(" box ", "", "").as_deref(), Ok("box"));
    assert_eq!(joined("dev@box", "", "").as_deref(), Ok("dev@box"));
    assert_eq!(joined("box", "dev", "").as_deref(), Ok("dev@box"));
    assert_eq!(joined("box", "", "2222").as_deref(), Ok("ssh://box:2222"));
    assert_eq!(
        joined("fe80::1", "dev", "22").as_deref(),
        Ok("ssh://dev@[fe80::1]:22")
    );
    for (host, user, port, field) in [
        ("", "", "", ServerField::Host),
        ("", "dev", "22", ServerField::Host),
        ("-oProxyCommand=sh", "", "", ServerField::Host),
        ("dev@box", "other", "", ServerField::Host),
        ("my box", "dev", "", ServerField::Host),
        ("box", "a@b", "", ServerField::User),
        ("box", "jo hn", "", ServerField::User),
        ("box", "-o", "", ServerField::User),
        ("box", "", "0", ServerField::Port),
        ("box", "", "70000", ServerField::Port),
    ] {
        let refused = joined(host, user, port).map_err(|error| error.field);
        assert_eq!(refused, Err(Some(field)), "{host} {user} {port}");
    }
    let empty_command = ServerFields {
        ssh_command: Some(String::new()),
        ..ServerFields::default()
    };
    assert_eq!(
        empty_command.entry(None).map_err(|error| error.field),
        Err(Some(ServerField::Command))
    );
    for destination in [
        "box",
        "dev@box",
        "ssh://box:2222",
        "ssh://dev@box:2222",
        "ssh://dev@[fe80::1]:22",
    ] {
        let (host, user, port) = split_destination(destination);
        assert_eq!(
            join_destination(&host, &user, &port).as_deref(),
            Ok(destination)
        );
    }
}

fn short_socket() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::Builder::new()
        .prefix("askpass")
        .tempdir_in("/tmp")
        .expect("socket folder");
    let socket = directory.path().join("askpass.sock");
    (directory, socket)
}

#[muxy_ui::test]
fn passwords_are_asked_when_connecting_and_forgotten_when_refused(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let remote = ServerId::new();
    let mut server = entry(remote, "box");
    server.password_login = true;
    let (boot, _local, remotes) = boot_with(vec![server]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    assert!(
        drain_work(&worker).is_empty(),
        "launching neither connects nor asks"
    );
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        connect_local(model, cx);
        assert!(model.overlay.is_none());
        assert!(model.remote_servers()[0].needs_password);
        model.connect_remote_server(remote, cx);
        assert!(matches!(model.overlay, Some(Overlay::Password(_))));
    });
    cx.run_until_parked();
    cx.simulate_input("hunter2");
    let nodes = muxy_ui::testing::accessibility_tree(cx);
    assert!(
        nodes
            .iter()
            .any(|node| node["role"] == "PasswordInput" && node["focused"] == true)
    );
    assert!(
        nodes
            .iter()
            .all(|node| !node.to_string().contains("hunter2"))
    );
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(
            matches!(model.overlay, Some(Overlay::Password(_))),
            "the prompt waits for the answer"
        );
        assert!(!model.remote_servers()[0].needs_password);
        assert_eq!(model.connection(remote), ConnectionState::Connecting);
        model.receive((remote, 1, refused_login()), cx);
        assert!(
            model.remote_servers()[0].needs_password,
            "a refused password is forgotten"
        );
        assert_eq!(model.error, None);
        let shown = model.server_error(remote).expect("reason");
        assert!(!shown.contains("ssh-agent"), "{shown}");
        assert!(
            matches!(model.overlay, Some(Overlay::Password(_))),
            "a refused password can be typed again"
        );
    });
    cx.run_until_parked();
    cx.simulate_input("hunter3");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let entry = model.settings.server(remote).expect("entry").clone();
        assert_eq!(
            model.servers.passwords.password(&entry).as_deref(),
            Some("hunter3"),
            "typing replaces the refused password"
        );
        connect_remote(model, remote, vec![], &[], cx);
        assert!(model.overlay.is_none(), "a login closes the prompt");
    });
    let connects = drain_work(&worker)
        .iter()
        .filter(|work| matches!(work, Work::Connect))
        .count();
    assert_eq!(connects, 2, "each typed password connected once");
}

fn refused_login() -> Update {
    let error = muxy_client::ClientError::Remote {
        reason: muxy_client::RemoteReason::AuthenticationFailed,
        destination: "box".into(),
        detail: "box: Permission denied (publickey,password).".into(),
    };
    Update::ConnectFailed(error.to_string(), error.remote_reason())
}

#[muxy_ui::test]
fn a_login_goes_on_when_something_else_closes_the_prompt(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let remote = ServerId::new();
    let mut server = entry(remote, "box");
    server.password_login = true;
    let (boot, _local, remotes) = boot_with(vec![server]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        connect_local(model, cx);
        model.new_home_tab(remote, cx);
    });
    cx.run_until_parked();
    cx.simulate_input("hunter2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.dismiss_overlay(cx);
        assert_eq!(model.connection(remote), ConnectionState::Connecting);
        connect_remote(model, remote, vec![], &[], cx);
        let current = model.state.current_project().expect("current");
        let home = model.state.home_project(remote).expect("remote Home").id;
        assert_eq!((current.id, current.tabs.len()), (home, 1));
    });
    assert!(
        !drain_work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Disconnect))
    );
}

#[muxy_ui::test]
fn cancelling_the_password_prompt_stops_the_login(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let remote = ServerId::new();
    let mut server = entry(remote, "box");
    server.password_login = true;
    let (boot, _local, remotes) = boot_with(vec![server]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        connect_local(model, cx);
        model.new_home_tab(remote, cx);
    });
    cx.run_until_parked();
    cx.simulate_input("hunter2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        drain_work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Disconnect))
    );
    view.update(cx, |model, cx| {
        assert!(model.overlay.is_none());
        assert_eq!(model.connection(remote), ConnectionState::Disconnected);
        assert!(model.remote_servers()[0].needs_password);
        model.receive((remote, 1, Update::Connected(vec![])), cx);
        assert_eq!(model.connection(remote), ConnectionState::Disconnected);
        model.connect_remote_server(remote, cx);
        assert!(matches!(model.overlay, Some(Overlay::Password(_))));
    });
}

#[muxy_ui::test]
fn a_session_link_is_dropped_with_a_refused_password_prompt(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let remote = ServerId::new();
    let mut server = entry(remote, "box");
    server.password_login = true;
    let (boot, _local, _remotes) = boot_with(vec![server]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        connect_local(model, cx);
        model
            .state
            .apply_catalog(remote, &page(2, &[]))
            .expect("cached remote catalog");
        let link = muxy_app_core::session_link::SessionLink {
            session: SessionId::new(7).expect("session"),
            server: model.state.server_identity(remote),
            split: None,
        };
        model.open_session_link(link, cx);
        assert!(matches!(model.overlay, Some(Overlay::Password(_))));
    });
    cx.run_until_parked();
    cx.simulate_input("wrong");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.receive((remote, model.generation(remote), refused_login()), cx);
        model.dismiss_overlay(cx);
        acknowledge_catalog(model, cx);
        assert!(model.overlay.is_none(), "the prompt doesn't come back");
    });
}

#[muxy_ui::test]
fn a_remote_home_tab_waits_for_the_password_and_opens_once_connected(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let remote = ServerId::new();
    let mut server = entry(remote, "box");
    server.password_login = true;
    let (boot, _local, remotes) = boot_with(vec![server]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        connect_local(model, cx);
        model.new_home_tab(remote, cx);
        assert!(matches!(model.overlay, Some(Overlay::Password(_))));
    });
    cx.run_until_parked();
    cx.simulate_input("wrong");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.receive((remote, 1, refused_login()), cx);
        assert_eq!(model.error, None, "the prompt says why, not a notice");
    });
    cx.run_until_parked();
    cx.simulate_input("hunter2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        drain_work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Connect))
    );
    view.update(cx, |model, cx| {
        let pending = model.pending_remote.as_mut().expect("waiting tab");
        pending.asked = pending
            .asked
            .checked_sub(Duration::from_secs(120))
            .expect("earlier");
        connect_remote(model, remote, vec![], &[], cx);
        assert!(model.overlay.is_none());
        let current = model.state.current_project().expect("current");
        let home = model.state.home_project(remote).expect("remote Home").id;
        assert_eq!((current.id, current.tabs.len()), (home, 1));
        assert!(model.project_shown(current));
        assert!(model.server_shown(remote), "a Home tab there shows it");

        let later = muxy_protocol::CatalogPage {
            revision: 2,
            ..page(2, &[(home, "Home")])
        };
        let generation = model.generation(remote);
        model.receive((remote, generation, Update::Catalog(Ok(later))), cx);
        let tabs = model.state.project(home).expect("Home").tabs.len();
        assert_eq!(tabs, 1, "a later catalog opens no other tab");

        model
            .forget_remote_servers(&[remote], cx)
            .expect("forgotten");
        let current = model.state.current_project().expect("local Home");
        assert_eq!(current.id, project_id(&model.state));
        assert!(model.project_shown(current));
    });
}

#[muxy_ui::test]
fn a_new_key_file_or_login_reconnects_through_a_new_worker(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let (boot, _, remotes) = boot_with(vec![]);
    let (view, cx) = launch(boot, cx);
    let device = view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        model
            .save_remote_server(None, &form("box", "dev@box"), cx)
            .expect("added")
    });
    let mut worker = remotes.borrow_mut().remove(&device).expect("worker");
    let restarted = |worker: &mut std::sync::mpsc::Receiver<(u64, Work)>| {
        let stopped = worker
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Stop));
        if let Some(new) = remotes.borrow_mut().remove(&device) {
            *worker = new;
        }
        stopped
    };
    let save = |form: &ServerFields, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            model
                .save_remote_server(Some(device), form, cx)
                .expect("saved");
        });
    };
    let keyed = ServerFields {
        identity_file: "~/.ssh/box".into(),
        ..form("box", "dev@box")
    };
    save(&keyed, cx);
    assert!(restarted(&mut worker), "a new key file");
    let renamed = ServerFields {
        name: "renamed".into(),
        ..keyed.clone()
    };
    save(&renamed, cx);
    assert!(!restarted(&mut worker), "a rename keeps the worker");
    let password = ServerFields {
        password_login: true,
        password: "hunter2".into(),
        ..keyed.clone()
    };
    save(&password, cx);
    assert!(restarted(&mut worker), "logging in with a password");
    view.read_with(cx, |model, _| {
        assert!(!model.remote_servers()[0].needs_password);
    });
    let kept = ServerFields {
        password: String::new(),
        ..password
    };
    save(&kept, cx);
    assert!(
        !restarted(&mut worker),
        "an empty field keeps the typed password"
    );
    save(&keyed, cx);
    assert!(restarted(&mut worker), "back to keys");
    view.read_with(cx, |model, _| assert!(!model.servers.passwords.has(device)));
}
