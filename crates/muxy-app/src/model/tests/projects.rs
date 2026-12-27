use super::*;
use crate::model::project_icons;
use muxy_protocol::ErrorCode;

#[muxy_ui::test]
fn logo_picker_uses_the_target_project_directory_and_cancel_keeps_its_logo(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, _, _) = two_projects();
    let logo = include_bytes!("../../../../muxy-protocol/tests/fixtures/project-logo.png");
    state
        .set_project_logo(first, Some(logo.as_slice().into()))
        .expect("logo");
    let projects = state.projects().to_vec();
    let directory = state
        .project(first)
        .expect("target project")
        .directory
        .clone();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert_eq!(model.state.current_project_id(), Some(second));
        model.choose_project_logo_with(
            first,
            |start, _| {
                assert_eq!(start, Some(directory.as_path()));
                std::future::ready(Ok(None))
            },
            cx,
        );
        assert!(model.project_logo_task.is_some());
    });
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.projects(), projects);
        assert_eq!(model.state.current_project_id(), Some(second));
        assert!(model.overlay.is_none());
        assert!(model.error.is_none());
    });
}

#[muxy_ui::test]
fn rejected_project_intent_advances_fifo_but_storage_failure_preserves_it(cx: &mut TestAppContext) {
    let (state, _, _, _, _) = two_projects();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let pending = model.state.project_intents(ServerId::local()).to_vec();
        let error = |code| {
            muxy_client::ClientError::Server(muxy_protocol::ErrorReply {
                code,
                message: "rejected".into(),
            })
        };
        model.receive_project_mutation(
            ServerId::local(),
            pending[0].operation,
            Err(error(ErrorCode::PersistenceFailed)),
            cx,
        );
        assert_eq!(model.state.project_intents(ServerId::local()), pending);
        requests.try_iter().for_each(drop);
        model.receive_project_mutation(
            ServerId::local(),
            pending[0].operation,
            Err(error(ErrorCode::BadPath)),
            cx,
        );
        assert_eq!(
            model.state.project_intents(ServerId::local()),
            &pending[1..]
        );
        assert_eq!(
            store::load(&model.path)
                .expect("saved state")
                .project_intents(ServerId::local()),
            &pending[1..]
        );
        assert!(
            requests.try_iter().any(
                |(_, work)| matches!(work, Work::MutateProject(intent) if intent == pending[1])
            )
        );
        assert!(model.error.is_some());
    });
}

#[muxy_ui::test]
fn rejected_remote_restoration_keeps_recovery_until_a_retry_is_accepted(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let project = ProjectId::new();
    let (boot, _requests, _remotes) = remote_boot(
        AppState::bootstrap().expect("state"),
        vec![servers::entry(server, "box")],
    );
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        servers::connect_remote(model, server, vec![], &[(project, "api")], cx);
        model
            .state
            .rename_project(project, "Custom name")
            .expect("name");
        model
            .state
            .set_project_icon(project, Some("sf:star".into()))
            .expect("icon");
        model
            .state
            .set_project_logo(
                project,
                Some(
                    include_bytes!("../../../../muxy-protocol/tests/fixtures/project-logo.png")
                        .as_slice()
                        .into(),
                ),
            )
            .expect("logo");
        model
            .state
            .set_project_color(project, "#3e63dd".parse().expect("color"))
            .expect("color");
        model.remove_project_confirmed(project, cx);
        while let Some(intent) = model.state.project_intents(server).first().cloned() {
            model.receive_project_mutation(server, intent.operation, Ok(2), cx);
        }
        let mut page = servers::page(2, &[]);
        page.revision = 2;
        model.receive_catalog(server, Ok(page.clone()), cx);
        let removed = model.state.removed_projects().to_vec();
        assert_eq!(removed.len(), 1);

        model.restore_removed_project(0, cx);
        let restored = model.state.current_project_id().expect("restored");
        let operation = model.state.project_intents(server)[0].operation;
        model.receive_project_mutation(
            server,
            operation,
            Err(muxy_client::ClientError::Server(
                muxy_protocol::ErrorReply {
                    code: ErrorCode::BadPath,
                    message: "project folder does not exist".into(),
                },
            )),
            cx,
        );
        model.receive_catalog(server, Ok(page), cx);
        assert!(model.state.project(restored).is_none());
        assert_eq!(model.state.removed_projects(), removed);
        model.state = store::load(&model.path).expect("saved recovery");
        assert_eq!(model.state.removed_projects(), removed);

        model.restore_removed_project(0, cx);
        let restored = model.state.current_project().expect("restored");
        assert_eq!(restored.name, removed[0].name);
        assert_eq!(restored.icon, removed[0].icon);
        assert_eq!(restored.logo, removed[0].logo);
        assert_eq!(restored.color, removed[0].color);
        assert_eq!(restored.tabs.len(), 1);
        assert_eq!(model.state.removed_projects(), removed);
        let operation = model.state.project_intents(server)[0].operation;
        model.receive_project_mutation(server, operation, Ok(3), cx);
        assert_eq!(model.state.removed_projects(), []);
        assert_eq!(
            store::load(&model.path)
                .expect("saved restoration")
                .removed_projects(),
            []
        );
    });
}

