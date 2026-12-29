use muxy_protocol::ExitReason;

use super::*;

const FAILURES: [ExitReason; 2] = [ExitReason::Exited(1), ExitReason::Signaled(9)];

fn one_pane(session: SessionId) -> (AppState, PaneId) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    (state, pane)
}

fn assert_shows_output(
    model: &mut AppModel,
    pane: PaneId,
    reason: ExitReason,
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    cx: &mut Context<AppModel>,
) {
    assert!(model.state.pane_tab(pane).is_some(), "{reason:?}");
    assert!(
        drain_work(requests)
            .iter()
            .any(|work| matches!(work, Work::ReadSaved { pane: read, .. } if *read == pane)),
        "{reason:?}"
    );
    let generation = model.generation(ServerId::local());
    model.receive(
        local(
            generation,
            Update::Saved {
                pane,
                result: Ok(ended_screen(reason)),
            },
        ),
        cx,
    );
    let view = model.terminal(&pane).expect("view").view.read(cx);
    assert_eq!(
        view.state,
        PaneState::Exited {
            reason: Some(reason),
            unavailable: false
        }
    );
    let first = &view.grid.as_ref().expect("output").rows[0];
    assert_eq!(first[0].text, "final marker");
}

#[muxy_ui::test]
fn a_failed_program_keeps_its_pane_and_output_through_a_reconnect(cx: &mut TestAppContext) {
    for reason in FAILURES {
        let session = SessionId::new(42).expect("ID");
        let (state, pane) = one_pane(session);
        let home = project_id(&state);
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            let info = SessionInfo {
                project: home,
                id: session,
                directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
            };
            model.receive(local(1, Update::Connected(vec![info])), cx);
            acknowledge_catalog(model, cx);
            attach(model, pane, attachment(), cx);
            drain_work(&requests);
            model.receive(
                local(
                    1,
                    Update::Event(ClientEvent::SessionEnded { session, reason }),
                ),
                cx,
            );
            assert_shows_output(model, pane, reason, &requests, cx);
            let saved = saved_state(model, cx);
            assert_eq!(saved.pane(pane).and_then(|pane| pane.failure), Some(reason));

            model.receive(local(1, Update::Event(ClientEvent::Disconnected)), cx);
            model.connect(cx);
            connect_local(model, cx);
            assert!(model.state.pane_tab(pane).is_some(), "{reason:?}");
            let work = drain_work(&requests);
            assert!(
                !work
                    .iter()
                    .any(|work| matches!(work, Work::ReadEndReason { .. } | Work::Attach { .. })),
                "{reason:?}"
            );
        });
    }
}

#[muxy_ui::test]
fn a_program_that_failed_while_the_app_was_closed_keeps_its_pane(cx: &mut TestAppContext) {
    let session = SessionId::new(42).expect("ID");
    let (state, pane) = one_pane(session);
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        drain_work(&requests);
        model.receive(
            local(
                1,
                Update::EndReason {
                    pane,
                    session,
                    result: Ok(ended_screen(ExitReason::Exited(1))),
                },
            ),
            cx,
        );
        assert_shows_output(model, pane, ExitReason::Exited(1), &requests, cx);
    });
}

#[muxy_ui::test]
fn a_shell_killed_while_the_app_was_closed_keeps_its_pane_unless_the_server_restarted(
    cx: &mut TestAppContext,
) {
    for ended_this_run in [true, false] {
        let session = SessionId::new(42).expect("ID");
        let (state, pane) = one_pane(session);
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            drain_work(&requests);
            let reason = ExitReason::Signaled(9);
            model.receive(
                local(
                    1,
                    Update::EndReason {
                        pane,
                        session,
                        result: Ok(muxy_protocol::SavedScreen {
                            ended_this_run,
                            ..ended_screen(reason)
                        }),
                    },
                ),
                cx,
            );
            if ended_this_run {
                assert_shows_output(model, pane, reason, &requests, cx);
            } else {
                assert!(model.state.pane_tab(pane).is_none());
                assert!(model.active_pane().is_some());
            }
        });
    }
}

