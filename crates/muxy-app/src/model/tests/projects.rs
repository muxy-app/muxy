use super::*;
use crate::model::preferences::Change;
use muxy_protocol::ErrorCode;

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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

#[gpui::test]
fn rejected_project_intent_advances_fifo_but_storage_failure_preserves_it(cx: &mut TestAppContext) {
    let (state, _, _, _, _) = two_projects();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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

#[gpui::test]
fn rejected_remote_restoration_keeps_recovery_until_a_retry_is_accepted(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let project = ProjectId::new();
    let (boot, _requests, _remotes) = remote_boot(
        AppState::bootstrap().expect("state"),
        vec![servers::entry(server, "box")],
    );
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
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
        assert!(model.state.removed_projects().is_empty());
        assert!(
            store::load(&model.path)
                .expect("saved restoration")
                .removed_projects()
                .is_empty()
        );
    });
}

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive((ServerId::local(), 1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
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

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive((ServerId::local(), 1, Update::Connected([first_session, second_session].map(|id| SessionInfo { project: ProjectId::from_u128(1),  id, directory: muxy_protocol::ServerPath(b"/tmp".to_vec()) }).to_vec())), cx);
        acknowledge_catalog(model, cx);
        model.receive((ServerId::local(), 1, Update::Attached { pane: first_pane, session: first_session, attachment: attachment(), created: false }), cx);
        requests.try_iter().for_each(drop);
        model.select_project(second, cx);
        model.start_attach(second_pane, Size { cols: 80, rows: 24 }, cx);
        let work: Vec<_> = requests.try_iter().map(|(_, work)| work).collect();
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

#[gpui::test]
fn hidden_restore_creates_in_each_project_and_removal_discards_late_creations(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    let home = state.ensure_home_project(ServerId::local()).expect("home");
    state.select_project(home).expect("home");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive((ServerId::local(), 1, Update::Connected(Vec::new())), cx);
        acknowledge_catalog(model, cx);
        let work: Vec<_> = requests.try_iter().map(|(_, work)| work).collect();
        for (id, pane) in [(first, first_pane), (second, second_pane)] {
            let expected = &model.state.project(id).expect("project").directory;
            assert!(work.iter().any(|work| matches!(work, Work::Attach { pane: target, directory, .. } if *target == pane && directory == expected)));
        }
        model.remove_project_confirmed(first, cx);
        let session = SessionId::new(51).expect("session");
        model.receive((ServerId::local(), 1, Update::Attached { pane: first_pane, session, attachment: attachment(), created: true }), cx);
        assert!(model.state.project(first).is_none());
        assert_eq!(model.state.pending_discards(ServerId::local()), [session]);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session)));
        assert_eq!(model.state.project(second).expect("second").tabs.len(), 1);
        assert!(model.grids.is_empty());
    });
}

#[gpui::test]
fn tab_close_confirmation_keeps_its_target_after_project_switch(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, _) = two_projects();
    let session = SessionId::new(61).expect("session");
    state
        .set_pane_session(first_pane, Some(session))
        .expect("session");
    state.select_project(first).expect("first");
    let tab = state.current_project().expect("first").tabs[0].id;
    let (boot, requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.close_tab(tab, cx);
        model.select_project(second, cx);
        let check = model.pending_close.expect("close check");
        model.receive_close_checked(check, session, Ok(None), cx);
        assert!(model.state.project(first).expect("first").tabs.is_empty());
        assert_eq!(model.state.project(second).expect("second").tabs.len(), 1);
        assert_eq!(model.state.current_project_id(), Some(second));
        assert!(
            requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
        );
    });
}

fn idle_removal(
    mut work: impl Iterator<Item = (u64, Work)>,
    project: ProjectId,
) -> Option<muxy_protocol::OperationId> {
    work.find_map(|(_, work)| match work {
        Work::MutateProject(intent)
            if intent.mutation == muxy_protocol::ProjectMutation::DeleteIfIdle(project) =>
        {
            Some(intent.operation)
        }
        _ => None,
    })
}

#[gpui::test]
fn last_tab_removal_switches_projects_without_waiting_for_server_replies(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    let server = ServerId::local();
    let session = SessionId::new(73).expect("session");
    state
        .set_pane_session(second_pane, Some(session))
        .expect("session");
    let tab = state.pane_tab(second_pane).expect("tab");
    let (mut boot, work) = stub_boot(state);
    boot.settings.appearance.layout = muxy_app_core::settings::AppLayout::TabFocused;
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.close_tab(tab, cx);
        let check = model.pending_close.expect("check before closing");
        assert_eq!(model.navigation_projects(), [first, second]);
        model.receive_close_checked(check, session, Ok(None), cx);
        let sent = idle_removal(work.try_iter(), second).expect("remove second");
        assert!(matches!(model.sidebar_projects().as_slice(), [p] if p.id == first));
        assert_eq!(model.active_pane(), Some(first_pane));
        let saved = store::load(&model.path).expect("saved close");
        let pending = saved.project(second).expect("not yet removed");
        assert!(pending.tabs.is_empty());
        assert!(saved.removed_projects().is_empty());

        model.close_pane(first_pane, cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        assert!(model.sidebar_projects().is_empty());
        assert!(model.state.current_project().is_none());
        model.receive_project_mutation(server, sent, Ok(2), cx);
        let sent = idle_removal(work.try_iter(), first).expect("remove first");
        assert!(model.sidebar_projects().is_empty());
        assert!(model.state.current_project().is_none());
        let error = muxy_protocol::ErrorReply {
            code: ErrorCode::BadRequest,
            message: "another terminal is running".into(),
        };
        model.receive_project_mutation(
            server,
            sent,
            Err(muxy_client::ClientError::Server(error)),
            cx,
        );
        assert_eq!(model.navigation_projects(), [first]);
        assert_eq!(model.state.current_project_id(), Some(first));
        model.new_tab(cx);
        assert!(model.active_pane().is_some());
    });
}

