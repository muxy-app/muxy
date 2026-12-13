#[cfg(not(windows))]
use super::servers::work;
use super::servers::{connect_remote, entry, page};
use super::*;
use muxy_app_core::settings::{AppLayout, HostFilter};
use muxy_protocol::{ProjectSession, ProjectSessions, SessionStatus};

fn info(project: ProjectId, id: u64) -> SessionInfo {
    SessionInfo {
        project,
        id: SessionId::new(id).expect("session"),
        directory: muxy_protocol::ServerPath(b"/home/dev".to_vec()),
    }
}

#[cfg(not(windows))]
fn asked_for_sessions(
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    project: ProjectId,
) -> bool {
    work(requests)
        .iter()
        .any(|work| matches!(work, Work::ProjectSessions { project: asked } if *asked == project))
}

fn listed(project: ProjectId, id: u64, shown: bool, attached: bool) -> ProjectSession {
    ProjectSession {
        info: info(project, id),
        status: SessionStatus::Live,
        owner: shown.then(|| muxy_protocol::SessionClient {
            id: muxy_protocol::ClientId::new(),
            kind: muxy_protocol::ClientKind::Mobile,
        }),
        attached,
        name: None,
    }
}

fn listing(
    server: ServerId,
    project: ProjectId,
    sessions: Vec<ProjectSession>,
) -> (ServerId, u64, Update) {
    (
        server,
        1,
        Update::ProjectSessions {
            project,
            result: Ok(ProjectSessions {
                revision: 1,
                sessions,
                next: None,
            }),
        },
    )
}

fn sessions_in(model: &AppModel, project: ProjectId) -> Vec<SessionId> {
    model
        .state
        .project(project)
        .expect("project")
        .tabs
        .iter()
        .flat_map(|tab| &tab.panes)
        .filter_map(muxy_app_core::Pane::session)
        .collect()
}

type TwoServers<'a> = (
    Entity<AppModel>,
    &'a mut VisualTestContext,
    std::sync::mpsc::Receiver<(u64, Work)>,
    Remotes,
);

fn two_servers(remote: ServerId, api: ProjectId, cx: &mut TestAppContext) -> TwoServers<'_> {
    two_servers_in(true, remote, api, cx)
}

fn two_servers_in(
    sidebar_expanded: bool,
    remote: ServerId,
    api: ProjectId,
    cx: &mut TestAppContext,
) -> TwoServers<'_> {
    let (mut boot, requests, remotes) =
        remote_boot(state_with_project(), vec![entry(remote, "devbox")]);
    boot.settings.appearance.sidebar_expanded = sidebar_expanded;
    cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
    });
    (view, cx, requests, remotes)
}

#[cfg(not(windows))]
#[gpui::test]
fn every_servers_projects_are_listed_and_only_this_computers_are_searched_for_other_clients(
    cx: &mut TestAppContext,
) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, requests, remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        let local_home = project_id(&model.state);
        assert!(model.project_listed(first_project(&model.state)));
        assert!(model.project_listed(model.state.project(api).expect("api")));
        assert_eq!(model.status_server(), ServerId::local());

        model.select_project(api, cx);
        assert_eq!(model.status_server(), remote);
        assert_eq!(model.state.current_project_id(), Some(api));
        assert!(
            model.project_listed(first_project(&model.state)),
            "nothing switches"
        );
        model.receive(listing(remote, api, Vec::new()), cx);
        model.receive(listing(ServerId::local(), local_home, Vec::new()), cx);
        let _ = work(&requests);
        let _ = work(&remotes.borrow()[&remote]);

        for server in [ServerId::local(), remote] {
            let changed = Update::Event(ClientEvent::SessionsChanged { revision: 7 });
            model.receive((server, 1, changed), cx);
        }
        let asked: Vec<_> = work(&remotes.borrow()[&remote])
            .into_iter()
            .filter_map(|work| match work {
                Work::ProjectSessions { project } => Some(project),
                _ => None,
            })
            .collect();
        assert_eq!(
            asked,
            [api],
            "another computer lists only the project on screen, never each of its projects"
        );
        assert!(
            asked_for_sessions(&requests, local_home),
            "this computer's are listed for other clients' terminals"
        );
    });
}

