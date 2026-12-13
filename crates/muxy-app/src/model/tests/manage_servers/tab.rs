use super::groups::{grouped, groups, in_group, press, press_with, right_click};
use super::*;
use crate::views::settings::Category;

pub(super) fn open_tab(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |model, cx| model.show_servers_settings(window, cx));
    });
    cx.run_until_parked();
}

pub(super) fn tab_window(
    servers: Vec<ServerEntry>,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext, PathBuf, Remotes) {
    let (boot, _, remotes) = boot_with(servers);
    let path = boot.state_path.with_file_name("settings.toml");
    cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(1600.0)));
    view.update(cx, connect_local);
    (view, cx, path, remotes)
}

#[gpui::test]
fn manage_servers_in_the_popover_opens_settings_at_servers(cx: &mut TestAppContext) {
    let devbox = ServerId::new();
    let (view, cx, _, _) = tab_window(vec![grouped(devbox, "devbox", None)], cx);
    press(cx, "remote-servers-section".into());
    view.read_with(cx, |model, _| {
        assert!(matches!(model.overlay, Some(Overlay::RemoteServers)));
        assert!(
            model.state.settings_tab().is_none(),
            "the popover comes first"
        );
    });
    press(cx, "remote-manage-servers".into());
    view.read_with(cx, |model, cx| {
        let pane = model.active_pane().expect("pane");
        assert!(model.state.is_settings_pane(pane));
        assert!(model.overlay.is_none());
        let settings = model.settings_tab.as_ref().expect("settings tab");
        assert_eq!(settings.view.read(cx).category(), Category::RemoteServers);
    });
    open_tab(&view, cx);
    view.read_with(cx, |model, cx| {
        let pane = model.active_pane().expect("pane");
        assert!(model.state.is_settings_pane(pane));
        let tabs: usize = model
            .state
            .projects()
            .iter()
            .flat_map(|project| &project.tabs)
            .filter(|tab| {
                tab.panes
                    .iter()
                    .any(|pane| model.state.is_settings_pane(pane.id))
            })
            .count();
        assert_eq!(tabs, 1, "opening it again shows the same tab");
        assert!(model.overlay.is_none());
        let settings = model.settings_tab.as_ref().expect("settings tab");
        assert_eq!(settings.view.read(cx).category(), Category::RemoteServers);
    });
    assert!(cx.debug_bounds("servers-tab").is_some());
    assert!(
        cx.debug_bounds("settings-category-Remote Servers")
            .is_some()
    );
    assert!(
        cx.debug_bounds("clients-tab").is_none(),
        "clients have their own page"
    );
    assert!(
        cx.debug_bounds(format!("servers-row-{devbox}").leak())
            .is_some()
    );
}

#[gpui::test]
fn hiding_a_server_keeps_its_tabs_and_connection(cx: &mut TestAppContext) {
    let (remote, project) = (ServerId::new(), ProjectId::new());
    let (view, cx, path, _) = tab_window(vec![grouped(remote, "devbox", None)], cx);
    let tab = view.update(cx, |model, cx| {
        connect_remote(model, remote, vec![], &[(project, "api")], cx);
        model.new_tab_in(project, cx);
        model.active_tab().expect("remote tab")
    });
    for shown in [false, true] {
        view.update(cx, |model, cx| {
            model.toggle_host(remote, cx);
            assert_eq!(model.server_shown(remote), shown);
            assert_eq!(
                model
                    .sidebar_projects()
                    .iter()
                    .any(|entry| entry.id == project),
                shown
            );
            assert!(model.tab(tab).is_some(), "the tab stays open");
            assert_eq!(model.status_of(remote), ServerStatus::Connected);
        });
        assert_eq!(
            Settings::load(&path)
                .expect("settings")
                .appearance
                .server_expanded(remote),
            shown
        );
    }
}