#[gpui::test]
fn last_tab_removal_cleans_up_existing_empty_projects_without_touching_open_worktrees(
    cx: &mut TestAppContext,
) {
    let (mut state, root, children, directory) = worktrees::pruning_fixture();
    let server = ServerId::local();
    let tab = state.project(root).expect("parent").tabs[0].id;
    state.close_tab(root, tab).expect("empty parent");
    let tab = state.open_terminal_tab(children[0]).expect("worktree tab");
    state
        .move_tab_to_window(tab, None)
        .expect("separate window");
    let (boot, work) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    let mut ids = None;
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        let [first, reopened, last] = ["first", "reopened", "last"].map(|name| {
            let path = directory.path().join(name);
            std::fs::create_dir(&path).expect("folder");
            model.add_project(path, cx).expect("empty project")
        });
        ids = Some([first, reopened, last]);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        assert!(!model.dialogs.is_open());
        assert!(idle_removal(work.try_iter(), first).is_none());
        while let Some(intent) = model.state.project_intents(server).first() {
            model.receive_project_mutation(server, intent.operation, Ok(2), cx);
        }
        acknowledge_catalog(model, cx);
        assert!(model.dialogs.is_open());
        assert!(idle_removal(work.try_iter(), first).is_none());
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    let [first, reopened, last] = ids.expect("project ids");
    view.update(cx, |model, cx| {
        let sent = idle_removal(work.try_iter(), first).expect("remove after confirmation");
        let layout =
            muxy_app_core::project_layouts::Config::parse("panes: [{tab: bash}]").expect("layout");
        assert!(model.state.apply_project_layout(first, &layout).is_err());
        assert!(model.state.rename_project(first, "Renamed").is_err());
        assert!(model.state.remove_project(first).is_err());
        model
            .state
            .open_background_terminal_tab(reopened)
            .expect("reopen during cleanup");
        model.receive_project_mutation(server, sent, Ok(3), cx);
        let sent = idle_removal(work.try_iter(), last).expect("next empty project");
        model.receive_project_mutation(server, sent, Ok(4), cx);
        assert!(model.state.project(first).is_none() && model.state.project(last).is_none());
        assert!(!model.state.window().selected_tab.contains_key(&first));
        assert!(model.state.project(root).is_some());
        assert!(model.tab(tab).is_some());
        assert_eq!(
            model.state.project(reopened).expect("reopened").tabs.len(),
            1
        );
        assert!(
            !work
                .try_iter()
                .any(|(_, work)| matches!(work, Work::MutateProject(_)))
        );
    });
}

#[gpui::test]
fn last_tab_removal_picks_up_ready_projects_when_a_pending_source_reopens(cx: &mut TestAppContext) {
    let (mut state, first, second, pane, other) = two_projects();
    let tab = state.pane_tab(pane).expect("tab");
    let session = SessionId::new(73).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    state.close_pane(other).expect("empty second");
    let home = state.ensure_home_project(ServerId::local()).expect("home");
    let (boot, work) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(tab, muxy_app_core::TabPlace::end(home), cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        assert!(!model.dialogs.is_open());
        model.new_tab_in(first, cx);
        assert!(model.dialogs.is_open());
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    assert!(idle_removal(work.try_iter(), second).is_some());
}

#[gpui::test]
fn last_tab_removal_replaces_batch_consent_when_only_one_candidate_remains(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, pane, other) = two_projects();
    state.close_pane(pane).expect("empty first");
    state.close_pane(other).expect("empty second");
    let (boot, work) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        model.change_preference(Change::ConfirmEmptyProjectRemoval(true), cx);
        model.new_tab_in(first, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(idle_removal(work.try_iter(), second).is_some());
        assert!(!model.dialogs.is_open());
        assert_eq!(
            model.state.project(first).expect("kept first").tabs.len(),
            1
        );
    });
}

#[gpui::test]
fn last_tab_removal_batch_sweep_can_be_declined_while_future_closes_remove_immediately(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    state.close_pane(first_pane).expect("close first");
    state.close_pane(second_pane).expect("close second");
    let (boot, work) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        assert!(model.dialogs.is_open());
        assert!(
            !work
                .try_iter()
                .any(|(_, work)| matches!(work, Work::MutateProject(_)))
        );
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(!model.dialogs.is_open());
        assert!(
            !work
                .try_iter()
                .any(|(_, work)| matches!(work, Work::MutateProject(_)))
        );
        let tab = model.state.open_terminal_tab(first).expect("reopen first");
        model.close_tab(tab, cx);
        assert!(!model.dialogs.is_open());
        assert!(idle_removal(work.try_iter(), first).is_some());
        assert!(model.state.project(second).is_some());
    });
}