#[muxy_ui::test]
fn one_x_projects_join_the_running_app_and_keep_what_is_there(cx: &mut TestAppContext) {
    let legacy = tempfile::tempdir().expect("1.x folder");
    let first = tempfile::tempdir().expect("first folder");
    let second = tempfile::tempdir().expect("second folder");
    let ids = [
        "01000000-0000-0000-0000-000000000001",
        "01000000-0000-0000-0000-000000000002",
    ];
    std::fs::write(
        legacy.path().join("projects.json"),
        serde_json::json!([
            {"id":ids[0],"name":"First","path":first.path(),"sortOrder":0,"pullRequestPrompt":"From 1.x"},
            {"id":ids[1],"name":"Second","path":second.path(),"sortOrder":1}
        ])
        .to_string(),
    )
    .expect("projects");
    std::fs::write(
        legacy.path().join("project-groups.json"),
        serde_json::json!([{"id":"02000000-0000-0000-0000-000000000001","name":"Work","sortOrder":0,"projectIDs":ids,"type":"local"}])
            .to_string(),
    )
    .expect("workspaces");
    let mut state = AppState::bootstrap().expect("state");
    let hand_added = state
        .add_project(ServerId::local(), first.path().into())
        .expect("project");
    state
        .rename_project(hand_added, "Hand added")
        .expect("rename");
    state.open_terminal_tab(hand_added).expect("tab");
    let tabs = state.project(hand_added).expect("project").tabs.clone();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        requests.try_iter().for_each(drop);
        let import = crate::backup::projects_from(legacy.path()).expect("1.x projects");
        assert_eq!(model.import_legacy_projects(&import, cx), Ok((1, 1)));

        let second: ProjectId = ids[1].parse().expect("ID");
        let kept = model.state.project(hand_added).expect("hand-added project");
        assert_eq!((kept.name.as_str(), &kept.tabs), ("Hand added", &tabs));
        assert!(model.state.project(ids[0].parse().expect("ID")).is_none());
        assert_eq!(
            model.state.workspaces()[0].projects,
            [hand_added, second].into()
        );
        assert_eq!(
            model.settings.ai.project_pr_prompts[&hand_added.to_string()],
            "From 1.x"
        );
        assert!(
            store::load(&model.path)
                .expect("saved state")
                .project(second)
                .is_some()
        );
        assert!(requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::MutateProject(intent)
                if matches!(&intent.mutation, muxy_protocol::ProjectMutation::Create(project) if project.id == second)
        )));
    });
}

pub(super) fn two_projects() -> (AppState, ProjectId, ProjectId, PaneId, PaneId) {
    let mut state = AppState::bootstrap().expect("state");
    let first = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("first project");
    state.open_terminal_tab(first).expect("first tab");
    let first_pane = state.current_project().expect("first").tabs[0].panes[0].id;
    let second = state
        .add_project(ServerId::local(), std::env::current_dir().expect("cwd"))
        .expect("second project");
    state.open_terminal_tab(second).expect("second tab");
    let second_pane = state.current_project().expect("second").tabs[0].panes[0].id;
    (state, first, second, first_pane, second_pane)
}

