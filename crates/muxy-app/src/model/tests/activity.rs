use super::*;
use muxy_core::capability::Feature;
use muxy_protocol::{ActivityEvent, ActivityKind, ActivitySnapshot, AgentProvider};
use muxy_ui::notifications::{Failure, SimulatedNotifications};

fn simulate_notifications(
    model: &mut AppModel,
    cx: &mut Context<AppModel>,
) -> SimulatedNotifications {
    let (notifications, opened, simulated) = SimulatedNotifications::start();
    model.capabilities.set(
        Feature::Notifications,
        crate::model::capabilities::from_ui(notifications.capability()),
    );
    model.notifications = notifications;
    AppModel::follow_notifications(opened, cx);
    simulated
}

fn completed(id: u64, session: SessionId, project: ProjectId) -> ActivityEvent {
    ActivityEvent {
        id,
        session,
        project,
        provider: AgentProvider::Codex,
        kind: ActivityKind::Completed,
        read: false,
        timestamp: 0,
    }
}

fn claims(requests: &std::sync::mpsc::Receiver<(u64, Work)>) -> Vec<Vec<u64>> {
    requests
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::ClaimActivity(ids) => Some(ids),
            _ => None,
        })
        .collect()
}

#[muxy_ui::test]
fn alerts_are_claimed_shown_and_cleared_only_with_a_notification_service(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(42).expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let simulated = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.window_active = false;
        model.receive_attached(ServerId::local(), pane, session, attachment(), true, cx);
        model.servers.local.activity.loaded = true;
        assert!(!model.capabilities.has_backend(Feature::Notifications));
        let mut snapshot = ActivitySnapshot {
            events: vec![completed(1, session, home)],
            ..ActivitySnapshot::default()
        };
        model.receive_activity(ServerId::local(), Ok(snapshot.clone()), cx);
        assert!(
            claims(&requests).is_empty(),
            "an app that cannot notify leaves the alert to another client"
        );
        assert_eq!(model.servers.local.activity.snapshot.events.len(), 1);

        let simulated = simulate_notifications(model, cx);
        snapshot.events.push(completed(2, session, home));
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
        assert_eq!(claims(&requests), vec![vec![2]]);
        model.deliver_activity(ServerId::local(), Ok(vec![2]));
        assert_eq!(simulated.visible(), vec!["2".to_owned()]);
        simulated
    });
    simulated.open("2");
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(
            requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::AcknowledgeActivity(ids) if ids == vec![2])),
            "opening a notification reads its alert"
        );
        model.activity_acknowledged(ServerId::local(), &[2], Ok(()), cx);
        assert_eq!(simulated.visible(), Vec::<String>::new());
    });
}

#[muxy_ui::test]
fn detached_sessions_do_not_claim_alerts_or_reopen_from_notification_clicks(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(42).expect("session");
    let sibling = state.split_pane(pane, Direction::Right).expect("split");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        simulate_notifications(model, cx);
        model.servers.local.connection = ConnectionState::Ready;
        model.window_active = false;
        assert_eq!(model.servers.local.activity.pane_sessions, []);
        model.receive_attached(ServerId::local(), pane, session, attachment(), true, cx);
        model.receive_attached(ServerId::local(), sibling, session, attachment(), false, cx);
        model.servers.local.activity.loaded = true;
        let mut snapshot = ActivitySnapshot {
            events: [42, 99]
                .into_iter()
                .map(|id| ActivityEvent {
                    id,
                    session: SessionId::new(id).expect("session"),
                    project: home,
                    provider: AgentProvider::Codex,
                    kind: ActivityKind::Completed,
                    read: false,
                    timestamp: 0,
                })
                .collect(),
            ..ActivitySnapshot::default()
        };
        model.receive_activity(ServerId::local(), Ok(snapshot.clone()), cx);
        assert_eq!(
            model.servers.local.activity.pane_sessions,
            vec![session],
            "track ownership before delivering alerts"
        );
        let claims: Vec<_> = requests
            .try_iter()
            .filter_map(|(_, work)| match work {
                Work::ClaimActivity(ids) => Some(ids),
                _ => None,
            })
            .collect();
        assert_eq!(
            claims,
            vec![vec![42]],
            "only an open pane can claim an alert"
        );
        model.detach_terminal(pane, cx);
        snapshot.events[0].id = 100;
        model.receive_activity(ServerId::local(), Ok(snapshot.clone()), cx);
        assert!(
            requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::ClaimActivity(ids) if ids == vec![100])),
            "the remaining pane still owns the session's alerts"
        );
        model.detach_terminal(sibling, cx);
        assert_eq!(first_project(&model.state).tabs, []);
        model.navigate_activity(ServerId::local(), 100, cx);
        assert!(
            first_project(&model.state).tabs.is_empty(),
            "stale clicks cannot reopen detached panes"
        );
        snapshot.events[0].id = 101;
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::ClaimActivity(_)))
        );
    });
}