#[gpui::test]
fn last_tab_removal_can_decline_an_existing_project_without_repeating_cleanup_on_reload(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    state.close_pane(first_pane).expect("close first");
    state.close_pane(second_pane).expect("close second");
    let (boot, work) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    let server = ServerId::local();
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.change_preference(Change::ConfirmEmptyProjectRemoval(true), cx);
        let path = model.path.with_file_name("settings.toml");
        muxy_app_core::settings::Settings::load(&path)
            .expect("settings")
            .set_remove_on_last_tab(true, &path)
            .expect("enable removal in config");
        model.reload_settings(cx).expect("apply config");
        assert!(
            !work
                .try_iter()
                .any(|(_, work)| matches!(work, Work::MutateProject(_)))
        );
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let sent = idle_removal(work.try_iter(), second).expect("confirmed project");
        model.receive_project_mutation(server, sent, Ok(2), cx);
        model.change_preference(Change::ConfirmEmptyProjectRemoval(false), cx);
        model
            .reload_settings(cx)
            .expect("reload unrelated to enabling removal");
        assert!(!model.dialogs.is_open());
        assert!(idle_removal(work.try_iter(), first).is_none());
        let tab = model
            .state
            .open_terminal_tab(first)
            .expect("cancelled project");
        model.close_tab(tab, cx);
        assert!(idle_removal(work.try_iter(), first).is_some());
        assert!(!model.dialogs.is_open());
    });
}

#[gpui::test]
fn last_tab_removal_resumes_cleanup_after_cancelling_a_close_on_a_reopened_project(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    state.close_pane(first_pane).expect("close first");
    state.close_pane(second_pane).expect("close second");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.confirm_empty_project_removal = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        let tab = model.state.open_terminal_tab(first).expect("reopen first");
        model.close_tab(tab, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.state.project(first).expect("kept first").tabs.len(),
            1
        );
        assert!(idle_removal(work.try_iter(), second).is_none());
        assert!(model.dialogs.is_open());
    });
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    assert!(idle_removal(work.try_iter(), second).is_some());
}