#[muxy_ui::test]
fn switching_projects_detaches_and_reattaches_in_the_owning_directory(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    let first_session = SessionId::new(41).expect("session");
    let second_session = SessionId::new(42).expect("session");
    state
        .set_pane_session(first_pane, Some(first_session))
        .expect("session");
    state
        .set_pane_session(second_pane, Some(second_session))
        .expect("session");
    state.select_project(first).expect("select");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.receive((ServerId::local(), 1, Update::Connected([first_session, second_session].map(|id| SessionInfo { project: ProjectId::from_u128(1),  id, directory: muxy_protocol::ServerPath(b"/tmp".to_vec()) }).to_vec())), cx);
        acknowledge_catalog(model, cx);
        attach(model, first_pane, attachment(), cx);
        requests.try_iter().for_each(drop);
        model.select_project(second, cx);
        model.start_attach(second_pane, Size { cols: 80, rows: 24 }, cx);
        let work: Vec<_> = drain_work(&requests);
        assert!(work.iter().any(|work| matches!(work, Work::Detach(_))));
        assert!(work.iter().any(|work| matches!(work, Work::Attach { pane, session: Some(session), directory, .. } if *pane == second_pane && *session == second_session && *directory == std::env::current_dir().expect("cwd"))));
        assert_eq!(model.grids.len(), 1);
        assert!(model.grids.contains_key(&second_pane));
        assert!(model.hidden_screen(first_pane).is_some());
        model.navigate(false, cx);
        assert_eq!(model.state.current_project_id(), Some(first));
        model.navigate(true, cx);
        assert_eq!(model.state.current_project_id(), Some(second));
        model.select_project(first, cx);
        model.start_attach(first_pane, Size { cols: 80, rows: 24 }, cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::Attach { pane, session: Some(session), .. } if pane == first_pane && session == first_session)));
        assert_eq!(model.state.projects().len(), 2);
    });
}

#[muxy_ui::test]
fn hidden_restore_creates_in_each_project_and_removal_discards_late_creations(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    let home = state.ensure_home_project(ServerId::local()).expect("home");
    state.select_project(home).expect("home");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.finish_saves(cx);
        let work: Vec<_> = drain_work(&requests);
        for (id, pane) in [(first, first_pane), (second, second_pane)] {
            let expected = &model.state.project(id).expect("project").directory;
            assert!(work.iter().any(|work| matches!(work, Work::Attach { pane: target, directory, .. } if *target == pane && directory == expected)));
        }
        model.remove_project_confirmed(first, cx);
        let session = SessionId::new(51).expect("session");
        model.receive((ServerId::local(), 1, Update::Attached { pane: first_pane, session, attachment: attachment(), created: true }), cx);
        assert!(model.state.project(first).is_none());
        assert_eq!(model.state.pending_discards(ServerId::local()), [session]);
        model.finish_saves(cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session)));
        assert_eq!(model.state.project(second).expect("second").tabs.len(), 1);
        assert!(model.grids.is_empty());
    });
}

#[muxy_ui::test]
fn tab_close_confirmation_keeps_its_target_after_project_switch(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, _) = two_projects();
    let session = SessionId::new(61).expect("session");
    state
        .set_pane_session(first_pane, Some(session))
        .expect("session");
    state.select_project(first).expect("first");
    let tab = state.current_project().expect("first").tabs[0].id;
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.close_tab(tab, cx);
        model.select_project(second, cx);
        let check = model.pending_close.expect("close check");
        model.receive_close_checked(check, session, Ok(None), cx);
        assert_eq!(model.state.project(first).expect("first").tabs, []);
        assert_eq!(model.state.project(second).expect("second").tabs.len(), 1);
        assert_eq!(model.state.current_project_id(), Some(second));
        assert!(
            requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
        );
    });
}

#[muxy_ui::test]
fn deleting_home_manually_leaves_no_projects(cx: &mut TestAppContext) {
    let state = state_with_home();
    let home = home_project(&state).id;
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.confirm_remove_project(home, cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Remove Project");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.projects(), []);
        assert!(model.state.current_project().is_none());
        assert!(model.state.home_project(ServerId::local()).is_none());
        assert!(model.error.is_none());
    });
}

#[muxy_ui::test]
fn project_removal_requires_confirmation_and_persists_offline_cleanup(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, _) = two_projects();
    let session = SessionId::new(71).expect("session");
    state
        .set_pane_session(first_pane, Some(session))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.confirm_remove_project(first, cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| model.state.project(first).is_some()));
    view.update(cx, |model, cx| model.confirm_remove_project(first, cx));
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove Project");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.state.project(first).is_none());
        assert_eq!(model.state.current_project_id(), Some(second));
        assert_eq!(model.state.pending_discards(ServerId::local()), [session]);
        let saved = store::load(&model.path).expect("load");
        assert!(saved.project(first).is_none());
        assert_eq!(saved.pending_discards(ServerId::local()), [session]);
    });
    assert!(
        !requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Discard(_, _)))
    );
    view.update(cx, |model, cx| {
        connect_local(model, cx);
    });
    assert!(
        requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
    );
}