#[muxy_ui::test]
fn a_kept_pane_is_not_replaced_after_the_app_relaunches(cx: &mut TestAppContext) {
    let (mut state, pane) = one_pane(SessionId::new(42).expect("ID"));
    state
        .set_pane_failure(pane, ExitReason::Signaled(9))
        .expect("failure");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        assert!(model.state.pane_tab(pane).is_some());
        let work = drain_work(&requests);
        assert!(
            !work
                .iter()
                .any(|work| matches!(work, Work::ReadEndReason { .. } | Work::Attach { .. }))
        );
        assert!(
            work.iter()
                .any(|work| matches!(work, Work::ReadSaved { .. }))
        );
    });
}

#[muxy_ui::test]
fn a_program_that_fails_before_it_is_shown_keeps_its_pane(cx: &mut TestAppContext) {
    for (reason, created) in FAILURES.into_iter().zip([true, false]) {
        let (boot, requests) = stub_boot(state_with_project());
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            model.new_tab(cx);
            let pane = model.active_pane().expect("pane");
            let session = SessionId::new(42).expect("ID");
            model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
            drain_work(&requests);
            model.receive(
                local(
                    1,
                    Update::AttachFailed {
                        pane,
                        session: Some(session),
                        created,
                        error: missing_session_error(),
                    },
                ),
                cx,
            );
            model.receive(
                local(
                    1,
                    Update::Event(ClientEvent::SessionEnded { session, reason }),
                ),
                cx,
            );
            model.receive(
                local(
                    1,
                    Update::EndReason {
                        pane,
                        session,
                        result: Err(muxy_client::ClientError::Timeout),
                    },
                ),
                cx,
            );
            assert_shows_output(model, pane, reason, &requests, cx);
        });
    }
}

#[muxy_ui::test]
fn a_program_that_fails_while_its_pane_attaches_shows_its_output(cx: &mut TestAppContext) {
    let session = SessionId::new(42).expect("ID");
    let (state, pane) = one_pane(session);
    let home = project_id(&state);
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let info = SessionInfo {
            project: home,
            id: session,
            directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
        };
        model.receive(local(1, Update::Connected(vec![info])), cx);
        acknowledge_catalog(model, cx);
        model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
        assert!(
            drain_work(&requests)
                .iter()
                .any(|work| matches!(work, Work::Attach { .. }))
        );
        let reason = ExitReason::Exited(1);
        model.receive(
            local(
                1,
                Update::Event(ClientEvent::SessionEnded { session, reason }),
            ),
            cx,
        );
        model.receive(
            local(
                1,
                Update::AttachFailed {
                    pane,
                    session: Some(session),
                    created: false,
                    error: missing_session_error(),
                },
            ),
            cx,
        );
        assert_shows_output(model, pane, reason, &requests, cx);
    });
}

#[muxy_ui::test]
fn a_failed_quick_terminal_stays_through_a_reconnect(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let pane = model.state.ensure_quick_terminal();
        let session = SessionId::new(42).expect("ID");
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        model.receive(
            local(
                1,
                Update::Event(ClientEvent::SessionEnded {
                    session,
                    reason: ExitReason::Exited(1),
                }),
            ),
            cx,
        );
        assert!(model.state.quick_terminal().is_some());
        model.receive(local(1, Update::Event(ClientEvent::Disconnected)), cx);
        model.connect(cx);
        connect_local(model, cx);
        assert_eq!(model.state.quick_terminal().map(|pane| pane.id), Some(pane));
    });
}

#[muxy_ui::test]
fn a_quick_terminal_that_failed_while_the_app_was_closed_stays(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let pane = state.ensure_quick_terminal();
    let session = SessionId::new(42).expect("ID");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        assert!(
            drain_work(&requests).iter().any(
                |work| matches!(work, Work::ReadEndReason { pane: asked, .. } if *asked == pane)
            )
        );
        let reason = ExitReason::Exited(1);
        model.receive(
            local(
                1,
                Update::EndReason {
                    pane,
                    session,
                    result: Ok(ended_screen(reason)),
                },
            ),
            cx,
        );
        assert_eq!(
            model.state.quick_terminal().and_then(|pane| pane.failure),
            Some(reason)
        );
        assert_eq!(model.unowned_quick_session(), None);
    });
}