#[gpui::test]
fn last_tab_removal_does_not_revisit_a_cancelled_exit_during_cleanup(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    state.close_pane(first_pane).expect("close first");
    state.close_pane(second_pane).expect("close second");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.confirm_empty_project_removal = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    let server = ServerId::local();
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    let sent = idle_removal(work.try_iter(), first).expect("first request");
    view.update(cx, |model, cx| {
        let pane = model
            .state
            .open_background_terminal_tab(second)
            .expect("reopen");
        let session = SessionId::new(64).expect("session");
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        model.close_ended_session(server, session, cx);
        model.receive_project_mutation(server, sent, Ok(2), cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.change_preference(Change::ConfirmEmptyProjectRemoval(false), cx);
        assert!(idle_removal(work.try_iter(), second).is_none());
        model
            .state
            .open_terminal_tab(second)
            .expect("cancelled project");
    });
}

#[gpui::test]
fn last_tab_removal_cancels_open_and_queued_cleanup_prompts(cx: &mut TestAppContext) {
    let (mut state, first, _, first_pane, _) = two_projects();
    state.close_pane(first_pane).expect("empty local project");
    let remote = ServerId::new();
    let (mut boot, work, _remotes) = remote_boot(state, vec![servers::entry(remote, "box")]);
    boot.settings.projects.confirm_empty_project_removal = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
        servers::connect_remote(model, remote, vec![], &[(ProjectId::new(), "api")], cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        model.disconnect(remote, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(!model.dialogs.is_open());
        model.change_preference(Change::RemoveOnLastTab(false), cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        assert!(model.dialogs.is_open());
        model.change_preference(Change::RemoveOnLastTab(false), cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(!model.dialogs.is_open());
        assert!(idle_removal(work.try_iter(), first).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_waits_for_the_last_worktree_pane_and_for_confirmation(cx: &mut TestAppContext) {
    let (mut state, root, children, directory) = worktrees::pruning_fixture();
    let server = ServerId::local();
    let root_tab = state.project(root).expect("parent").tabs[0].id;
    let tab = state.open_terminal_tab(children[0]).expect("worktree tab");
    let pane = state.window().active_pane.expect("pane");
    let split = state.split_pane(pane, Direction::Right).expect("split");
    state
        .move_tab_to_window(tab, None)
        .expect("separate window");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    let session = SessionId::new(60).expect("session");
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.change_preference(Change::ConfirmEmptyProjectRemoval(true), cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        model.close_tab(root_tab, cx);
        model.close_pane(split, cx);
        assert!(!model.dialogs.is_open());
        model.close_pane(pane, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(model.state.pane(pane).is_some());
        assert!(idle_removal(requests.try_iter(), root).is_none());
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        model.close_pane(pane, cx);
        let check = model
            .pending_close
            .expect("check the running process first");
        model.receive_close_checked(
            check,
            session,
            Ok(Some(muxy_protocol::ForegroundProcess {
                name: "vim".into(),
                is_shell: false,
            })),
            cx,
        );
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let mut work = requests.try_iter();
        assert!(work.any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session)));
        let operation = idle_removal(work, root).expect("remove after closing the terminal");
        assert!(!model.navigation_projects().contains(&root));
        assert!(children.iter().all(|id| {
            !model.project_listed(model.state.project(*id).expect("worktree awaiting removal"))
        }));
        assert!(
            model
                .state
                .open_background_terminal_tab(children[0])
                .is_err()
        );
        assert!(
            store::load(&model.path)
                .expect("saved close")
                .project_intents(server)
                .is_empty()
        );
        model.receive_project_mutation(server, operation, Ok(2), cx);
        let saved = store::load(&model.path).expect("saved removal");
        assert!(saved.project(root).is_none());
        for id in children {
            assert!(saved.project(id).is_none());
            assert!(directory.path().join(id.to_string()).is_dir());
        }
        assert_eq!(saved.removed_projects().len(), 1);
    });
}

#[gpui::test]
fn last_tab_removal_keeps_the_project_if_saving_a_terminal_exit_fails(cx: &mut TestAppContext) {
    let (mut state, project, _, pane, _) = two_projects();
    let session = SessionId::new(74).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        let path = model.path.clone();
        model.path = path.join("invalid/state.json");
        model.close_ended_session(ServerId::local(), session, cx);
        assert!(model.error.is_some());
        assert!(model.state.project(project).expect("kept").tabs.is_empty());
        model.path = path;
        acknowledge_catalog(model, cx);
        assert!(idle_removal(work.try_iter(), project).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_rechecks_after_exit_and_keeps_a_refused_project(cx: &mut TestAppContext) {
    let (mut state, project, _, pane, _) = two_projects();
    let server = ServerId::local();
    let workspace = state.create_workspace("Work").expect("workspace");
    state
        .set_workspace_member(workspace, project, true)
        .expect("member");
    state.select_workspace(Some(workspace)).expect("filter");
    state.select_project(project).expect("current");
    let session = SessionId::new(61).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    boot.settings.projects.confirm_empty_project_removal = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    let next = SessionId::new(62).expect("new session");
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.close_ended_session(server, session, cx);
        let pane = model
            .state
            .open_background_terminal_tab(project)
            .expect("reopen before the answer");
        model
            .state
            .set_pane_session(pane, Some(next))
            .expect("session");
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(idle_removal(work.try_iter(), project).is_none());
        model.close_ended_session(server, next, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let operation = idle_removal(work.try_iter(), project).expect("request");
        let error = muxy_protocol::ErrorReply {
            code: ErrorCode::BadRequest,
            message: "another terminal is running".into(),
        };
        model.receive_project_mutation(
            server,
            operation,
            Err(muxy_client::ClientError::Server(error)),
            cx,
        );
        assert!(model.error.is_none());
        assert_eq!(model.navigation_projects(), [project]);
        assert!(
            model
                .state
                .workspace(workspace)
                .expect("workspace")
                .projects
                .contains(&project)
        );
        assert!(model.state.removed_projects().is_empty());
        assert!(
            model
                .state
                .project(project)
                .expect("kept project")
                .tabs
                .is_empty()
        );
        model
            .state
            .open_terminal_tab(project)
            .expect("reopen after refusal");
    });
}

#[gpui::test]
fn last_tab_removal_never_replays_an_offline_close(cx: &mut TestAppContext) {
    let (mut state, project, other, pane, other_pane) = two_projects();
    let server = ServerId::local();
    let session = SessionId::new(63).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.close_pane(other_pane, cx);
        assert!(!model.dialogs.is_open());
        let sent = idle_removal(work.try_iter(), other).expect("request while online");
        assert_eq!(model.navigation_projects(), [project]);
        model.disconnect(server, cx);
        assert_eq!(model.navigation_projects(), [project, other]);
        model.close_pane(pane, cx);
        model.change_preference(Change::RemoveOnLastTab(false), cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        assert!(!model.dialogs.is_open());
        model.receive_project_mutation(
            server,
            sent,
            Err(muxy_client::ClientError::Disconnected),
            cx,
        );
        assert!(model.error.is_none());
        model.state = store::load(&model.path).expect("relaunch offline");
        assert!(
            model
                .state
                .project(project)
                .expect("kept project")
                .tabs
                .is_empty()
        );
        assert!(model.state.project_intents(server).is_empty());
        model.connect(cx);
        model.receive(
            local(model.generation(server), Update::Connected(vec![])),
            cx,
        );
        acknowledge_catalog(model, cx);
        assert!(
            !work
                .try_iter()
                .any(|(_, work)| matches!(work, Work::MutateProject(_)))
        );
        for kept in [project, other] {
            model
                .state
                .open_terminal_tab(kept)
                .expect("reopen after reconnect");
        }
    });
}

#[gpui::test]
fn last_tab_removal_skips_a_close_that_loses_the_connection(cx: &mut TestAppContext) {
    let (mut state, project, _, pane, _) = two_projects();
    let server = ServerId::local();
    state
        .set_pane_session(pane, SessionId::new(71))
        .expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    boot.settings.window.confirm_running_process = false;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        let worker = model.servers.local.work.take();
        model.close_pane(pane, cx);
        assert_eq!(model.connection(server), ConnectionState::Disconnected);
        assert!(
            model
                .state
                .project(project)
                .expect("project")
                .tabs
                .is_empty()
        );
        model.servers.local.work = worker;
        model.connect(cx);
        model.receive(
            local(model.generation(server), Update::Connected(vec![])),
            cx,
        );
        acknowledge_catalog(model, cx);
        assert!(idle_removal(work.try_iter(), project).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_spares_detaching_a_terminal(cx: &mut TestAppContext) {
    let (mut state, _, project, _, pane) = two_projects();
    state
        .set_pane_session(pane, SessionId::new(64))
        .expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.settings.window.close_behavior = muxy_app_core::settings::CloseBehavior::Detach;
        model.close_pane(pane, cx);
        assert!(!model.dialogs.is_open());
        assert!(
            model
                .state
                .project(project)
                .expect("project")
                .tabs
                .is_empty()
        );
        assert!(model.state.pending_discards(ServerId::local()).is_empty());
        assert!(idle_removal(work.try_iter(), project).is_none());
    });
}

#[gpui::test]
fn deleting_home_manually_leaves_no_projects(cx: &mut TestAppContext) {
    let state = state_with_home();
    let home = home_project(&state).id;
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| model.confirm_remove_project(home, cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.state.projects().is_empty());
        assert!(model.state.current_project().is_none());
        assert!(model.state.home_project(ServerId::local()).is_none());
        assert!(model.error.is_none());
    });
}

#[gpui::test]
fn last_tab_removal_auto_deletes_home_leaving_no_projects(cx: &mut TestAppContext) {
    let mut state = state_with_home();
    let home = home_project(&state).id;
    let tab = state.open_terminal_tab(home).expect("Home tab");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    let operation = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.close_tab(tab, cx);
        idle_removal(work.try_iter(), home).expect("Home idle removal")
    });
    view.update_in(cx, |model, window, cx| {
        model.open_git_picker(home, crate::views::git::Kind::Branches, window, cx);
        assert!(matches!(model.overlay, Some(Overlay::Git(_))));
        let interaction = model.git.interaction;
        model.receive_project_mutation(ServerId::local(), operation, Ok(2), cx);
        assert!(model.overlay.is_none());
        assert_ne!(interaction, model.git.interaction);
        assert!(model.state.projects().is_empty());
        assert!(model.state.current_project().is_none());
        assert!(model.state.home_project(ServerId::local()).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_forgets_queued_removal_when_a_new_terminal_is_detached(
    cx: &mut TestAppContext,
) {
    let (state, first, second, first_pane, second_pane) = two_projects();
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.close_pane(first_pane, cx);
        let sent = idle_removal(work.try_iter(), first).expect("first removal");
        model.close_pane(second_pane, cx);
        assert!(idle_removal(work.try_iter(), second).is_none());
        model.new_tab_in(second, cx);
        let pane = model.active_pane().expect("reopened terminal");
        model
            .state
            .set_pane_session(pane, SessionId::new(69))
            .expect("session");
        model.detach_terminal(pane, cx);
        assert!(model.state.project(second).expect("second").tabs.is_empty());
        model.receive_project_mutation(ServerId::local(), sent, Ok(2), cx);
        assert!(idle_removal(work.try_iter(), second).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_handles_tab_moves_disconnects_and_concurrent_tab_opens(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, _) = two_projects();
    let server = ServerId::local();
    let first_tab = state.pane_tab(first_pane).expect("first tab");
    let session = SessionId::new(65).expect("session");
    state
        .set_pane_session(first_pane, Some(session))
        .expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model
            .servers
            .local
            .features
            .push(muxy_protocol::Feature::SESSION_MOVE);
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(first_tab, muxy_app_core::TabPlace::end(second), cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        model.session_moved(server, session, Ok(()), cx);
        let operation = idle_removal(work.try_iter(), first).expect("remove after session move");
        model.receive_project_mutation(
            server,
            operation,
            Err(muxy_client::ClientError::Server(
                muxy_protocol::ErrorReply {
                    code: ErrorCode::Unsupported,
                    message: "unsupported request".into(),
                },
            )),
            cx,
        );
        assert!(model.error.is_none());
        assert!(model.state.project(first).is_some());
        let reopened = model.state.open_terminal_tab(first).expect("reopen first");
        model.change_preference(Change::ConfirmEmptyProjectRemoval(true), cx);
        model.close_tab(reopened, cx);
        assert!(model.dialogs.is_open());
        model
            .state
            .open_background_terminal_tab(first)
            .expect("tab opened during prompt");
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert_eq!(model.state.project(first).expect("first").tabs.len(), 1);
        assert!(idle_removal(work.try_iter(), first).is_none());
        let last_tab = model.state.project(first).expect("first").tabs[0].id;
        model.close_tab(last_tab, cx);
        assert!(model.dialogs.is_open());
        model.change_preference(Change::RemoveOnLastTab(false), cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(!model.dialogs.is_open());
        assert_eq!(model.state.project(first).expect("first").tabs.len(), 1);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        let last_tab = model.state.project(first).expect("first").tabs[0].id;
        model.close_tab(last_tab, cx);
        assert!(model.dialogs.is_open());
        model.disconnect(server, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(!model.dialogs.is_open());
        assert_eq!(model.state.project(first).expect("first").tabs.len(), 1);
    });
}

#[gpui::test]
fn last_tab_removal_waits_for_consent_when_enabled_during_a_move(cx: &mut TestAppContext) {
    let (mut state, first, second, pane, _) = two_projects();
    let tab = state.pane_tab(pane).expect("tab");
    let session = SessionId::new(67).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (boot, work) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(tab, muxy_app_core::TabPlace::end(second), cx);
        model.change_preference(Change::RemoveOnLastTab(true), cx);
        assert!(!model.dialogs.is_open());
        model.session_moved(ServerId::local(), session, Ok(()), cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        assert!(model.dialogs.is_open());
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(
            model
                .state
                .project(first)
                .expect("kept first")
                .tabs
                .is_empty()
        );
        assert!(idle_removal(work.try_iter(), first).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_skips_replayed_moves_after_reconnect(cx: &mut TestAppContext) {
    let (mut state, first, second, pane, _) = two_projects();
    let server = ServerId::local();
    let tab = state.pane_tab(pane).expect("tab");
    let id = SessionId::new(68).expect("session");
    state.set_pane_session(pane, Some(id)).expect("session");
    let session = SessionInfo {
        project: first,
        id,
        directory: state.project(first).expect("first").descriptor().directory,
    };
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(tab, muxy_app_core::TabPlace::end(second), cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        model.disconnect(server, cx);
        model.state = store::load(&model.path).expect("relaunch offline");
        model.connect(cx);
        model.receive(
            local(model.generation(server), Update::Connected(vec![session])),
            cx,
        );
        let catalog = muxy_protocol::CatalogPage {
            server: model.state.server_identity(server).expect("identity"),
            home_directory: local_home_directory(),
            revision: model.state.catalog_revision(server) + 1,
            projects: model
                .state
                .projects()
                .iter()
                .map(muxy_app_core::Project::descriptor)
                .collect(),
            next: None,
        };
        model.receive_catalog(server, Ok(catalog), cx);
        let replay: Vec<_> = work.try_iter().collect();
        assert!(replay.iter().any(|(_, work)| matches!(
            work,
            Work::MoveSession(session, project) if *session == id && *project == second
        )));
        assert!(idle_removal(replay.into_iter(), first).is_none());
        model.session_moved(server, id, Ok(()), cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        assert!(!model.dialogs.is_open());
    });
}

#[gpui::test]
fn last_tab_removal_keeps_the_source_when_a_refused_move_cannot_be_undone(cx: &mut TestAppContext) {
    let (mut state, first, second, pane, _) = two_projects();
    let server = ServerId::local();
    let tab = state.pane_tab(pane).expect("tab");
    let id = SessionId::new(72).expect("session");
    state.set_pane_session(pane, Some(id)).expect("session");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(tab, muxy_app_core::TabPlace::end(second), cx);
        model.path = model.path.join("invalid/state.json");
        model.session_moved(
            server,
            id,
            Err(muxy_client::ClientError::Invalid(ErrorCode::UnknownProject)),
            cx,
        );
        assert!(model.state.pending_session_move(server, id).is_some());
        assert!(idle_removal(work.try_iter(), first).is_none());
    });
}

#[gpui::test]
fn last_tab_removal_waits_for_a_timed_out_move_and_allows_future_closes_after_reconnect(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, pane, _) = two_projects();
    let server = ServerId::local();
    let tab = state.pane_tab(pane).expect("tab");
    let id = SessionId::new(70).expect("session");
    state.set_pane_session(pane, Some(id)).expect("session");
    let session = SessionInfo {
        project: second,
        id,
        directory: state
            .project(second)
            .expect("second")
            .descriptor()
            .directory,
    };
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(tab, muxy_app_core::TabPlace::end(second), cx);
        for _ in 0..2 {
            model.session_moved(server, id, Err(muxy_client::ClientError::Timeout), cx);
        }
        acknowledge_catalog(model, cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        model.disconnect(server, cx);
        model.connect(cx);
        model.receive(
            local(model.generation(server), Update::Connected(vec![session])),
            cx,
        );
        acknowledge_catalog(model, cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        let reopened = model.state.open_terminal_tab(first).expect("reopen first");
        model.close_tab(reopened, cx);
        assert!(idle_removal(work.try_iter(), first).is_some());
    });
}

#[gpui::test]
fn last_tab_removal_requires_new_consent_after_reopening_a_confirmed_project(
    cx: &mut TestAppContext,
) {
    let (state, first, second, pane, _) = two_projects();
    let server = ServerId::local();
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    boot.settings.projects.confirm_empty_project_removal = true;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        assert!(model.edit_project(|state| state.rename_project(second, "Other"), cx));
        model.close_pane(pane, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(model.state.project(first).expect("first").tabs.is_empty());
        assert!(idle_removal(work.try_iter(), first).is_none());
        let (tab, _) = model
            .state
            .open_browser(first, muxy_app_core::browser::BrowserPane::default(), true)
            .expect("reopen first");
        model.move_tab_to_place(tab, muxy_app_core::TabPlace::end(second), cx);
        assert_eq!(model.tab_project(tab).expect("moved").id, second);
        let pending = model.state.project_intents(server)[0].operation;
        model.receive_project_mutation(server, pending, Ok(2), cx);
        acknowledge_catalog(model, cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        assert!(model.dialogs.is_open());
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(idle_removal(work.try_iter(), first).is_none());
}

#[gpui::test]
fn last_tab_removal_waits_for_queued_project_intents_and_handles_disconnect_reply(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, _, _) = two_projects();
    let workspace = state.create_workspace("Work").expect("workspace");
    state
        .set_workspace_member(workspace, second, true)
        .expect("member");
    state.select_workspace(Some(workspace)).expect("filter");
    let server = ServerId::local();
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    let directory = tempfile::tempdir().expect("temp dir");
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model
            .state
            .rename_project(first, "Renamed")
            .expect("rename");
        let added_path = directory.path().join("queued");
        std::fs::create_dir(&added_path).expect("folder");
        let added = model.add_project(added_path, cx).expect("add queued");
        let tab = model.state.open_terminal_tab(added).expect("open tab");
        model.close_tab(tab, cx);
        assert_eq!(model.navigation_projects(), [second]);
        assert_eq!(model.state.current_project_id(), Some(second));
        assert!(idle_removal(work.try_iter(), added).is_none());
        while let Some(intent) = model.state.project_intents(server).first() {
            model.receive_project_mutation(server, intent.operation, Ok(2), cx);
        }
        acknowledge_catalog(model, cx);
        let operation =
            idle_removal(work.try_iter(), added).expect("send after project intents drain");
        model.receive_project_mutation(
            server,
            operation,
            Err(muxy_client::ClientError::Disconnected),
            cx,
        );
        assert!(model.error.is_none());
        assert_eq!(model.connection(server), ConnectionState::Disconnected);
        assert!(model.navigation_projects().contains(&added));
    });
}

#[gpui::test]
fn last_tab_removal_respects_confirmation_toggle_for_queued_items_and_waits_for_outbound_moves(
    cx: &mut TestAppContext,
) {
    let (mut state, first, second, first_pane, second_pane) = two_projects();
    let server = ServerId::local();
    let first_tab = state.pane_tab(first_pane).expect("first tab");
    let session = SessionId::new(66).expect("session");
    state
        .set_pane_session(first_pane, Some(session))
        .expect("session");
    let extra = state.open_terminal_tab(first).expect("extra tab");
    let (mut boot, work) = stub_boot(state);
    boot.settings.projects.remove_on_last_tab = true;
    boot.settings.window.confirm_running_process = false;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model
            .servers
            .local
            .features
            .push(muxy_protocol::Feature::SESSION_MOVE);
        acknowledge_catalog(model, cx);
        model.move_tab_to_place(first_tab, muxy_app_core::TabPlace::end(second), cx);
        model.close_tab(extra, cx);
        assert!(idle_removal(work.try_iter(), first).is_none());
        model.session_moved(
            server,
            session,
            Err(muxy_client::ClientError::Server(
                muxy_protocol::ErrorReply {
                    code: ErrorCode::BadRequest,
                    message: "move refused".into(),
                },
            )),
            cx,
        );
        assert_eq!(model.state.project(first).expect("first").tabs.len(), 1);
        assert!(idle_removal(work.try_iter(), first).is_none());

        let moved_tab = model.state.project(first).expect("first").tabs[0].id;
        model.close_tab(moved_tab, cx);
        let first_op = idle_removal(work.try_iter(), first).expect("first removal");
        model.close_pane(second_pane, cx);
        assert!(model.state.current_project().is_none());
        model.change_preference(Change::ConfirmEmptyProjectRemoval(true), cx);
        assert_eq!(model.state.current_project_id(), Some(second));
        assert_eq!(model.navigation_projects(), [second]);
        model.receive_project_mutation(server, first_op, Ok(2), cx);
        assert!(model.dialogs.is_open());
        assert!(idle_removal(work.try_iter(), second).is_none());
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.state.project(second).is_some());
        assert!(idle_removal(work.try_iter(), second).is_none());
    });
}

#[gpui::test]
fn project_removal_requires_confirmation_and_persists_offline_cleanup(cx: &mut TestAppContext) {
    let (mut state, first, second, first_pane, _) = two_projects();
    let session = SessionId::new(71).expect("session");
    state
        .set_pane_session(first_pane, Some(session))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| model.confirm_remove_project(first, cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| model.state.project(first).is_some()));
    view.update(cx, |model, cx| model.confirm_remove_project(first, cx));
    cx.run_until_parked();
    cx.simulate_prompt_answer("Remove");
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
        model.receive((ServerId::local(), 1, Update::Connected(vec![])), cx);
        acknowledge_catalog(model, cx);
    });
    assert!(
        requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
    );
}

