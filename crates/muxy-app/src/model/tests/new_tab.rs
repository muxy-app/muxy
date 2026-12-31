use super::*;
use crate::views::project_picker::Purpose;
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::runtime;
use std::sync::{Arc, Mutex};

fn open_add_project(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(ShortcutId::AddProject.definition().keys[0]);
    cx.run_until_parked();
}

fn open_new_tab(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(ShortcutId::NewTabInProject.definition().keys[0]);
    cx.run_until_parked();
}

fn picker_purpose(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Option<Purpose> {
    view.read_with(cx, |model, cx| match &model.overlay {
        Some(Overlay::Projects { picker, .. }) => Some(picker.read(cx).purpose()),
        _ => None,
    })
}

fn load_folders(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(125));
    cx.run_until_parked();
}

fn secondary_confirm(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-shift-enter"
    });
    cx.run_until_parked();
}

fn replace_query(cx: &mut VisualTestContext, query: &str) {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input(query);
}

#[muxy_ui::test]
fn saved_projects_open_tabs_and_win_over_folders_and_pending_searches(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    std::fs::create_dir(root.path().join("Needle saved")).expect("saved folder");
    std::fs::create_dir(root.path().join("Needle other")).expect("other folder");
    let mut state = state_with_home();
    let project = state
        .add_project(ServerId::local(), root.path().join("Needle saved"))
        .expect("project");
    state.rename_project(project, "Needle").expect("rename");
    state.select_project(home_project(&state).id).expect("home");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    open_new_tab(cx);
    cx.simulate_input("other");
    replace_query(cx, "Needle");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert_eq!(current.id, project);
        assert_eq!(current.tabs.len(), 1);
        assert_eq!(model.state.projects().len(), 2);
        assert_eq!(first_project(&model.state).tabs, []);
        assert!(model.overlay.is_none());
    });
    std::fs::remove_dir(root.path().join("Needle saved")).expect("remove saved folder");
    view.update(cx, AppModel::refresh_project_statuses);
    open_new_tab(cx);
    cx.simulate_input("other");
    load_folders(cx);
    replace_query(cx, "Needle");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.projects().len(), 2);
        assert_eq!(home_project(&model.state).tabs.len(), 1);
        assert!(model.overlay.is_none());
        let pane = model.active_pane().expect("home pane");
        let mut saved = store::load(&model.path).expect("saved state");
        assert_eq!(
            saved.prepare_creation(pane, root.path()).0,
            root.path()
                .join("Needle other")
                .as_os_str()
                .as_encoded_bytes()
        );
    });
}

#[muxy_ui::test]
fn folder_search_runs_below_saved_project_matches_and_without_them(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let saved = root.path().join("Saved");
    let folder = root.path().join("nested").join("Needle Unsaved");
    for path in [&saved, &folder] {
        std::fs::create_dir_all(path).expect("folder");
    }
    let mut state = state_with_home();
    let project = state
        .add_project(ServerId::local(), saved)
        .expect("project");
    state
        .rename_project(project, "Needle Saved")
        .expect("rename");
    state.select_project(home_project(&state).id).expect("home");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    let project_row: &str = format!("picker-row-{project}").leak();

    open_new_tab(cx);
    cx.simulate_input("Needle");
    cx.run_until_parked();
    assert!(cx.debug_bounds(project_row).is_some());
    assert!(cx.debug_bounds("picker-row-search-0").is_none());
    load_folders(cx);
    let saved_row = cx.debug_bounds(project_row).expect("saved project");
    let folder_row = cx
        .debug_bounds("picker-row-search-0")
        .expect("matching folder");
    assert!(saved_row.bottom() <= folder_row.top());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert_eq!(current.id, project);
        assert_eq!(current.tabs.len(), 1);
        assert!(model.overlay.is_none());
    });

    open_new_tab(cx);
    cx.simulate_input("Needle");
    load_folders(cx);
    cx.simulate_keystrokes("down tab");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert_eq!(model.state.projects().len(), 2);
        assert_eq!(home_project(&model.state).tabs.len(), 1);
        let pane = model.active_pane().expect("home pane");
        let mut saved = store::load(&model.path).expect("saved state");
        assert_eq!(
            saved.prepare_creation(pane, root.path()).0,
            folder.as_os_str().as_encoded_bytes()
        );
    });

    open_new_tab(cx);
    cx.simulate_input("Needle");
    replace_query(cx, "Needle Unsaved");
    load_folders(cx);
    assert!(cx.debug_bounds("picker-row-search-0").is_some());
    secondary_confirm(cx);
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert!(model.overlay.is_none());
        assert_eq!(model.state.projects().len(), 3);
        assert_eq!(current.directory, folder);
        assert_eq!(current.tabs.len(), 1);
        assert_eq!(home_project(&model.state).tabs.len(), 1);
    });
}

