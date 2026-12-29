use super::*;
use muxy_protocol::{ProjectSession, ProjectSessions, SessionStatus};

fn session(project: ProjectId, id: u64) -> ProjectSession {
    ProjectSession {
        info: SessionInfo {
            id: SessionId::new(id).expect("session"),
            project,
            directory: muxy_protocol::ServerPath(b"/tmp/muxy".to_vec()),
        },
        status: SessionStatus::Live,
        attached: false,
        owner: None,
        name: None,
    }
}

#[muxy_ui::test]
fn session_availability_coalesces_refreshes_and_retries_changes_during_a_fetch(
    cx: &mut TestAppContext,
) {
    let state = state_with_project();
    let project = project_id(&state);
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.refresh_existing_sessions(cx);
        model.receive_event(
            ServerId::local(),
            ClientEvent::SessionsChanged { revision: 5 },
            cx,
        );
        model.receive_event(
            ServerId::local(),
            ClientEvent::SessionsChanged { revision: 6 },
            cx,
        );
        assert_eq!(
            requests
                .try_iter()
                .filter(|(_, work)| matches!(work, Work::ProjectSessions { .. }))
                .count(),
            1
        );
        model.receive_session_page(project, Ok(page(5, vec![session(project, 1)])), cx);
        assert_eq!(
            requests
                .try_iter()
                .filter(|(_, work)| matches!(work, Work::ProjectSessions { .. }))
                .count(),
            1
        );
        model.receive_session_page(project, Ok(page(6, vec![])), cx);
        assert!(
            requests
                .try_iter()
                .all(|(_, work)| !matches!(work, Work::ProjectSessions { .. }))
        );
        model.receive_session_page(ProjectId::new(), Ok(page(6, vec![session(project, 2)])), cx);
        assert_eq!(model.existing_terminal_count(), 0);
        model.disconnect(ServerId::local(), cx);
        assert_eq!(model.existing_terminal_count(), 0);
    });
}

#[muxy_ui::test]
fn terminals_from_before_a_failed_listing_are_not_offered(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    state.open_terminal_tab(project).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.receive_session_page(project, Ok(page(5, vec![session(project, 1)])), cx);
        assert_eq!(model.existing_terminal_count(), 1);
        let failed = Err(muxy_client::ClientError::VersionUnsupported);
        model.receive_session_page(project, failed, cx);
        assert_eq!(model.existing_terminal_count(), 0);
    });
}

#[muxy_ui::test]
fn a_detached_terminal_is_found_by_the_program_it_runs(cx: &mut TestAppContext) {
    let state = state_with_project();
    let project = project_id(&state);
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.open_session_picker(project, cx);
        let watched = requests.try_iter().map(|(_, work)| work).find(|work| {
            matches!(
                work,
                Work::WatchSessionMetadata | Work::ProjectSessions { .. }
            )
        });
        assert!(matches!(watched, Some(Work::WatchSessionMetadata)));
        for (id, program) in [(1, "htop"), (2, "vim")] {
            let metadata = muxy_protocol::SessionMetadata {
                title: String::new(),
                directory: muxy_protocol::ServerPath(b"/tmp/muxy".to_vec()),
                process: Some(muxy_protocol::ForegroundProcess {
                    name: program.into(),
                    is_shell: false,
                }),
            };
            model.receive_event(
                ServerId::local(),
                ClientEvent::SessionMetadata {
                    session: SessionId::new(id).expect("session"),
                    metadata,
                },
                cx,
            );
        }
        let sessions = vec![session(project, 1), session(project, 2)];
        model.receive_session_page(project, Ok(page(5, sessions)), cx);
    });
    cx.run_until_parked();
    cx.simulate_input("vim");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |model, _| {
        let pane = model.active_pane().expect("pane");
        let opened = model.state.pane_session(pane).map(|(_, session)| session);
        assert_eq!(opened, SessionId::new(2));
    });
}

fn page(revision: u64, sessions: Vec<ProjectSession>) -> ProjectSessions {
    ProjectSessions {
        revision,
        sessions,
        next: None,
    }
}

#[muxy_ui::test]
fn a_failed_terminal_listing_can_be_tried_again_from_the_keyboard(cx: &mut TestAppContext) {
    let (state, project) = git::registered_current_project();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.open_session_picker(project, cx);
        model.receive_session_page(
            project,
            Err(muxy_client::ClientError::VersionUnsupported),
            cx,
        );
    });
    cx.run_until_parked();
    requests.try_iter().for_each(drop);

    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert!(requests.try_iter().any(
        |(_, work)| matches!(work, Work::ProjectSessions { project: asked } if asked == project)
    ));
}