#[gpui::test]
fn missing_folder_hides_its_terminal_until_refresh_finds_it_again(cx: &mut TestAppContext) {
    let directory = std::env::temp_dir().join(format!("muxy-project-status-{}", ProjectId::new()));
    std::fs::create_dir(&directory).expect("mkdir");
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), directory.clone())
        .expect("project");
    state.open_terminal_tab(project).expect("tab");
    let (boot, _) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.end_all_and_quit(cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::EndAll(sessions) if sessions == [first_session, second_session])));
        model.finish_end_all(Ok(()), cx);
        assert!(model.state.project(first).expect("first").tabs.is_empty());
        assert!(model.state.project(second).expect("second").tabs.is_empty());
    });
}

#[gpui::test]
fn removal_save_failure_keeps_projects_and_never_discards(cx: &mut TestAppContext) {
    let (mut state, first, _, first_pane, _) = two_projects();
    state
        .set_pane_session(first_pane, Some(SessionId::new(91).expect("session")))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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

#[gpui::test]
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
    cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-o"
    } else {
        "ctrl-shift-o"
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| matches!(
        model.overlay,
        Some(Overlay::Projects(_))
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

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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
#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.select_project(project, cx);
        model.sync_extension_events(cx);
        assert_eq!(model.state.current_project().expect("odd").directory, odd);
    });
}

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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
        assert!(model.state.projects().is_empty());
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
        assert!(model.state.project_intents(ServerId::local()).is_empty());
    });
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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
        assert!(model.pending_folders.is_empty());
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
        assert_eq!(model.pending_folders, std::slice::from_ref(&new));
        let generation = model.servers.local.generation;
        model.receive(
            local(generation, Update::ConnectFailed("offline".into(), None)),
            cx,
        );
        assert_eq!(model.state.current_project().expect("new").directory, new);
        assert_eq!(model.state.current_project().expect("new").tabs.len(), 1);
        assert!(model.pending_folders.is_empty());
        assert_eq!(model.state.projects().len(), 3);
    });
}