#[muxy_ui::test]
fn saved_local_paths_with_trailing_spaces_open_tabs_in_their_project(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let folder = root.path().join("Saved ");
    std::fs::create_dir(&folder).expect("folder");
    let mut state = state_with_project();
    let project = state
        .add_project(ServerId::local(), folder.clone())
        .expect("project");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    for query in ["Saved".to_owned(), format!("{}/", folder.display())] {
        open_new_tab(cx);
        cx.simulate_input(&query);
        load_folders(cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert!(model.overlay.is_none());
        assert_eq!(current.id, project);
        assert_eq!(current.directory, folder);
        assert_eq!(current.tabs.len(), 2);
        assert_eq!(first_project(&model.state).tabs, []);
    });
}

#[muxy_ui::test]
fn unmatched_folders_open_home_terminals_or_add_projects_with_secondary_confirmation(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().expect("root");
    let folder = root.path().join("nested/Needle Folder");
    std::fs::create_dir_all(&folder).expect("folder");
    let (mut boot, requests) = stub_boot(state_with_home());
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
    });

    open_new_tab(cx);
    cx.simulate_input("Needle");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let home = view.update(cx, |model, cx| {
        let home = home_project(&model.state).id;
        assert_eq!(model.state.current_project_id(), Some(home));
        assert_ne!(home_project(&model.state).directory, folder);
        assert_eq!(home_project(&model.state).tabs.len(), 1);
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(model.state.project_intents(ServerId::local()), []);
        assert!(model.overlay.is_none());
        model.start_attach(
            model.active_pane().expect("pane"),
            Size { cols: 80, rows: 24 },
            cx,
        );
        model.finish_saves(cx);
        home
    });
    assert!(requests.try_iter().any(|(_, work)| matches!(
        work,
        Work::Attach { project, directory, session: None, .. }
            if project == home && directory == folder
    )));

    open_new_tab(cx);
    cx.simulate_input("Needle");
    load_folders(cx);
    secondary_confirm(cx);
    let project = view.update(cx, |model, cx| {
        let current = model.state.current_project().expect("project");
        assert_eq!(current.directory, folder);
        assert_eq!(current.tabs.len(), 1);
        assert_eq!(home_project(&model.state).tabs.len(), 1);
        assert_eq!(model.state.projects().len(), 2);
        assert_eq!(saved_state(model, cx), model.state);
        assert!(model.overlay.is_none());
        acknowledge_catalog(model, cx);
        model.start_attach(
            model.active_pane().expect("first terminal"),
            Size { cols: 80, rows: 24 },
            cx,
        );
        model.finish_saves(cx);
        model.state.current_project_id().expect("project")
    });
    assert!(requests.try_iter().any(|(_, work)| matches!(
        work,
        Work::Attach { project: owner, directory, session: None, .. }
            if owner == project && directory == folder
    )));
}

#[muxy_ui::test]
fn typed_paths_add_a_project_with_a_terminal_and_open_another_when_reopened(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().expect("root");
    let folder = root.path().join("Alpha Folder");
    std::fs::create_dir(&folder).expect("folder");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    open_add_project(cx);
    cx.simulate_input(&root.path().join("Al").to_string_lossy());
    load_folders(cx);
    cx.simulate_keystrokes("tab");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (project, pane) = view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert_eq!(current.directory, folder);
        assert_eq!(current.tabs.len(), 1);
        assert_eq!(store::load(&model.path).expect("saved state"), model.state);
        assert!(model.overlay.is_none());
        (current.id, model.active_pane().expect("first terminal"))
    });

    open_add_project(cx);
    assert!(view.read_with(cx, |model, _| matches!(
        model.overlay,
        Some(Overlay::Projects { .. })
    )));
    cx.simulate_input(&folder.to_string_lossy());
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert_eq!(current.id, project);
        assert_ne!(model.active_pane(), Some(pane));
        assert_eq!(current.tabs.len(), 2);
        assert_eq!(store::load(&model.path).expect("saved state"), model.state);
        assert_eq!(model.state.projects().len(), 1);
        assert!(model.overlay.is_none());
    });
}