#[gpui::test]
fn terminals_other_clients_show_here_open_as_background_tabs_once(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        let local_home = project_id(&model.state);
        model.select_project(api, cx);
        let active = model.state.window().active_pane;
        model.receive(
            listing(
                ServerId::local(),
                local_home,
                vec![
                    listed(local_home, 4, true, false),
                    listed(local_home, 5, false, false),
                    listed(local_home, 6, true, true),
                ],
            ),
            cx,
        );
        assert_eq!(
            sessions_in(model, local_home),
            [SessionId::new(4).expect("id")],
            "only another client's, never one nobody shows or this app's own"
        );
        assert_eq!(
            model.state.current_project_id().expect("api"),
            api,
            "focus stays"
        );
        assert_eq!(model.state.window().active_pane, active);

        model.receive(
            listing(
                ServerId::local(),
                local_home,
                vec![listed(local_home, 4, true, false)],
            ),
            cx,
        );
        assert_eq!(sessions_in(model, local_home).len(), 1, "no second tab");

        model.receive(listing(remote, api, vec![listed(api, 9, true, false)]), cx);
        assert!(
            sessions_in(model, api).is_empty(),
            "another computer's stay in Existing Terminals"
        );
    });
}

#[gpui::test]
fn terminals_a_muxy_command_holds_stay_in_existing_terminals(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        let local_home = project_id(&model.state);
        let mut created = listed(local_home, 7, true, false);
        created.owner = Some(muxy_protocol::SessionClient {
            id: muxy_protocol::ClientId::new(),
            kind: muxy_protocol::ClientKind::Cli,
        });
        model.receive(
            listing(
                ServerId::local(),
                local_home,
                vec![created, listed(local_home, 8, true, false)],
            ),
            cx,
        );
        assert_eq!(
            sessions_in(model, local_home),
            [SessionId::new(8).expect("id")],
            "a phone's opens, a command's stays listed"
        );
    });
}

#[gpui::test]
fn a_terminal_detached_here_is_not_reopened(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    let session = SessionId::new(4).expect("session");
    view.update(cx, |model, cx| {
        let local_home = project_id(&model.state);
        let shown = || {
            listing(
                ServerId::local(),
                local_home,
                vec![listed(local_home, 4, true, false)],
            )
        };
        model.receive(shown(), cx);
        let pane = model
            .state
            .session_panes(ServerId::local(), session)
            .next()
            .expect("opened");
        model.detach_terminal(pane, cx);
        assert!(sessions_in(model, local_home).is_empty());
        assert!(
            model
                .state
                .dismissed_sessions(ServerId::local())
                .contains(&session)
        );
        assert!(
            store::load(&model.path)
                .expect("saved state")
                .dismissed_sessions(ServerId::local())
                .contains(&session),
            "it survives a restart"
        );

        model.receive(shown(), cx);
        assert!(sessions_in(model, local_home).is_empty(), "not reopened");
    });
}

#[gpui::test]
fn the_host_filter_hides_a_server_and_opening_something_there_shows_it_again(
    cx: &mut TestAppContext,
) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-server-local").is_some());
    assert!(
        cx.debug_bounds(format!("sidebar-server-{remote}").leak())
            .is_some()
    );
    assert!(
        cx.debug_bounds(format!("add-project-{remote}").leak())
            .is_some(),
        "every host starts shown"
    );

    let filter = cx.debug_bounds("sidebar-host-filter").expect("filter");
    cx.simulate_click(filter.center(), Modifiers::none());
    cx.run_until_parked();
    let host = cx.debug_bounds("menu-item-3").expect("the other computer");
    cx.simulate_click(host.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(
            matches!(model.overlay, Some(Overlay::Menu(_))),
            "stays open to pick more"
        );
        let groups = model.sidebar_groups();
        assert_eq!(
            groups.iter().map(|group| group.server).collect::<Vec<_>>(),
            [ServerId::local()]
        );
        assert!(
            groups.iter().all(|group| !group.heading),
            "this computer alone has no heading"
        );
    });
    view.update(cx, |model, cx| {
        assert!(model.server_shown(ServerId::local()));
        assert!(!model.server_shown(remote));
        assert!(
            !model
                .sidebar_projects()
                .iter()
                .any(|project| project.id == api)
        );
        let saved =
            muxy_app_core::settings::Appearance::load(&model.path.with_file_name("settings.toml"))
                .expect("settings");
        assert_eq!(
            saved.sidebar_hosts,
            HostFilter::Chosen,
            "kept after a restart"
        );
        assert!(!saved.server_expanded(remote));

        model.toggle_host(ServerId::local(), cx);
        assert!(model.sidebar_projects().is_empty());
        model.select_project(api, cx);
        assert!(model.server_shown(remote), "opening it shows it");
        assert!(!model.server_shown(ServerId::local()));
        assert_eq!(model.navigation_projects(), [api]);

        model.set_host_filter(HostFilter::All, cx);
        assert!(model.server_shown(ServerId::local()) && model.server_shown(remote));
    });
}