#[gpui::test]
fn creating_a_project_folder_requires_the_explicit_create_confirmation(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("muxy-create-project-{}", ProjectId::new()));
    std::fs::create_dir_all(&root).expect("root");
    let (mut boot, _) = stub_boot(AppState::bootstrap().expect("state"));
    boot.settings.projects.search_root = Some(root.clone());
    cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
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

#[gpui::test]
fn add_project_restores_a_recently_removed_project_with_a_terminal(cx: &mut TestAppContext) {
    let (mut state, first, _, _, _) = two_projects();
    state.rename_project(first, "Removed").expect("rename");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_expanded = true;
    cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    cx.run_until_parked();
    let add_project = cx.debug_bounds("add-project").expect("add project");
    cx.simulate_click(add_project.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-label-Folder…").is_some());
    assert!(cx.debug_bounds("menu-label-Recently Removed").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    view.update(cx, |model, cx| model.remove_project_confirmed(first, cx));
    cx.run_until_parked();
    let add_project = cx.debug_bounds("add-project").expect("add project");
    cx.simulate_click(add_project.center(), Modifiers::none());
    cx.run_until_parked();
    let removed = cx
        .debug_bounds("menu-label-Recently Removed")
        .expect("Recently Removed");
    cx.simulate_click(removed.center(), Modifiers::none());
    cx.run_until_parked();
    let entry = cx
        .debug_bounds("menu-label-Removed")
        .expect("removed entry");
    cx.simulate_click(entry.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let project = model.state.current_project().expect("restored");
        assert_eq!(project.name, "Removed");
        assert_eq!(project.directory, crate::test_support::project_directory());
        assert_eq!(project.tabs.len(), 1);
        assert_eq!(model.state.removed_projects().len(), 1);
        assert!(model.overlay.is_none());
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let add_project = cx.debug_bounds("add-project").expect("add project");
    cx.simulate_click(add_project.center(), Modifiers::none());
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let Some(Overlay::Menu(menu)) = &model.overlay else {
            panic!("Add Project menu");
        };
        assert_eq!(menu.items.len(), 1, "only Folder…, the project is back");
        acknowledge_catalog(model, cx);
        assert!(model.state.removed_projects().is_empty());
    });
}

#[gpui::test]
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
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    view.update(cx, |model, cx| {
        acknowledge_catalog(model, cx);
        model.restore_removed_project(0, cx);
        assert_eq!(model.state.current_project().expect("A").name, "A");
    });
    cx.run_until_parked();
    let open_removed = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let add_project = cx.debug_bounds("add-project").expect("add project");
        cx.simulate_click(add_project.center(), Modifiers::none());
        cx.run_until_parked();
        let removed = cx
            .debug_bounds("menu-label-Recently Removed")
            .expect("Recently Removed");
        cx.simulate_click(removed.center(), Modifiers::none());
        cx.run_until_parked();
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
    let entry = cx.debug_bounds("menu-label-B").expect("B");
    cx.simulate_click(entry.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let project = model.state.current_project().expect("B");
        assert_eq!(project.name, "B");
        assert_eq!(project.directory, root.path().join("B"));
    });
}