#[muxy_ui::test]
fn typed_paths_keep_home_and_persist_each_terminal_directory_before_connecting(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().expect("root");
    let saved_folder = root.path().join("Saved Folder");
    let other_folder = root.path().join("Other Folder");
    std::fs::create_dir_all(saved_folder.join("Child")).expect("saved folder");
    std::fs::create_dir(&other_folder).expect("other folder");
    let mut state = state_with_home();
    let home = home_project(&state).id;
    let home_directory = home_project(&state).directory.clone();
    let project = state
        .add_project(ServerId::local(), saved_folder.clone())
        .expect("project");
    let (mut boot, requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    let mut expected = Vec::new();

    for (query, complete, folder) in [
        (
            format!("{}/", saved_folder.join("Child").display()),
            false,
            saved_folder.join("Child"),
        ),
        (
            root.path().join("Ot").to_string_lossy().into_owned(),
            true,
            other_folder,
        ),
    ] {
        open_new_tab(cx);
        cx.simulate_input(&query);
        load_folders(cx);
        if complete {
            cx.simulate_keystrokes("tab");
            load_folders(cx);
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let pane = view.read_with(cx, |model, _| {
            assert_eq!(model.state.current_project_id(), Some(home));
            assert_eq!(home_project(&model.state).directory, home_directory);
            assert_eq!(home_project(&model.state).tabs.len(), expected.len() + 1);
            assert_eq!(model.state.projects().len(), 2);
            assert_eq!(model.state.project_intents(ServerId::local()).len(), 1);
            assert_eq!(
                model.state.project(project).expect("saved project").tabs,
                []
            );
            assert!(model.overlay.is_none());
            let pane = model.active_pane().expect("pane");
            let mut saved = store::load(&model.path).expect("saved state");
            assert_eq!(saved, model.state);
            assert_eq!(
                saved.prepare_creation(pane, &home_directory).0,
                folder.as_os_str().as_encoded_bytes()
            );
            pane
        });
        expected.push((pane, folder));
    }
    view.update(cx, |model, cx| {
        model.new_tab(cx);
        expected.push((
            model.active_pane().expect("normal home pane"),
            home_directory,
        ));
        connect_local(model, cx);
        for (pane, _) in &expected {
            model.start_attach(*pane, Size { cols: 80, rows: 24 }, cx);
        }
        model.finish_saves(cx);
    });
    let attached: Vec<_> = requests
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::Attach {
                pane,
                project,
                directory,
                session: None,
                ..
            } => {
                assert_eq!(project, home);
                Some((pane, directory))
            }
            _ => None,
        })
        .collect();
    assert_eq!(attached.len(), expected.len());
    for expected in expected {
        assert!(attached.contains(&expected));
    }
}

fn compact_footer_bounds(cx: &mut VisualTestContext) -> [runtime::Bounds<runtime::Pixels>; 2] {
    assert!(cx.debug_bounds("picker-footer-finder").is_none());
    assert!(cx.debug_bounds("picker-footer-location").is_none());
    let actions = ["picker-footer-confirm", "picker-footer-secondary-confirm"]
        .map(|id| cx.debug_bounds(id).expect("footer action"));
    let footer = cx.debug_bounds("picker-footer").expect("footer");
    let panel = cx.debug_bounds("project-picker").expect("picker panel");
    assert!(footer.size.height <= px(29.0));
    assert!(footer.bottom() <= panel.bottom());
    for action in actions {
        assert_eq!(action.top(), actions[0].top());
        assert_eq!(action.size.height, px(20.0));
        assert!(action.left() >= panel.left());
        assert!(action.right() <= panel.right());
        assert!(action.top() >= footer.top());
        assert!(action.bottom() <= footer.bottom());
    }
    for pair in actions.windows(2) {
        assert!(pair[0].right() < pair[1].left());
    }
    actions
}

#[muxy_ui::test]
fn folder_clicks_still_browse_and_footer_actions_choose_home_or_project(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let folder = root.path().join("Alpha Folder");
    std::fs::create_dir_all(folder.join("Child")).expect("folder");
    let (mut boot, _requests) = stub_boot(state_with_home());
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    open_new_tab(cx);
    cx.simulate_input(&root.path().join("Missing").to_string_lossy());
    load_folders(cx);
    compact_footer_bounds(cx);
    cx.simulate_keystrokes("escape");

    for add_project in [false, true] {
        open_new_tab(cx);
        cx.simulate_input(&format!("{}/", root.path().display()));
        load_folders(cx);
        let child = cx.debug_bounds("picker-row-path-1").expect("child folder");
        cx.simulate_click(child.center(), Modifiers::default());
        load_folders(cx);
        assert!(view.read_with(cx, |model, _| matches!(
            model.overlay,
            Some(Overlay::Projects { .. })
        )));
        let [primary, secondary] = compact_footer_bounds(cx);
        cx.simulate_click(
            if add_project {
                secondary.center()
            } else {
                primary.center()
            },
            Modifiers::default(),
        );
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            assert!(model.overlay.is_none());
            assert_eq!(home_project(&model.state).tabs.len(), 1);
            assert_eq!(
                model.state.projects().len(),
                if add_project { 2 } else { 1 }
            );
            let current = model.state.current_project().expect("current");
            if add_project {
                assert_eq!(current.directory, folder);
                assert_eq!(current.tabs.len(), 1);
            } else {
                assert_eq!(current.id, home_project(&model.state).id);
                let pane = model.active_pane().expect("pane");
                let mut saved = store::load(&model.path).expect("saved state");
                assert_eq!(
                    saved.prepare_creation(pane, root.path()).0,
                    folder.as_os_str().as_encoded_bytes()
                );
            }
        });
    }
}

#[muxy_ui::test]
fn project_and_home_terminals_are_rolled_back_when_they_cannot_be_saved(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let folder = root.path().join("Target");
    std::fs::create_dir(&folder).expect("folder");
    std::fs::write(root.path().join("blocked"), "file").expect("blocked storage");
    let (mut boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
    });
    open_new_tab(cx);
    cx.simulate_input(&folder.to_string_lossy());
    load_folders(cx);
    let (path, state) = view.update(cx, |model, _| {
        let path = std::mem::replace(&mut model.path, root.path().join("blocked/state.json"));
        (path, model.state.clone())
    });
    for key in [
        "enter",
        ShortcutId::PopoverSecondaryConfirm.definition().keys[0],
    ] {
        replace_query(cx, &folder.to_string_lossy());
        load_folders(cx);
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            assert_eq!(model.state, state);
            assert!(model.error.is_some());
            assert!(matches!(model.overlay, Some(Overlay::Projects { .. })));
            assert_eq!(store::load(&path).expect("saved state"), state);
        });
    }
    view.update(cx, |model, _| model.path = path);
    assert!(
        !requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Attach { .. }))
    );
}