#[muxy_ui::test]
fn missing_folder_hides_its_terminal_until_refresh_finds_it_again(cx: &mut TestAppContext) {
    let directory = std::env::temp_dir().join(format!("muxy-project-status-{}", ProjectId::new()));
    std::fs::create_dir(&directory).expect("mkdir");
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), directory.clone())
        .expect("project");
    state.open_terminal_tab(project).expect("tab");
    let (boot, _) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    std::fs::remove_dir(&directory).expect("remove fixture");
    view.update(cx, |model, cx| {
        model.refresh_project_statuses(cx);
        assert!(model.active_pane().is_none());
        assert!(model.grids.is_empty());
        assert_eq!(
            model.state.current_project().expect("project").tabs.len(),
            1
        );
        model.new_tab(cx);
        assert_eq!(
            model.state.current_project().expect("project").tabs.len(),
            1
        );
    });
    std::fs::create_dir(&directory).expect("restore fixture");
    view.update(cx, |model, cx| {
        model.refresh_project_statuses(cx);
        assert!(model.active_pane().is_some());
        assert_eq!(model.grids.len(), 1);
    });
    std::fs::remove_dir(&directory).expect("cleanup");
}

#[muxy_ui::test]
fn end_all_includes_hidden_projects_and_keeps_empty_project_records(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    let first_session = SessionId::new(81).expect("session");
    let second_session = SessionId::new(82).expect("session");
    state
        .set_pane_session(first_pane, Some(first_session))
        .expect("session");
    state
        .set_pane_session(second_pane, Some(second_session))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.end_all_sessions(cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::EndAll(sessions) if sessions == [first_session, second_session])));
        model.finish_end_all(Ok(()), cx);
        assert_eq!(model.state.project(first).expect("first").tabs, []);
        assert_eq!(model.state.project(second).expect("second").tabs, []);
    });
}

#[muxy_ui::test]
fn removal_save_failure_keeps_projects_and_never_discards(cx: &mut TestAppContext) {
    let (mut state, first, _, first_pane, _) = two_projects();
    state
        .set_pane_session(first_pane, Some(SessionId::new(91).expect("session")))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let temporary = PathBuf::from(format!("{}.tmp", model.path.display()));
        std::fs::create_dir(&temporary).expect("block save");
        let previous = model.state.clone();
        model.remove_project_confirmed(first, cx);
        assert_eq!(model.state, previous);
        assert!(model.error.is_some());
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(_, _)))
        );
        std::fs::remove_dir(temporary).expect("cleanup");
    });
}