#[gpui::test]
fn searching_settings_finds_the_servers_page(cx: &mut TestAppContext) {
    let (view, cx, _, _) = tab_window(Vec::new(), cx);
    cx.update(|window, cx| view.update(cx, |model, cx| model.open_settings(window, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("servers-tab").is_none());
    press(cx, "settings-search".into());
    cx.simulate_input("pairing");
    cx.run_until_parked();
    press(cx, "settings-manage-clients".into());
    assert!(cx.debug_bounds("clients-tab").is_some());
    assert_eq!(shown_page(&view, cx), Some(Category::Clients));
    press(cx, "settings-search".into());
    cx.simulate_input("ssh");
    cx.run_until_parked();
    press(cx, "settings-manage-servers".into());
    assert!(cx.debug_bounds("servers-tab").is_some());
    assert_eq!(shown_page(&view, cx), Some(Category::RemoteServers));
}

fn shown_page(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Option<Category> {
    view.read_with(cx, |model, cx| {
        model
            .settings_tab
            .as_ref()
            .map(|settings| settings.view.read(cx).category())
    })
}

#[gpui::test]
fn boxes_and_select_all_choose_what_the_bar_acts_on(cx: &mut TestAppContext) {
    let (api, db, devbox) = (ServerId::new(), ServerId::new(), ServerId::new());
    let (view, cx, path, _) = tab_window(
        vec![
            grouped(api, "api", Some("Production")),
            grouped(db, "db", Some("Production")),
            grouped(devbox, "devbox", None),
        ],
        cx,
    );
    open_tab(&view, cx);
    let selection =
        |cx: &mut VisualTestContext| view.read_with(cx, |model, _| model.remote_selection.clone());
    press(cx, format!("servers-row-{api}"));
    assert!(selection(cx).is_empty(), "clicking a row selects nothing");

    press(cx, format!("checkbox-server-{api}"));
    press(cx, format!("checkbox-server-{devbox}"));
    assert_eq!(selection(cx), [api, devbox]);
    press(cx, "checkbox-servers-select-all".into());
    assert_eq!(
        selection(cx),
        [api, devbox, db],
        "Select all ticks the rest"
    );
    press(cx, "checkbox-servers-select-all".into());
    assert!(
        selection(cx).is_empty(),
        "and clears them once all are ticked"
    );
    press(cx, "servers-select-all-label".into());
    assert_eq!(selection(cx).len(), 3, "so does its label");
    press(cx, "checkbox-servers-select-all".into());

    press(cx, format!("checkbox-server-{db}"));
    press_with(cx, format!("checkbox-server-{devbox}"), Modifiers::shift());
    assert_eq!(selection(cx), [db, devbox], "a range in shown order");
    press(cx, "servers-remove".into());
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Forget");
    cx.run_until_parked();
    assert_eq!(groups(&path), [in_group("api", "Production")]);
}

#[gpui::test]
fn right_click_acts_on_the_server_or_the_selection_without_changing_it(cx: &mut TestAppContext) {
    let (api, db, devbox) = (ServerId::new(), ServerId::new(), ServerId::new());
    let (view, cx, path, _) = tab_window(
        vec![
            grouped(api, "api", Some("Production")),
            grouped(db, "db", Some("Production")),
            grouped(devbox, "devbox", None),
        ],
        cx,
    );
    view.update(cx, |model, cx| {
        model.disconnect_remote_servers(&[api, db, devbox], cx);
    });
    open_tab(&view, cx);
    press(cx, format!("checkbox-server-{api}"));
    right_click(cx, format!("servers-row-{devbox}"));
    view.read_with(cx, |model, _| {
        assert!(matches!(model.overlay, Some(Overlay::Menu(_))));
        assert_eq!(model.remote_selection, [api], "right-click selects nothing");
    });
    press(cx, "menu-label-Remove…".into());
    cx.simulate_prompt_answer("Forget");
    cx.run_until_parked();
    assert_eq!(
        groups(&path),
        [in_group("api", "Production"), in_group("db", "Production")],
        "an unselected server's menu acts on that server only"
    );

    press(cx, format!("checkbox-server-{db}"));
    right_click(cx, format!("servers-row-{db}"));
    view.read_with(cx, |model, _| assert_eq!(model.remote_selection, [api, db]));
    press(cx, "menu-item-2".into());
    cx.simulate_prompt_answer("Forget");
    cx.run_until_parked();
    assert!(
        groups(&path).is_empty(),
        "a selected server's menu acts on all"
    );
}

#[gpui::test]
fn disconnect_from_the_server_menu_cancels_a_waiting_startup_retry(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, remotes) = tab_window(vec![grouped(remote, "box", None)], cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    open_tab(&view, cx);
    let (generation, request) = worker.try_recv().expect("startup request");
    assert!(matches!(request, Work::Connect));
    view.update(cx, |model, cx| {
        let unreachable = Some(muxy_client::RemoteReason::Unreachable);
        model.receive(
            (
                remote,
                generation,
                Update::ConnectFailed("offline".into(), unreachable),
            ),
            cx,
        );
    });
    right_click(cx, format!("servers-row-{remote}"));
    view.read_with(cx, |model, _| {
        assert_eq!(model.connection(remote), ConnectionState::Disconnected);
    });
    press(cx, "menu-label-Disconnect".into());
    cx.executor().advance_clock(Duration::from_secs(120));
    cx.run_until_parked();
    assert!(
        !work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Connect | Work::ConnectWithSsh(_)))
    );
    view.update(cx, |model, cx| model.connect_remote_server(remote, cx));
    assert!(matches!(worker.try_recv(), Ok((_, Work::Connect))));
}

#[gpui::test]
fn a_disconnected_server_waits_for_connect_or_its_project(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, remotes) = tab_window(vec![grouped(remote, "box", None)], cx);
    let project = ProjectId::new();
    view.update(cx, |model, cx| {
        connect_remote(model, remote, vec![], &[(project, "api")], cx);
    });
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    work(&worker);
    view.update(cx, |model, cx| {
        model.disconnect_remote_servers(&[remote], cx);
        assert_eq!(model.connection(remote), ConnectionState::Disconnected);
        let dropped = Update::ConnectFailed("Connection closed".into(), None);
        model.receive((remote, 1, dropped), cx);
    });
    assert!(
        work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Disconnect))
    );
    cx.executor().advance_clock(Duration::from_secs(120));
    cx.run_until_parked();
    assert!(
        !work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Connect)),
        "it doesn't retry by itself"
    );
    view.update(cx, |model, cx| model.select_project(project, cx));
    assert!(
        work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Connect)),
        "opening its project connects it"
    );
}