#[muxy_ui::test]
fn invalid_terminal_paths_never_create_folders_projects_or_tabs(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("notes.txt"), "notes").expect("file");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    open_new_tab(cx);
    for key in ShortcutId::PopoverConfirm.definition().keys {
        for name in ["Missing", "notes.txt"] {
            replace_query(cx, &root.path().join(name).to_string_lossy());
            load_folders(cx);
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert!(!cx.has_pending_prompt());
            view.read_with(cx, |model, _| {
                assert_eq!(model.state.projects(), []);
                assert!(matches!(model.overlay, Some(Overlay::Projects { .. })));
            });
        }
    }
    assert!(!root.path().join("Missing").exists());
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |model, _| model.overlay.is_none()));
}

#[muxy_ui::test]
fn new_tab_in_project_offers_every_project_while_the_current_server_is_disconnected(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().expect("root");
    let server = ServerId::new();
    let project = ProjectId::new();
    let (mut boot, _requests, _remotes) = remote_boot(
        AppState::bootstrap().expect("state"),
        vec![servers::entry(server, "buildbox")],
    );
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        servers::connect_remote(model, server, vec![], &[(project, "api")], cx);
        model.select_project(project, cx);
        model.disconnect_remote_servers(&[server], cx);
    });
    open_new_tab(cx);
    assert_eq!(picker_purpose(&view, cx), Some(Purpose::NewTab));
    view.read_with(cx, |model, _| {
        assert!(model.pending_remote.is_none(), "nothing waits for buildbox");
        assert_eq!(model.status_of(server), ServerStatus::Disconnected);
    });
}

#[muxy_ui::test]
fn new_tab_in_project_browses_the_current_projects_server(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let server = ServerId::new();
    let project = ProjectId::new();
    let (mut boot, _requests, _remotes) = remote_boot(
        state_with_project(),
        vec![servers::entry(server, "buildbox")],
    );
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        servers::connect_remote(model, server, vec![], &[(project, "api")], cx);
    });
    open_new_tab(cx);
    assert_eq!(picker_purpose(&view, cx), Some(Purpose::NewTab));
    cx.simulate_keystrokes("escape");
    view.update(cx, |model, cx| model.select_project(project, cx));
    open_new_tab(cx);
    view.read_with(cx, |model, _| {
        assert!(
            model
                .pending_remote
                .is_some_and(|pending| pending.server == server
                    && pending.intent == RemoteIntent::Folders(Purpose::NewTab)),
            "it browses buildbox once its extension connection is up"
        );
        assert!(
            model
                .state
                .projects()
                .iter()
                .all(|project| project.tabs.is_empty())
        );
    });
}

#[cfg(not(windows))]
#[muxy_ui::test]
fn sidebar_add_project_menu_and_remote_button_remain_separate(cx: &mut TestAppContext) {
    use muxy_app_core::settings::SidebarCollapsedStyle;

    let root = tempfile::tempdir().expect("root");
    let server = ServerId::new();
    let (mut boot, _requests, _remotes) = remote_boot(
        AppState::bootstrap().expect("state"),
        vec![servers::entry(server, "buildbox")],
    );
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.connect_server(server, cx);
        model.receive(
            (server, 1, Update::ConnectFailed("offline".into(), None)),
            cx,
        );
    });

    for expanded in [true, false] {
        view.update(cx, |model, cx| {
            model.appearance.sidebar_expanded = expanded;
            model.appearance.sidebar_collapsed_style = SidebarCollapsedStyle::Icons;
            model.appearance.sidebar_expanded_width = Some(180.0);
            cx.notify();
        });
        cx.run_until_parked();
        let sidebar = cx.debug_bounds("workspace-sidebar").expect("sidebar");
        let hosts = cx.debug_bounds("sidebar-host-filter").expect("host filter");
        let extensions = cx.debug_bounds("sidebar-extensions").expect("extensions");
        let remote = cx.debug_bounds("remote-servers-section").expect("remote");
        let settings = cx.debug_bounds("settings-button").expect("settings");
        assert!(cx.debug_bounds("sidebar-add-project").is_none());
        assert!(cx.debug_bounds("remote-servers-dot").is_some());
        for button in [hosts, extensions, remote, settings] {
            assert!(button.left() >= sidebar.left());
            assert!(button.right() <= sidebar.right());
            assert!(button.top() >= sidebar.top());
            assert!(button.bottom() <= sidebar.bottom());
        }
        assert_eq!(remote.size, settings.size);
        assert_eq!(extensions.size, settings.size);
        assert_eq!(hosts.size, settings.size);
        if expanded {
            assert!(hosts.left() - sidebar.left() < remote.size.width);
            assert!(hosts.right() <= extensions.left());
            assert!(extensions.right() <= remote.left());
            assert!(remote.right() <= settings.left());
            assert!(sidebar.right() - settings.right() < settings.size.width);
            for button in [hosts, extensions, remote] {
                assert_eq!(button.top(), settings.top());
            }
            let metrics = view.read_with(cx, |model, _| model.metrics);
            assert_eq!(settings.size.height, metrics.control_medium());
            assert_eq!(
                sidebar.bottom() - settings.center().y,
                metrics.status_bar_height() / 2.,
                "level with the status bar beside it"
            );
        } else {
            assert!(hosts.bottom() < extensions.top());
            assert!(extensions.bottom() < remote.top());
            assert!(remote.bottom() < settings.top());
            for button in [hosts, extensions, remote] {
                assert_eq!(button.left(), settings.left());
            }
        }

        cx.simulate_click(remote.center(), Modifiers::none());
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            assert!(matches!(model.overlay, Some(Overlay::RemoteServers)));
            assert_eq!(model.remote_anchor.get(), Some(remote));
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(view.read_with(cx, |model, _| model.overlay.is_none()));
    }

    click(cx, "add-project");
    click(cx, "menu-label-Folder…");
    cx.simulate_input(&root.path().to_string_lossy());
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(
            model.state.current_project().expect("project").tabs.len(),
            1
        );
    });
}