#[muxy_ui::test]
fn command_o_opens_the_picker_and_existing_paths_select_the_project(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("muxy-open-project-{}", ProjectId::new()));
    std::fs::create_dir_all(root.join("Alpha")).expect("mkdir");
    let mut state = state_with_project();
    let project = state
        .add_project(ServerId::local(), root.join("Alpha"))
        .expect("project");
    state.select_project(project_id(&state)).expect("select");
    let (mut boot, requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.clone());
    let (view, cx) = launch(boot, cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-o"
    } else {
        "ctrl-shift-o"
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| matches!(
        model.overlay,
        Some(Overlay::Projects { .. })
    )));
    cx.simulate_input(&root.join("Alpha").to_string_lossy());
    cx.executor().advance_clock(Duration::from_millis(125));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), Some(project));
        assert_eq!(model.state.projects().len(), 2);
        assert!(model.overlay.is_none());
    });
    assert!(
        !requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Attach { .. }))
    );
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[cfg(unix)]
#[muxy_ui::test]
fn command_o_on_another_spelling_of_a_saved_folder_opens_a_tab_there(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("muxy-open-project-{}", ProjectId::new()));
    std::fs::create_dir_all(root.join("Alpha")).expect("mkdir");
    std::os::unix::fs::symlink(root.join("Alpha"), root.join("Linked")).expect("symlink");
    let mut state = state_with_project();
    let project = state
        .add_project(ServerId::local(), root.join("Linked"))
        .expect("project");
    state.select_project(project_id(&state)).expect("select");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.projects.search_root = Some(root.clone());
    let (view, cx) = launch(boot, cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-o"
    } else {
        "ctrl-shift-o"
    });
    cx.run_until_parked();
    cx.simulate_input(&root.join("Alpha").to_string_lossy());
    cx.executor().advance_clock(Duration::from_millis(125));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.projects().len(), 2, "no duplicate project");
        assert_eq!(model.state.current_project_id(), Some(project));
        assert_eq!(model.state.current_project().expect("alpha").tabs.len(), 1);
    });
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[muxy_ui::test]
fn opened_folders_get_a_terminal_in_their_project_or_a_new_one(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("muxy-cli-folder-{}", ProjectId::new()));
    std::fs::create_dir_all(root.join("Alpha")).expect("mkdir");
    std::fs::create_dir_all(root.join("Beta Gamma")).expect("mkdir");
    std::fs::write(root.join("notes.txt"), "").expect("file");
    let mut state = state_with_project();
    let alpha = state
        .add_project(ServerId::local(), root.join("Alpha"))
        .expect("project");
    state.select_project(project_id(&state)).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (folders, opened) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |_, cx| AppModel::open_urls_from(opened, cx));
    let url = |name: &str| {
        reqwest::Url::from_directory_path(root.join(name))
            .expect("url")
            .to_string()
    };
    folders.try_send(vec![url("Alpha")]).expect("send");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert_eq!(
            model.state.current_project_id(),
            Some(project_id(&model.state))
        );
        acknowledge_catalog(model, cx);
        assert_eq!(model.state.current_project_id(), Some(alpha));
        assert_eq!(model.state.projects().len(), 2);
        assert_eq!(model.state.current_project().expect("alpha").tabs.len(), 1);
    });
    folders
        .try_send(vec![
            reqwest::Url::from_file_path(root.join("notes.txt"))
                .expect("url")
                .to_string(),
            url("Missing"),
            "https://example.com/".into(),
            url("Beta Gamma"),
        ])
        .expect("send");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.state.current_project().expect("beta").directory,
            root.join("Beta Gamma")
        );
        assert_eq!(model.state.projects().len(), 3);
        assert_eq!(model.state.current_project().expect("beta").tabs.len(), 1);
        assert!(model.error.is_none());
    });
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("Alpha"), root.join("Alias")).expect("symlink");
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(root.join("Alpha"), root.join("Alias")).expect("symlink");
    for name in ["Alias", "Beta Gamma"] {
        folders.try_send(vec![url(name)]).expect("send");
        cx.run_until_parked();
    }
    folders.try_send(vec![url("Alias")]).expect("send");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), Some(alpha));
        assert_eq!(model.state.projects().len(), 3);
        assert_eq!(model.state.current_project().expect("alpha").tabs.len(), 3);
    });
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[cfg(unix)]
#[muxy_ui::test]
fn a_project_whose_folder_name_is_not_text_opens_like_any_other(cx: &mut TestAppContext) {
    use std::os::unix::ffi::OsStringExt;
    let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/srv/caf\xe9 \xff".to_vec()));
    let mut state = AppState::bootstrap().expect("state");
    let server = ServerId::new();
    state
        .apply_catalog(server, &servers::page(2, &[]))
        .expect("remote catalog");
    let project = state.add_project(server, odd.clone()).expect("project");
    let (boot, _requests, _remotes) = remote_boot(state, vec![servers::entry(server, "box")]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.select_project(project, cx);
        model.sync_extension_events(cx);
        assert_eq!(model.state.current_project().expect("odd").directory, odd);
    });
}

fn pending_paths(model: &AppModel) -> Vec<PathBuf> {
    let folders = model.pending_folders.iter();
    folders.map(|folder| folder.path.clone()).collect()
}

fn service(folders: &[&std::path::Path], own_window: bool) -> muxy_ui::services::Request {
    muxy_ui::services::Request {
        folders: folders.iter().map(|folder| folder.to_path_buf()).collect(),
        own_window,
    }
}