#[gpui::test]
fn hiding_the_current_projects_server_moves_off_it_and_new_tab_stays_on_shown_servers(
    cx: &mut TestAppContext,
) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.select_project(api, cx);
        model.toggle_host(remote, cx);
        assert!(
            model
                .state
                .current_project()
                .is_none_or(|project| project.server_id.is_local()),
            "a hidden server's project is not kept selected"
        );

        model.new_tab(cx);
        assert!(
            !model.server_shown(remote),
            "new tab does not show it again"
        );
        let current = model.state.current_project().expect("a project here");
        assert!(current.server_id.is_local());
        assert!(model.active_tab().is_some());
    });
}

#[gpui::test]
fn new_tab_with_nothing_shown_selected_opens_this_computers_home(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (boot, _requests, _remotes) = remote_boot(
        AppState::bootstrap().expect("state"),
        vec![entry(remote, "devbox")],
    );
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        model.select_project(api, cx);
        model.toggle_host(remote, cx);
        assert_eq!(model.state.current_project_id(), None);

        model.new_tab(cx);
        let current = model.state.current_project().expect("Home");
        assert!(current.server_id.is_local());
        assert!(model.active_tab().is_some());
        assert!(!model.server_shown(remote));
    });
}

#[gpui::test]
fn online_hosts_hide_a_disconnected_server(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.set_host_filter(HostFilter::Online, cx);
        assert!(model.server_shown(remote));
        model.disconnect_remote_servers(&[remote], cx);
        assert!(!model.server_shown(remote));
        assert!(model.server_shown(ServerId::local()));
        assert!(
            !model
                .sidebar_projects()
                .iter()
                .any(|project| project.id == api)
        );

        model.toggle_host(ServerId::local(), cx);
        assert_eq!(model.appearance.sidebar_hosts, HostFilter::Chosen);
        assert!(!model.server_shown(ServerId::local()));
        assert!(
            !model.server_shown(remote),
            "picking hosts starts from those shown"
        );
    });
}

#[gpui::test]
fn a_tab_or_project_opened_on_a_collapsed_server_expands_it(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.toggle_host(remote, cx);
        assert!(!model.server_shown(remote));
        model.new_tab_in(api, cx);
        assert_eq!(model.state.current_project_id(), Some(api));
        assert!(model.server_shown(remote), "New Tab in Project shows it");

        model.toggle_host(remote, cx);
        let added = model.add_project_on(remote, "/home/dev/web".into(), true, cx);
        assert!(added.is_some());
        assert!(model.server_shown(remote), "Add Project shows it");
    });
}

#[gpui::test]
fn hiding_other_servers_from_an_older_version_becomes_this_computer_only(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (mut boot, _requests, _remotes) =
        remote_boot(state_with_project(), vec![entry(remote, "devbox")]);
    boot.settings.appearance.sidebar_remote_servers = false;
    boot.settings
        .appearance
        .sidebar_servers_expanded
        .insert(remote, true);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        assert_eq!(model.appearance.sidebar_hosts, HostFilter::Chosen);
        assert_eq!(model.shown_servers(), [ServerId::local()]);
        let saved =
            muxy_app_core::settings::Appearance::load(&model.path.with_file_name("settings.toml"))
                .expect("settings");
        assert_eq!(saved.sidebar_hosts, HostFilter::Chosen);
        assert!(saved.sidebar_remote_servers, "migrated once");
    });
}