#[muxy_ui::test]
fn the_add_project_row_follows_the_project_list_and_opens_the_source_menu(cx: &mut TestAppContext) {
    for expanded in [true, false] {
        let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
        boot.settings.appearance.sidebar_expanded = expanded;
        let (_view, window) = launch(boot, cx);
        let list = window
            .debug_bounds("projects-scroll")
            .expect("project list");
        let bounds = window.debug_bounds("add-project").expect("add project row");
        assert!(bounds.left() >= list.left() && bounds.right() <= list.right());
        assert!(bounds.top() >= list.top() && bounds.bottom() <= list.bottom());
        window.simulate_click(bounds.center(), Modifiers::none());
        window.run_until_parked();
        assert!(window.debug_bounds("menu-label-Folder…").is_some());
    }
}

#[muxy_ui::test]
fn new_home_tab_adds_tabs_to_the_home_project(cx: &mut TestAppContext) {
    let keys = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-shift-n"
    };
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, window) = launch(boot, cx);
    for _ in 0..2 {
        window.simulate_keystrokes(keys);
        window.run_until_parked();
    }
    view.read_with(window, |model, _| {
        assert_eq!(model.state.projects().len(), 1);
        let current = model.state.current_project().expect("current project");
        assert_eq!(current.tabs.len(), 2);
    });
}

#[muxy_ui::test]
fn a_focused_sidebar_offers_add_project_in_its_filter_menu_instead_of_a_row(
    cx: &mut TestAppContext,
) {
    let (mut boot, _requests) = stub_boot(state_with_project());
    boot.settings.appearance.sidebar_expanded = true;
    boot.settings.appearance.sidebar_focus = true;
    let (_view, window) = launch(boot, cx);
    assert!(window.debug_bounds("add-project").is_none());
    click(window, "sidebar-host-filter");
    click(window, "menu-label-Add Project");
    assert!(window.debug_bounds("menu-label-Folder…").is_some());
}

#[muxy_ui::test]
fn a_focused_collapsed_sidebar_keeps_its_add_project_row(cx: &mut TestAppContext) {
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.appearance.sidebar_expanded = false;
    boot.settings.appearance.sidebar_focus = true;
    let (_view, window) = launch(boot, cx);
    click(window, "add-project");
    assert!(window.debug_bounds("menu-label-Folder…").is_some());
}

#[muxy_ui::test]
fn the_finder_action_adds_the_chosen_folder_and_cancelling_adds_nothing(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let chosen = root.path().join("Chosen");
    std::fs::create_dir(&chosen).expect("folder");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    open_new_tab(cx);
    load_folders(cx);
    assert!(cx.debug_bounds("picker-footer-finder").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    let projects = view.read_with(cx, |model, _| model.state.projects().len());
    for answer in [None, Some(chosen.clone())] {
        open_add_project(cx);
        load_folders(cx);
        crate::views::project_picker::CHOSEN_FOLDER.set(answer);
        click(cx, "picker-footer-finder");
        assert!(view.read_with(cx, |model, _| model.overlay.is_none()));
        assert_eq!(
            crate::views::project_picker::ASKED_FOLDER.take(),
            Some(PathBuf::from(
                muxy_desktop_core::picker::path_service::standardize(
                    &root.path().to_string_lossy()
                )
            ))
        );
    }
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("chosen");
        assert_eq!(model.state.projects().len(), projects + 1);
        assert_eq!(current.directory, chosen);
        assert_eq!(current.tabs.len(), 1);
    });
}