#[muxy_ui::test]
fn services_open_every_folder_once_in_a_tab_or_a_window_of_its_own(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("temporary folder");
    let [alpha, beta, gamma, alias] =
        ["Alpha", "Beta", "Gamma", "Alias"].map(|name| root.path().join(name));
    for folder in [&alpha, &beta, &gamma] {
        std::fs::create_dir(folder).expect("mkdir");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&alpha, &alias).expect("symlink");
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&alpha, &alias).expect("symlink");
    let mut state = state_with_project();
    let existing = state
        .add_project(ServerId::local(), alpha.clone())
        .expect("project");
    state.select_project(project_id(&state)).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (services, requests) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |_, cx| AppModel::open_services_from(requests, cx));
    services
        .try_send(service(&[&alpha, &beta], false))
        .expect("send");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert_eq!(pending_paths(model), [alpha.clone(), beta.clone()]);
        acknowledge_catalog(model, cx);
        assert_eq!(model.state.projects().len(), 3);
        assert_eq!(model.state.project(existing).expect("alpha").tabs.len(), 1);
        let current = model.state.current_project().expect("beta");
        assert_eq!((&current.directory, current.tabs.len()), (&beta, 1));
        assert_eq!(model.state.tab_windows().count(), 0);
    });
    services
        .try_send(service(&[&alias, &gamma], true))
        .expect("send");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.projects().len(), 4);
        let windows: Vec<_> = model
            .state
            .tab_windows()
            .map(|(project, tab, window)| (project.directory.clone(), tab.id, window.id))
            .collect();
        assert_eq!(
            windows
                .iter()
                .map(|(folder, ..)| folder)
                .collect::<Vec<_>>(),
            [&alpha, &gamma]
        );
        let alpha_tabs = &model.state.project(existing).expect("alpha").tabs;
        assert_eq!(alpha_tabs.len(), 2);
        assert!(!alpha_tabs[0].detached(), "the open tab stays where it was");
        assert!(
            windows
                .iter()
                .all(|(.., window)| model.tab_windows.handle(*window).is_some())
        );
    });
}

#[muxy_ui::test]
fn a_service_folder_that_cannot_be_opened_shows_why_and_adds_nothing(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("temporary folder");
    let file = root.path().join("notes.txt");
    std::fs::write(&file, "").expect("file");
    let gone = root.path().join("Gone");
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut folders = vec![file, gone.clone()];
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = root.path().join("Locked");
        std::fs::create_dir(&locked).expect("mkdir");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("lock");
        folders.push(locked);
    }
    let mut state = state_with_project();
    state
        .add_project(ServerId::local(), gone.parent().expect("parent").into())
        .expect("project");
    let (boot, _requests) = stub_boot(state);
    let (services, requests) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        AppModel::open_services_from(requests, cx);
        acknowledge_catalog(model, cx);
    });
    for folder in folders {
        services.try_send(service(&[&folder], true)).expect("send");
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            let error = model.error.clone().unwrap_or_default();
            assert!(
                error.contains(&folder.display().to_string()),
                "{folder:?}: {error}"
            );
            assert_eq!(model.state.projects().len(), 2);
            assert_eq!(model.state.tab_windows().count(), 0);
        });
        view.update(cx, |model, _| {
            model.dismiss_banner(banners::BannerKind::Error);
            assert_eq!(model.visible_error(), None);
        });
        services.try_send(service(&[&folder], true)).expect("send");
        cx.run_until_parked();
        view.read_with(cx, |model, _| assert!(model.visible_error().is_some()));
    }
}

#[muxy_ui::test]
fn a_service_folder_that_gets_no_window_brings_the_main_window_forward(cx: &mut TestAppContext) {
    let (state, places) = sidebar_filter::places();
    let folder = state
        .project(places.docs)
        .expect("worktree")
        .directory
        .clone();
    std::fs::remove_file(folder.join(".git")).expect("marker");
    let (boot, _requests) = stub_boot(state);
    let (services, requests) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        AppModel::open_services_from(requests, cx);
        acknowledge_catalog(model, cx);
    });
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(!cx.update(|window, _| window.is_window_active()));
    services.try_send(service(&[&folder], true)).expect("send");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.tab_windows().count(), 0);
        assert!(model.visible_error().is_some());
    });
    assert!(cx.update(|window, _| window.is_window_active()));
}

#[muxy_ui::test]
fn a_service_tab_starts_in_its_folder_rather_than_where_the_last_pane_is(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let folder = std::env::temp_dir().join(format!("muxy-service-{}", ProjectId::new()));
    std::fs::create_dir_all(&folder).expect("mkdir");
    let project = state
        .add_project(ServerId::local(), folder.clone())
        .expect("project");
    state.open_terminal_tab(project).expect("tab");
    let original = state.current_project().expect("project").tabs[0].panes[0].id;
    state
        .set_pane_session(original, SessionId::new(100))
        .expect("session");
    let (mut boot, requests) = stub_boot(state);
    boot.settings.panes.new_pane_directory = muxy_app_core::settings::NewPaneDirectory::Current;
    let (services, opened) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        let mut data = attachment();
        data.directory = muxy_protocol::ServerPath::from(std::env::temp_dir().as_path());
        attach(model, original, data, cx);
        AppModel::open_services_from(opened, cx);
    });
    requests.try_iter().for_each(drop);
    services.try_send(service(&[&folder], false)).expect("send");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.finish_saves(cx);
        let new = model.active_pane().expect("new tab");
        assert_ne!(new, original);
        let directory = requests.try_iter().find_map(|(_, work)| match work {
            Work::Attach {
                pane,
                directory,
                session: None,
                ..
            } if pane == new => Some(directory),
            _ => None,
        });
        assert_eq!(directory, Some(folder.clone()));
    });
    std::fs::remove_dir_all(folder).expect("cleanup");
}