#[gpui::test]
fn the_app_never_falls_back_to_a_project_on_a_hidden_server(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        let here = project_id(&model.state);
        model.select_project(api, cx);
        model.toggle_host(remote, cx);
        assert_eq!(model.state.current_project_id(), Some(here));

        model.state.remove_project(here).expect("removed");
        assert_eq!(
            model.state.current_project_id(),
            Some(api),
            "the state falls back to the first project it has"
        );
        model.sync_visible(cx);
        assert_eq!(model.state.current_project_id(), None);
        assert!(!model.server_shown(remote));

        model.new_tab(cx);
        let current = model.state.current_project().expect("Home");
        assert!(current.server_id.is_local());
        assert!(
            !model.server_shown(remote),
            "new tab stays on shown servers"
        );
        model.new_tab(cx);
        assert!(!model.server_shown(remote));

        model.state.select_project(api).expect("api");
        model.sync_visible(cx);
        assert_eq!(model.state.current_project_id(), Some(api));
        assert!(
            model.server_shown(remote),
            "going there from a shown project shows it"
        );
    });
}

#[cfg(not(windows))]
#[gpui::test]
fn a_disconnected_servers_empty_terminal_offers_connect(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, remotes) = two_servers(remote, api, cx);
    let pane = view.update(cx, |model, cx| {
        model.new_tab_in(api, cx);
        model.disconnect_remote_servers(&[remote], cx);
        model.active_pane().expect("pane")
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(format!("pane-offline-{pane}").leak())
            .is_some()
    );
    let _ = work(&remotes.borrow()[&remote]);
    let connect = cx
        .debug_bounds(format!("pane-connect-{pane}").leak())
        .expect("Connect");
    cx.simulate_click(connect.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        work(&remotes.borrow()[&remote])
            .iter()
            .any(|work| matches!(work, Work::Connect))
    );
    assert_eq!(
        view.read_with(cx, |model, _| model.status_of(remote)),
        ServerStatus::Connecting
    );
}

#[cfg(not(windows))]
#[gpui::test]
fn editing_a_disconnected_servers_project_connects_it(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.disconnect_remote_servers(&[remote], cx);
        let _ = work(&remotes.borrow()[&remote]);
        assert!(model.edit_project(|state| state.rename_project(api, "web"), cx));
        assert!(
            work(&remotes.borrow()[&remote])
                .iter()
                .any(|work| matches!(work, Work::Connect)),
            "the rename waits for it, so it connects"
        );
        model.disconnect_remote_servers(&[remote], cx);
        let _ = work(&remotes.borrow()[&remote]);
        assert!(model.edit_project(|_| Ok(()), cx));
        assert!(
            !work(&remotes.borrow()[&remote])
                .iter()
                .any(|work| matches!(work, Work::Connect)),
            "an edit that adds nothing for it leaves it disconnected"
        );
    });
}

#[gpui::test]
fn selecting_a_tab_of_another_project_expands_its_server(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.new_tab_in(api, cx);
        let first = model.active_tab().expect("tab");
        model.new_tab_in(project_id(&model.state), cx);
        model.toggle_host(remote, cx);
        model.select_tab(first, cx);
        assert_eq!(model.state.current_project_id(), Some(api));
        assert!(model.server_shown(remote), "another project's tab shows it");
    });
}

#[gpui::test]
fn settings_and_going_back_expand_the_server_they_open_on(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.new_tab_in(api, cx);
        model.toggle_host(ServerId::local(), cx);
        assert!(!model.server_shown(ServerId::local()));
    });
    view.update_in(cx, AppModel::open_settings);
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(model.server_shown(ServerId::local()), "Settings shows it");
        model.toggle_host(remote, cx);
        assert!(!model.server_shown(remote));
        model.navigate(false, cx);
        assert_eq!(model.state.current_project_id(), Some(api));
        assert!(model.server_shown(remote), "going back shows it");
    });
}