#[muxy_ui::test]
fn the_command_palette_and_shortcuts_open_and_switch_each_picker(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    for (query, purpose) in [
        ("Open Project", Purpose::AddProject),
        ("New Tab in Project", Purpose::NewTab),
    ] {
        cx.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
        cx.simulate_input(query);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(picker_purpose(&view, cx), Some(purpose));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    open_add_project(cx);
    assert_eq!(picker_purpose(&view, cx), Some(Purpose::AddProject));
    open_new_tab(cx);
    assert_eq!(picker_purpose(&view, cx), Some(Purpose::NewTab));
    open_new_tab(cx);
    assert_eq!(picker_purpose(&view, cx), None);
    assert!(view.read_with(cx, |model, _| model.state.projects().is_empty()));
}

fn show_remote_folder_picker(
    view: &Entity<AppModel>,
    server: ServerId,
    purpose: Purpose,
    created: Arc<Mutex<Vec<String>>>,
    cx: &mut VisualTestContext,
) {
    use muxy_desktop_core::picker::path_service::{DirectoryItem, TypedPathState};
    use muxy_desktop_core::picker::remote::RemoteFolders;

    let folders = RemoteFolders::new(
        "buildbox".into(),
        "/home/dev",
        |_| Ok(vec![DirectoryItem::Directory("Workspace".into())]),
        |path, _| {
            Ok(match path {
                "/srv/Workspace" => TypedPathState::Directory,
                "/srv/notes.txt" => TypedPathState::NotDirectory,
                _ => TypedPathState::Missing,
            })
        },
        move |path, _| {
            created.lock().expect("created paths").push(path.to_owned());
            Ok(())
        },
    );

    show_folders(view, server, purpose, folders, cx);
}

fn show_folders(
    view: &Entity<AppModel>,
    server: ServerId,
    purpose: Purpose,
    folders: muxy_desktop_core::picker::remote::RemoteFolders,
    cx: &mut VisualTestContext,
) {
    use crate::views::project_picker::ProjectPicker;

    view.update(cx, |model, cx| {
        let picker = cx.new(|cx| {
            ProjectPicker::remote(
                purpose,
                folders,
                vec![],
                model.theme.clone(),
                model.metrics,
                cx,
            )
        });
        model.show_project_picker(server, picker, cx);
    });
    load_folders(cx);
}

#[muxy_ui::test]
fn remote_paths_use_server_checks_and_only_adding_can_create_projects(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let (boot, local_requests, remotes) = remote_boot(
        state_with_project(),
        vec![servers::entry(server, "buildbox")],
    );
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        servers::connect_remote(model, server, vec![], &[], cx);
    });
    let created = Arc::new(Mutex::new(Vec::new()));
    let show = |purpose, cx: &mut VisualTestContext| {
        show_remote_folder_picker(&view, server, purpose, created.clone(), cx);
    };
    show(Purpose::NewTab, cx);
    for key in ShortcutId::PopoverConfirm.definition().keys {
        for path in ["/srv/Missing", "/srv/notes.txt"] {
            replace_query(cx, path);
            load_folders(cx);
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert!(!cx.has_pending_prompt());
            assert!(created.lock().expect("created paths").is_empty());
            view.read_with(cx, |model, _| {
                assert_eq!(model.state.projects().len(), 1);
                assert!(model.state.home_project(server).is_none());
                assert!(matches!(model.overlay, Some(Overlay::Projects { .. })));
            });
        }
    }
    replace_query(cx, "/srv/Workspace");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let home = view.update(cx, |model, cx| {
        let current = model.state.current_project().expect("remote home");
        let home = model.state.home_project(server).expect("remote home").id;
        assert_eq!(current.id, home);
        assert_eq!(current.directory, std::path::Path::new("/home/dev"));
        assert_eq!(current.tabs.len(), 1);
        assert_eq!(model.state.projects().len(), 2);
        assert_eq!(first_project(&model.state).tabs, []);
        assert!(model.overlay.is_none());
        let pane = model.active_pane().expect("remote home pane");
        let mut saved = saved_state(model, cx);
        assert_eq!(
            saved
                .prepare_creation(pane, std::path::Path::new("/wrong"))
                .0,
            b"/srv/Workspace"
        );
        let operation = model.state.project_intents(server)[0].operation;
        model.receive_project_mutation(server, operation, Ok(2), cx);
        model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        home
    });
    assert!(remotes.borrow()[&server].try_iter().any(|(_, work)| matches!(work,
        Work::Attach { project, directory, session: None, .. } if project == home && directory == std::path::Path::new("/srv/Workspace")
    )));
    assert!(
        !local_requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Attach { .. }))
    );

    for path in ["/srv/Workspace", "/srv/Missing"] {
        show(Purpose::AddProject, cx);
        replace_query(cx, path);
        load_folders(cx);
        assert!(cx.debug_bounds("picker-footer-finder").is_none());
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        if path == "/srv/Missing" {
            assert!(cx.has_pending_prompt());
            assert!(created.lock().expect("created paths").is_empty());
            cx.simulate_prompt_answer("Cancel");
            cx.run_until_parked();
            assert!(created.lock().expect("created paths").is_empty());
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            cx.simulate_prompt_answer("Create & Add");
            cx.run_until_parked();
        }
        view.read_with(cx, |model, _| {
            let current = model.state.current_project().expect("remote project");
            assert_eq!(current.server_id, server);
            assert_eq!(current.directory, std::path::Path::new(path));
            assert_eq!(current.tabs.len(), 1);
            assert_eq!(model.state.project(home).expect("home").tabs.len(), 1);
            assert!(model.overlay.is_none());
        });
    }
    assert_eq!(*created.lock().expect("created paths"), ["/srv/Missing"]);
}