#[gpui::test]
fn the_search_takes_typing_and_drops_hidden_servers_from_the_selection(cx: &mut TestAppContext) {
    let (api, db) = (ServerId::new(), ServerId::new());
    let (view, cx, _, _) = tab_window(
        vec![
            grouped(api, "api", Some("Production")),
            grouped(db, "db", Some("Production")),
        ],
        cx,
    );
    open_tab(&view, cx);
    press(cx, format!("checkbox-server-{db}"));
    press(cx, "servers-search".into());
    cx.simulate_input("api");
    cx.run_until_parked();
    view.read_with(cx, |model, cx| {
        let search = model.servers_page.search_input().expect("search");
        assert_eq!(search.read(cx).text(), "api");
        assert!(
            model.remote_selection.is_empty(),
            "a server the search hides is no longer selected"
        );
    });
}

#[gpui::test]
fn disconnecting_a_connecting_server_tells_its_worker(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, remotes) = tab_window(vec![grouped(remote, "box", None)], cx);
    let worker = remotes.borrow_mut().remove(&remote).expect("worker");
    view.update(cx, |model, cx| {
        model.reconnect_remote_server(remote, cx);
        assert_eq!(model.connection(remote), ConnectionState::Connecting);
        model.disconnect_remote_servers(&[remote], cx);
        assert_eq!(model.connection(remote), ConnectionState::Disconnected);
    });
    assert!(
        work(&worker)
            .iter()
            .any(|work| matches!(work, Work::Disconnect))
    );
}

#[gpui::test]
fn settings_open_on_this_computer_from_another_computers_project(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, _) = tab_window(vec![grouped(remote, "box", None)], cx);
    let project = ProjectId::new();
    view.update(cx, |model, cx| {
        connect_remote(model, remote, vec![], &[(project, "api")], cx);
        model.select_project(project, cx);
    });
    open_tab(&view, cx);
    view.read_with(cx, |model, _| {
        let (owner, _) = model.state.settings_tab().expect("tab");
        assert_eq!(owner, project_id(&model.state));
    });
    open_tab(&view, cx);
    view.read_with(cx, |model, _| {
        let tabs = model
            .state
            .projects()
            .iter()
            .flat_map(|project| &project.tabs)
            .filter(|tab| {
                tab.panes
                    .iter()
                    .any(|pane| model.state.is_settings_pane(pane.id))
            })
            .count();
        assert_eq!(tabs, 1, "opening it again selects it");
    });
}