#[muxy_ui::test]
fn folders_opened_at_launch_find_projects_added_while_the_app_was_closed(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("muxy-cli-launch-{}", ProjectId::new()));
    std::fs::create_dir_all(root.join("Shared")).expect("mkdir");
    let mut elsewhere = AppState::bootstrap().expect("state");
    let shared = elsewhere
        .add_project(ServerId::local(), root.join("Shared"))
        .expect("project");
    let added_elsewhere = elsewhere.project(shared).expect("project").descriptor();
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (folders, opened) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |_, cx| AppModel::open_urls_from(opened, cx));
    folders
        .try_send(vec![
            reqwest::Url::from_directory_path(root.join("Shared"))
                .expect("url")
                .to_string(),
        ])
        .expect("send");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert_eq!(model.state.projects(), []);
        let mut projects: Vec<_> = model
            .state
            .projects()
            .iter()
            .map(muxy_app_core::Project::descriptor)
            .collect();
        projects.push(added_elsewhere);
        let page = muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::from_u128(1),
            home_directory: local_home_directory(),
            revision: model.state.catalog_revision(ServerId::local()) + 1,
            projects,
            next: None,
        };
        model.receive_catalog(ServerId::local(), Ok(page), cx);
        assert_eq!(model.state.current_project_id(), Some(shared));
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(model.state.project_intents(ServerId::local()), []);
    });
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[muxy_ui::test]
fn folders_arriving_after_connection_failure_open_with_saved_projects(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("temporary folder");
    let existing = root.path().join("Existing");
    let new = root.path().join("New");
    for folder in [&existing, &new] {
        std::fs::create_dir(folder).expect("mkdir");
    }
    let mut state = state_with_project();
    state
        .add_project(ServerId::local(), existing.clone())
        .expect("saved project");
    state.select_project(project_id(&state)).expect("select");
    let (boot, requests) = stub_boot(state);
    let (folders, opened) = async_channel::unbounded();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        AppModel::open_urls_from(opened, cx);
        let generation = model.servers.local.generation;
        model.receive(
            local(generation, Update::ConnectFailed("offline".into(), None)),
            cx,
        );
        assert!(!model.servers.local.catalog.identified);
    });
    requests.try_iter().for_each(drop);
    let url = |folder: &PathBuf| -> String {
        reqwest::Url::from_directory_path(folder)
            .expect("file URL")
            .into()
    };
    folders.try_send(vec![url(&existing)]).expect("send");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.state.current_project().expect("existing").directory,
            existing
        );
        assert_eq!(
            model.state.current_project().expect("existing").tabs.len(),
            1
        );
        assert_eq!(model.pending_folders, []);
    });
    assert!(
        requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Connect))
    );
    folders.try_send(vec![url(&new)]).expect("send");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert_eq!(
            model.state.current_project().expect("existing").directory,
            existing
        );
        assert_eq!(pending_paths(model), std::slice::from_ref(&new));
        let generation = model.servers.local.generation;
        model.receive(
            local(generation, Update::ConnectFailed("offline".into(), None)),
            cx,
        );
        assert_eq!(model.state.current_project().expect("new").directory, new);
        assert_eq!(model.state.current_project().expect("new").tabs.len(), 1);
        assert_eq!(model.pending_folders, []);
        assert_eq!(model.state.projects().len(), 3);
    });
}