#[muxy_ui::test]
fn the_add_project_dropdown_is_available_without_saved_servers(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    click(cx, "add-project");
    assert!(cx.debug_bounds("menu-label-Folder…").is_some());
    assert!(cx.debug_bounds("menu-label-Remote").is_none());
    assert!(cx.debug_bounds("menu-shortcut-Folder…").is_some());
    view.read_with(cx, |model, cx| {
        assert_eq!(
            crate::views::menu::Command::AddProject(ServerId::local()).shortcut(model, cx),
            Some(crate::views::command_palette::chord_label(
                ShortcutId::AddProject.definition().keys[0]
            ))
        );
    });
}

#[muxy_ui::test]
fn add_project_offers_saved_projects_and_opens_a_tab_in_them(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("root");
    let saved = root.path().join("Needle Saved");
    let folder = root.path().join("Needle Unsaved");
    for path in [&saved, &folder] {
        std::fs::create_dir(path).expect("folder");
    }
    let mut state = state_with_project();
    let project = state
        .add_project(ServerId::local(), saved.clone())
        .expect("project");
    state.select_project(project_id(&state)).expect("select");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.path().into());
    let (view, cx) = launch(boot, cx);

    open_add_project(cx);
    cx.simulate_input("Needle");
    load_folders(cx);
    assert!(
        cx.debug_bounds(format!("picker-row-{project}").leak())
            .is_none()
    );
    assert!(
        cx.debug_bounds("picker-row-search-1").is_some(),
        "the saved folder is offered beside the new one"
    );
    assert!(cx.debug_bounds("picker-footer-confirm").is_some());
    assert!(cx.debug_bounds("picker-footer-secondary-confirm").is_none());
    secondary_confirm(cx);
    assert_eq!(picker_purpose(&view, cx), Some(Purpose::AddProject));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("saved project");
        assert!(model.overlay.is_none());
        assert_eq!(model.state.projects().len(), 2, "no duplicate project");
        assert_eq!(current.id, project);
        assert_eq!(current.tabs.len(), 1);
    });

    open_add_project(cx);
    cx.simulate_input("Needle Unsaved");
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("folder");
        assert!(model.overlay.is_none());
        assert_eq!(model.state.projects().len(), 3);
        assert_eq!(current.directory, folder);
        assert_eq!(current.tabs.len(), 1);
    });

    open_add_project(cx);
    cx.simulate_input(&format!("{}/", saved.display()));
    load_folders(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let current = model.state.current_project().expect("project");
        assert!(model.overlay.is_none());
        assert_eq!(model.state.projects().len(), 3);
        assert_eq!(current.id, project);
        assert_eq!(current.tabs.len(), 2);
    });
}

#[muxy_ui::test]
fn new_home_tab_recreates_deleted_home_and_reuses_existing_home(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert_eq!(model.state.projects(), []);
        assert!(model.state.current_project().is_none());

        model.new_home_tab(ServerId::local(), cx);
        let home = home_project(&model.state);
        let home_id = home.id;
        assert_eq!(home.name, "Home");
        assert_eq!(home.tabs.len(), 1);
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(
            model.state.current_project().map(|project| project.id),
            Some(home_id)
        );

        model.new_home_tab(ServerId::local(), cx);
        let home = home_project(&model.state);
        assert_eq!(home.id, home_id);
        assert_eq!(home.tabs.len(), 2);
        assert_eq!(model.state.projects().len(), 1);
    });
}

#[muxy_ui::test]
fn fresh_launch_opens_home_tab_and_reuses_existing_server_home(cx: &mut TestAppContext) {
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.fresh = true;
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        assert!(!model.fresh_launch);
        let home = home_project(&model.state);
        assert_eq!(home.name, "Home");
        assert_eq!(home.tabs.len(), 1);
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(model.state.current_project_id(), Some(home.id));
    });

    let (mut boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.fresh = true;
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        requests.try_iter().for_each(drop);
        let existing_home = ProjectId::new();
        let page = muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::from_u128(1),
            home_directory: local_home_directory(),
            revision: 1,
            projects: vec![muxy_protocol::ProjectDescriptor {
                id: existing_home,
                home: false,
                directory: local_home_directory(),
                name: "Home".into(),
                icon: None,
                logo: None,
                color: "#808080".into(),
                kind: None,
                parent_id: None,
                hidden: false,
            }],
            next: None,
        };
        model.receive_catalog(ServerId::local(), Ok(page), cx);
        assert!(!model.fresh_launch);
        assert_eq!(model.state.projects().len(), 1);
        let home = home_project(&model.state);
        assert_eq!(home.id, existing_home);
        assert_eq!(home.tabs.len(), 1);
        assert_eq!(model.state.current_project_id(), Some(existing_home));
        assert!(!requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::MutateProject(intent)
                if matches!(intent.mutation, muxy_protocol::ProjectMutation::Create(_))
        )));
    });
}