#[muxy_ui::test]
fn alerts_are_left_to_another_client_while_the_system_refuses_notifications(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(42).expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let simulated = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.window_active = false;
        model.receive_attached(ServerId::local(), pane, session, attachment(), true, cx);
        model.servers.local.activity.loaded = true;
        simulate_notifications(model, cx)
    });
    let detail = "AccessDenied";
    simulated.report(Err(Failure::DesktopRefused(detail.into()).into()));
    cx.run_until_parked();
    let mut snapshot = ActivitySnapshot {
        events: vec![completed(1, session, home)],
        ..ActivitySnapshot::default()
    };
    view.update(cx, |model, cx| {
        assert!(model.capabilities.has_backend(Feature::Notifications));
        assert!(
            model
                .capabilities
                .reason(Feature::Notifications)
                .is_some_and(|reason| reason.contains(detail))
        );
        let _ = requests.try_iter().count();
        model.receive_activity(ServerId::local(), Ok(snapshot.clone()), cx);
        assert!(
            claims(&requests).is_empty(),
            "a client that may not notify leaves the alert to another"
        );
    });
    simulated.report(Ok(()));
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        snapshot.events.push(completed(2, session, home));
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
        assert_eq!(claims(&requests), vec![vec![2]]);
    });
}

#[muxy_ui::test]
fn opening_an_alert_raises_the_window_only_for_a_terminal_it_shows(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(42).expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let simulated = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.receive_attached(ServerId::local(), pane, session, attachment(), true, cx);
        model.servers.local.activity.loaded = true;
        let simulated = simulate_notifications(model, cx);
        let snapshot = ActivitySnapshot {
            events: vec![completed(1, session, home)],
            ..ActivitySnapshot::default()
        };
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
        simulated
    });
    let in_front = |cx: &mut VisualTestContext| cx.update(|window, _| window.is_window_active());
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(!in_front(cx));

    simulated.open("999");
    cx.run_until_parked();
    assert!(
        !in_front(cx),
        "an alert with no terminal in this window leaves it where it is"
    );

    simulated.open("1");
    cx.run_until_parked();
    assert!(in_front(cx));
}

#[muxy_ui::test]
fn the_dock_badge_counts_open_terminals_with_unseen_alerts(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let first_pane = state.window().active_pane.expect("pane");
    state.open_terminal_tab(home).expect("tab");
    let second_pane = state.window().active_pane.expect("pane");
    let first = SessionId::new(1).expect("session");
    let second = SessionId::new(2).expect("session");
    let detached = SessionId::new(3).expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let simulated = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.window_active = false;
        model.receive_attached(ServerId::local(), first_pane, first, attachment(), true, cx);
        model.receive_attached(
            ServerId::local(),
            second_pane,
            second,
            attachment(),
            true,
            cx,
        );
        model.servers.local.activity.loaded = true;
        let simulated = simulate_notifications(model, cx);
        let snapshot = ActivitySnapshot {
            events: vec![
                completed(1, first, home),
                completed(2, second, home),
                completed(3, detached, home),
            ],
            ..ActivitySnapshot::default()
        };
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
        simulated
    });
    cx.run_until_parked();
    assert_eq!(simulated.badged(), 2, "only open terminals count");

    view.update(cx, |model, cx| {
        model.window_active = true;
        model.acknowledge_focused_activity(cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        simulated.badged(),
        1,
        "the terminal being looked at is not waiting"
    );

    view.update(cx, |model, cx| {
        model.activity_acknowledged(ServerId::local(), &[2], Ok(()), cx);
        model.window_active = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(simulated.badged(), 1, "a read alert stays read");

    view.update(cx, |model, cx| {
        model.forget_session_activity(ServerId::local(), first, cx);
    });
    cx.run_until_parked();
    assert_eq!(simulated.badged(), 0, "an ended session is not waiting");
}

#[muxy_ui::test]
fn a_focused_quick_terminal_reads_its_alert(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let quick = state.prepare_quick_terminal().expect("quick terminal");
    let session = SessionId::new(42).expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let simulated = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.window_active = false;
        model.receive_attached(ServerId::local(), quick, session, attachment(), true, cx);
        model.servers.local.activity.loaded = true;
        let simulated = simulate_notifications(model, cx);
        let snapshot = ActivitySnapshot {
            events: vec![completed(1, session, home)],
            ..ActivitySnapshot::default()
        };
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
        simulated
    });
    cx.run_until_parked();
    assert_eq!(simulated.badged(), 1);

    let _ = requests.try_iter().count();
    view.update(cx, |model, cx| {
        model.quick.visible = true;
        model.quick_terminal_focus_changed(true, cx);
    });
    cx.run_until_parked();
    assert!(
        requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::AcknowledgeActivity(ids) if ids == vec![1]))
    );
    assert_eq!(simulated.badged(), 0);
}