#[muxy_ui::test]
fn creating_a_project_folder_requires_the_explicit_create_confirmation(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("muxy-create-project-{}", ProjectId::new()));
    std::fs::create_dir_all(&root).expect("root");
    let (mut boot, _) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.clone());
    let (view, cx) = launch(boot, cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-o"
    } else {
        "ctrl-shift-o"
    });
    cx.simulate_input(&root.join("New").to_string_lossy());
    cx.executor().advance_clock(Duration::from_millis(125));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    assert!(!root.join("New").exists());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(!root.join("New").exists());
    assert!(view.read_with(cx, |model, _| model.state.projects().is_empty()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_prompt_answer("Create & Add");
    cx.run_until_parked();
    assert!(root.join("New").is_dir());
    view.read_with(cx, |model, _| {
        let project = model.state.current_project().expect("new project");
        assert_eq!(project.directory, root.join("New"));
        assert_eq!(project.tabs.len(), 1);
        assert!(model.active_pane().is_some());
        assert_eq!(store::load(&model.path).expect("saved state"), model.state);
        assert!(model.overlay.is_none());
    });
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[muxy_ui::test]
fn add_project_restores_a_recently_removed_project_with_a_terminal(cx: &mut TestAppContext) {
    let (mut state, first, _, _, _) = two_projects();
    state.rename_project(first, "Removed").expect("rename");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_expanded = true;
    let (view, cx) = launch(boot, cx);
    click(cx, "add-project");
    assert!(cx.debug_bounds("menu-label-Folder…").is_some());
    assert!(cx.debug_bounds("menu-label-Recently Removed").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    view.update(cx, |model, cx| model.remove_project_confirmed(first, cx));
    cx.run_until_parked();
    click(cx, "add-project");
    click(cx, "menu-label-Recently Removed");
    click(cx, "menu-label-Removed");
    view.read_with(cx, |model, _| {
        let project = model.state.current_project().expect("restored");
        assert_eq!(project.name, "Removed");
        assert_eq!(project.directory, crate::test_support::project_directory());
        assert_eq!(project.tabs.len(), 1);
        assert_eq!(model.state.removed_projects().len(), 1);
        assert!(model.overlay.is_none());
    });
    click(cx, "add-project");
    view.update(cx, |model, cx| {
        let Some(Overlay::Menu(menu)) = &model.overlay else {
            panic!("Add Project menu");
        };
        assert_eq!(
            menu.popup.items.len(),
            1,
            "only Folder…, the project is back"
        );
        acknowledge_catalog(model, cx);
        assert_eq!(model.state.removed_projects(), []);
    });
}

#[muxy_ui::test]
fn restoration_acknowledgements_dismiss_stale_recovery_menus(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("temporary folder");
    let mut state = AppState::bootstrap().expect("state");
    for name in ["C", "B", "A"] {
        let directory = root.path().join(name);
        std::fs::create_dir(&directory).expect("mkdir");
        let project = state
            .add_project(ServerId::local(), directory)
            .expect("project");
        state.remove_project(project).expect("remove");
    }
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_expanded = true;
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        acknowledge_catalog(model, cx);
        model.restore_removed_project(0, cx);
        assert_eq!(model.state.current_project().expect("A").name, "A");
    });
    cx.run_until_parked();
    let open_removed = |cx: &mut VisualTestContext| {
        click(cx, "add-project");
        click(cx, "menu-label-Recently Removed");
    };
    open_removed(cx);
    view.read_with(cx, |model, _| {
        assert!(
            matches!(&model.overlay, Some(Overlay::Menu(menu)) if menu.restores_removed_projects())
        );
    });
    let entry = cx.debug_bounds("menu-label-B").expect("B");
    view.update(cx, |model, cx| {
        let operation = model.state.project_intents(ServerId::local())[0].operation;
        model.receive_project_mutation(ServerId::local(), operation, Ok(2), cx);
        assert_eq!(model.state.removed_projects().len(), 2);
        assert_eq!(model.state.removed_projects()[0].name, "B");
        assert!(model.overlay.is_none());
    });
    cx.run_until_parked();
    cx.simulate_click(entry.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project().expect("A").name, "A");
        assert_eq!(model.state.projects().len(), 1);
        assert!(model.overlay.is_none());
    });
    open_removed(cx);
    click(cx, "menu-label-B");
    view.read_with(cx, |model, _| {
        let project = model.state.current_project().expect("B");
        assert_eq!(project.name, "B");
        assert_eq!(project.directory, root.path().join("B"));
    });
}

#[test]
fn every_orbit_icon_can_be_saved_as_a_project_icon() {
    for entry in &muxy_ui::icon::ICONS {
        let value = project_icons::value(entry.icon);
        assert_eq!(
            muxy_protocol::ProjectPatch::Icon(Some(value.clone())).validate(),
            Ok(()),
            "{value}"
        );
        assert_eq!(project_icons::from_value(&value), Some(entry.icon));
    }
}