#[muxy_ui::test]
fn a_new_tab_starts_its_shell_before_its_first_layout(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let first = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(first, SessionId::new(7))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        attach_panes(model, &[first], cx);
    });
    cx.run_until_parked();
    let area = view.read_with(cx, |model, cx| {
        model
            .terminal(&first)
            .expect("terminal")
            .view
            .read(cx)
            .viewport()
            .expect("laid out")
    });
    drain_work(&requests);
    view.update(cx, |model, cx| {
        model.new_tab(cx);
        model.finish_saves(cx);
        let opened = model.state.window().active_pane.expect("new pane");
        let attached: Vec<_> = drain_work(&requests)
            .into_iter()
            .filter_map(|work| match work {
                Work::Attach {
                    pane,
                    session: None,
                    size,
                    ..
                } => Some((pane, size)),
                _ => None,
            })
            .collect();
        assert_eq!(attached, [(opened, area)]);
    });
}

fn folders_client() -> muxy_client::Client {
    use muxy_protocol::wire::{Decoder, Encoder};
    use muxy_protocol::{
        CONTROL, ErrorCode, ErrorReply, Message, ReplyBody, RequestBody, ServerInfo, ServerPath,
    };

    let (client, server) = muxy_protocol::transport::socket_pair().expect("socket pair");
    std::thread::spawn(move || {
        let mut decoder = Decoder::new(server.try_clone().expect("clone"));
        let mut encoder = Encoder::new(server);
        decoder.next().expect("hello");
        let mut reply = Message::HelloReply {
            versions: muxy_protocol::SUPPORTED.to_vec(),
            server: ServerInfo::current(),
            features: Vec::new(),
        };
        while encoder.send(CONTROL, &reply).is_ok() {
            let Ok((_, Message::Request { id, body })) = decoder.next() else {
                return;
            };
            let body = match body {
                RequestBody::ListFolders(_) => {
                    ReplyBody::Folders(vec![ServerPath::from("Workspace")])
                }
                _ => ReplyBody::Error(ErrorReply {
                    code: ErrorCode::Unsupported,
                    message: "only lists folders".into(),
                }),
            };
            reply = Message::Reply { id, body };
        }
    });
    muxy_client::Client::from_stream(Box::new(client)).expect("client")
}

#[muxy_ui::test]
fn failed_server_folders_are_tried_again_over_the_current_connection(cx: &mut TestAppContext) {
    use muxy_desktop_core::picker::path_service::TypedPathState;
    use muxy_desktop_core::picker::remote::RemoteFolders;

    let server = ServerId::new();
    let (boot, _requests, remotes) = remote_boot(
        state_with_project(),
        vec![servers::entry(server, "buildbox")],
    );
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        servers::connect_remote(model, server, vec![], &[], cx);
    });
    let connection = remotes.borrow()[&server]
        .try_iter()
        .find_map(|(_, work)| match work {
            Work::ExtensionConnection(sender) => Some(sender),
            _ => None,
        })
        .expect("a connection request");
    let lost = RemoteFolders::new(
        "buildbox".into(),
        "/home/dev",
        |_| Err("Muxy lost its connection to the server.".into()),
        |_, _| Ok(TypedPathState::Missing),
        |_, _| Ok(()),
    );
    show_folders(&view, server, Purpose::AddProject, lost, cx);
    assert!(cx.debug_bounds("picker-footer-retry").is_some());
    connection
        .try_send(Ok(folders_client()))
        .expect("the new connection");
    cx.run_until_parked();

    cx.simulate_keystrokes("shift-tab enter");
    load_folders(cx);
    assert!(cx.debug_bounds("picker-footer-retry").is_none());
    assert!(cx.debug_bounds("picker-row-path-1").is_some());
}

#[muxy_ui::test]
fn a_long_server_folder_error_is_shown_whole_and_the_typed_path_can_still_be_added(
    cx: &mut TestAppContext,
) {
    use muxy_desktop_core::picker::path_service::TypedPathState;
    use muxy_desktop_core::picker::remote::RemoteFolders;

    let server = ServerId::new();
    let (boot, _requests, _remotes) = remote_boot(
        state_with_project(),
        vec![servers::entry(server, "buildbox")],
    );
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        servers::connect_remote(model, server, vec![], &[], cx);
    });
    let locked = RemoteFolders::new(
        "buildbox".into(),
        "/home/dev",
        |_| Err("You do not have permission to read this folder. ".repeat(8)),
        |_, _| Ok(TypedPathState::Directory),
        |_, _| Ok(()),
    );
    show_folders(&view, server, Purpose::AddProject, locked, cx);
    replace_query(cx, "/srv/Locked/");
    load_folders(cx);
    let parent = cx.debug_bounds("picker-row-path-0").expect("parent row");
    let error = cx.debug_bounds("picker-status").expect("folder error");
    assert!(error.size.height > parent.size.height * 2.);
    assert!(error.top() >= parent.bottom());

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.state.projects().iter().any(|project| {
            project.server_id == server && project.directory == std::path::Path::new("/srv/Locked")
        }));
    });
}