#[cfg(not(windows))]
#[gpui::test]
fn the_agents_panel_shows_every_servers_agents(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    let agent = |project, id| muxy_protocol::AgentActivity {
        session: SessionId::new(id).expect("session"),
        project,
        provider: muxy_protocol::AgentProvider::Claude,
        state: muxy_protocol::AgentState::Working,
        title: None,
    };
    view.update(cx, |model, cx| {
        let local_home = project_id(&model.state);
        for (project, id) in [(local_home, 7), (api, 4)] {
            let tab = model.state.open_terminal_tab(project).expect("tab");
            let pane = model
                .state
                .project(project)
                .expect("project")
                .tabs
                .iter()
                .find(|candidate| candidate.id == tab)
                .expect("tab")
                .panes[0]
                .id;
            model
                .state
                .set_pane_session(pane, Some(SessionId::new(id).expect("session")))
                .expect("session");
        }
        for (server, snapshot) in [
            (ServerId::local(), agent(local_home, 7)),
            (remote, agent(api, 4)),
        ] {
            model.receive(
                (
                    server,
                    1,
                    Update::Activity(Ok(muxy_protocol::ActivitySnapshot {
                        agents: vec![snapshot],
                        ..muxy_protocol::ActivitySnapshot::default()
                    })),
                ),
                cx,
            );
        }
        let mut servers: Vec<_> = model
            .running_agents()
            .into_iter()
            .map(|agent| agent.server)
            .collect();
        servers.sort();
        let mut expected = vec![ServerId::local(), remote];
        expected.sort();
        assert_eq!(servers, expected);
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

#[gpui::test]
fn dismissals_are_forgotten_only_once_the_known_server_answers(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    let session = SessionId::new(4).expect("session");
    view.update(cx, |model, cx| {
        model.state.dismiss_sessions(remote, [session]);
        reconnect(model, remote, page(9, &[]), cx);
        assert!(
            model.state.dismissed_sessions(remote).contains(&session),
            "another server's list changes nothing"
        );
        reconnect(model, remote, page(2, &[(api, "api")]), cx);
        assert!(
            model.state.dismissed_sessions(remote).is_empty(),
            "the known server no longer runs it"
        );
    });
}

#[gpui::test]
fn new_home_tab_opens_on_this_computer_from_another_computers_project(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| model.select_project(api, cx));
    cx.dispatch_action(crate::views::workspace::NewHomeTab);
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.state.current_project_id().expect("home"),
            home_project(&model.state).id
        );
        assert_eq!(home_project(&model.state).tabs.len(), 1);
        assert!(model.pending_remote.is_none());
    });
}

#[gpui::test]
fn new_tab_opens_in_the_current_project_on_any_server(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
    view.update(cx, |model, cx| {
        model.select_project(api, cx);
        model.new_tab(cx);
        assert_eq!(model.state.current_project_id(), Some(api));
        assert_eq!(model.state.project(api).expect("api").tabs.len(), 1);
        assert!(
            first_project(&model.state).tabs.is_empty(),
            "no local terminal"
        );
    });
}

#[gpui::test]
fn the_sidebar_collapsed_to_icons_shows_no_server_headings(cx: &mut TestAppContext) {
    let (remote, api) = (ServerId::new(), ProjectId::new());
    let (_view, cx, _requests, _remotes) = two_servers_in(false, remote, api, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-server-local").is_none());
    assert!(
        cx.debug_bounds(format!("sidebar-server-{remote}").leak())
            .is_none()
    );
    assert!(cx.debug_bounds("add-project").is_some());
    assert!(
        cx.debug_bounds(format!("add-project-{remote}").leak())
            .is_some(),
        "a shown server's projects still show"
    );
}

#[gpui::test]
fn tab_focused_opens_a_tab_when_hiding_hosts_leaves_the_sidebar_empty(cx: &mut TestAppContext) {
    for online in [false, true] {
        let (remote, api) = (ServerId::new(), ProjectId::new());
        let (view, cx, _requests, _remotes) = two_servers(remote, api, cx);
        view.update(cx, |model, cx| {
            model.state.open_terminal_tab(api).expect("remote tab");
            model.set_layout(AppLayout::TabFocused, cx);
        });
        cx.run_until_parked();
        let local_tabs = |model: &AppModel| -> usize {
            model
                .state
                .projects()
                .iter()
                .filter(|project| project.server_id.is_local())
                .map(|project| project.tabs.len())
                .sum()
        };
        view.read_with(cx, |model, _| assert_eq!(local_tabs(model), 0));
        view.update(cx, |model, cx| {
            if online {
                model.set_host_filter(HostFilter::Online, cx);
                model.disconnect(remote, cx);
            } else {
                model.toggle_host(remote, cx);
            }
        });
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            assert!(!model.server_shown(remote), "online: {online}");
            assert_eq!(local_tabs(model), 1, "online: {online}");
            let current = model.state.current_project().expect("current");
            assert!(current.server_id.is_local());
        });
    }
}
