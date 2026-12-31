use super::*;
use muxy_app_core::{Direction, TabPlace};
use muxy_ui::runtime::{self, MouseButton, Point, point, px};

use crate::model::tab_windows::Surface;

fn listed(model: &AppModel, project: ProjectId) -> Vec<TabId> {
    model
        .state
        .project(project)
        .map_or_default(|project| project.listed_tabs().map(|tab| tab.id).collect())
}

fn windows(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| cx.windows().len())
}

#[muxy_ui::test]
fn a_tab_moves_into_its_own_window_and_back(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    assert_eq!(windows(cx), 1);
    view.update(cx, |model, cx| model.move_tab_to_window(b, None, None, cx));
    cx.run_until_parked();
    assert_eq!(windows(cx), 2);
    let id = view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home), [a]);
        assert_eq!(model.main_visible_tabs(), [a]);
        assert_eq!(model.active_tab(), Some(b));
        let (_, tab, window) = model.state.tab_windows().next().expect("tab window");
        assert_eq!(tab.id, b);
        assert!(model.tab_windows.handle(window.id).is_some());
        window.id
    });
    view.update(cx, |model, cx| model.return_tab_window(id, None, cx));
    cx.run_until_parked();
    assert_eq!(windows(cx), 1);
    view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home), [a, b]);
        assert_eq!(model.active_tab(), Some(b));
        assert!(model.tab_windows.handle(id).is_none());
    });
}

#[muxy_ui::test]
fn a_tab_window_answers_for_its_own_tab_and_pane(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let main_pane = state.window().active_pane.expect("pane");
    let b = state.open_terminal_tab(home).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.move_tab_to_window(b, None, None, cx));
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        let pane = model.tab(b).expect("tab").panes[0].id;
        model.enter_surface(Surface::Tab(id));
        assert_eq!(model.active_tab(), Some(b));
        assert_eq!(model.active_pane(), Some(pane));
        assert_eq!(model.visible_tabs(), [b]);
        model.split_pane(Direction::Right, cx);
        let split = model.active_pane().expect("split");
        assert_ne!(split, pane);
        assert_eq!(model.tab(b).expect("tab").panes.len(), 2);
        model.enter_surface(Surface::Main);
        assert_eq!(model.active_tab(), Some(a));
        assert_eq!(model.active_pane(), Some(main_pane));
        assert!(model.attached_panes().contains(&split));
        assert!(model.attached_panes().contains(&main_pane));
    });
}

#[muxy_ui::test]
fn closing_a_tab_window_closes_its_tab(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.move_tab_to_window(b, None, None, cx));
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        model.close_tab_window(id, cx);
    });
    cx.run_until_parked();
    assert_eq!(windows(cx), 1);
    view.read_with(cx, |model, _| {
        assert!(model.tab(b).is_none());
        assert_eq!(listed(model, home), [a]);
    });
}

#[muxy_ui::test]
fn terminals_change_project_only_on_servers_that_can_follow(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("select");
    let a = state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(91).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let before = model.state.clone();
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        assert_eq!(model.state, before);
        assert!(model.error.is_some());
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        assert_eq!(listed(model, other), [a]);
        assert_eq!(listed(model, home), []);
        assert_eq!(model.state.current_project_id(), Some(other));
        assert!(requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::MoveSession(moved, project) if moved == session && project == other
        )));
    });
}

#[muxy_ui::test]
fn pane_menu_moves_a_pane_into_a_new_tab(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let first = state.window().active_pane.expect("pane");
    let second = state.split_pane(first, Direction::Right).expect("split");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.move_pane_to_new_tab(second, TabPlace::end(home), cx);
        let tabs = listed(model, home);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0], a);
        assert_eq!(model.tab(tabs[1]).expect("tab").layout.leaves(), [second]);
        assert_eq!(model.active_pane(), Some(second));
    });
}

fn press(cx: &mut VisualTestContext, position: Point<runtime::Pixels>, command: bool) {
    cx.simulate_event(runtime::MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        modifiers: Modifiers {
            platform: command,
            ..Default::default()
        },
        ..Default::default()
    });
    cx.run_until_parked();
}

fn pointer(cx: &mut VisualTestContext, position: Point<runtime::Pixels>) {
    cx.simulate_event(runtime::MouseMoveEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        ..Default::default()
    });
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, position: Point<runtime::Pixels>) {
    cx.simulate_event(runtime::MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn dragging_a_pane_onto_a_tab_cell_makes_it_a_tab_beside_that_tab(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let first = state.window().active_pane.expect("pane");
    let second = state.split_pane(first, Direction::Right).expect("split");
    let b = state.open_terminal_tab(home).expect("tab");
    state.select_tab(home, a).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let pane = cx
        .debug_bounds(format!("pane-{second}").leak())
        .expect("pane bounds");
    let cell = cx.debug_bounds("tab-cell-1").expect("tab cell");
    press(cx, pane.center(), true);
    pointer(cx, pane.center() + point(px(12.0), px(0.0)));
    let target = point(cell.left() + px(4.0), cell.center().y);
    pointer(cx, target);
    view.read_with(cx, |model, _| {
        assert!(matches!(
            model.move_drag.target(),
            Some(crate::views::move_drag::Target::Place(TabPlace {
                project,
                before: Some(before),
            })) if project == home && before == b
        ));
    });
    release(cx, target);
    view.read_with(cx, |model, _| {
        let tabs = listed(model, home);
        assert_eq!(tabs.len(), 3);
        assert_eq!([tabs[0], tabs[2]], [a, b]);
        assert_eq!(model.tab(tabs[1]).expect("tab").layout.leaves(), [second]);
        assert_eq!(model.tab(a).expect("tab").layout.leaves(), [first]);
        assert!(model.move_drag.target().is_none());
    });
}

#[muxy_ui::test]
fn dragging_a_tab_out_of_the_window_opens_it_in_its_own(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let cell = cx.debug_bounds("tab-cell-1").expect("tab cell");
    press(cx, cell.center(), false);
    pointer(cx, cell.center() + point(px(0.0), px(12.0)));
    let outside = point(px(-40.0), px(-40.0));
    pointer(cx, outside);
    release(cx, outside);
    assert_eq!(windows(cx), 2);
    view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home), [a]);
        assert!(model.tab(b).is_some_and(muxy_app_core::Tab::detached));
    });
}

#[muxy_ui::test]
fn a_move_the_server_refuses_puts_the_terminal_back(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("select");
    let a = state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(93).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        assert_eq!(model.state.pane_project(pane).map(|p| p.id), Some(other));
        model.session_moved(
            ServerId::local(),
            session,
            Err(muxy_client::ClientError::Disconnected),
            cx,
        );
        assert_eq!(model.state.pane_project(pane).map(|p| p.id), Some(other));
        assert!(
            model
                .state
                .pending_session_move(ServerId::local(), session)
                .is_some()
        );
        model.move_tab_to_place(a, TabPlace::end(home), cx);
        assert_eq!(model.state.pane_project(pane).map(|p| p.id), Some(other));
        model.resend_session_move(
            muxy_app_core::SessionMove {
                server: ServerId::local(),
                session,
                project: other,
            },
            home,
            cx,
        );
        model.session_moved(
            ServerId::local(),
            session,
            Err(muxy_client::ClientError::Invalid(
                muxy_protocol::ErrorCode::UnknownProject,
            )),
            cx,
        );
        assert_eq!(model.state.pane_project(pane).map(|p| p.id), Some(home));
        assert_eq!(listed(model, other), []);
        assert!(
            model
                .state
                .pending_session_move(ServerId::local(), session)
                .is_none()
        );
    });
}

#[muxy_ui::test]
fn a_terminal_still_starting_keeps_its_project(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("select");
    let a = state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        model.pending.insert(pane, ServerId::local());
        let before = model.state.clone();
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        assert_eq!(model.state, before);
        assert!(model.error.is_some());
        model.move_tab_to_window(a, None, None, cx);
        assert!(model.tab(a).is_some_and(muxy_app_core::Tab::detached));
    });
}

#[muxy_ui::test]
fn a_terminal_two_panes_show_moves_only_with_both(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("select");
    let a = state.open_terminal_tab(home).expect("tab");
    let first = state.window().active_pane.expect("pane");
    let second = state.split_pane(first, Direction::Right).expect("split");
    let session = SessionId::new(95).expect("session");
    for pane in [first, second] {
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        let before = model.state.clone();
        model.move_pane_to_new_tab(second, TabPlace::end(other), cx);
        assert_eq!(model.state, before);
        assert!(model.error.is_some());
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        assert_eq!(listed(model, other), [a]);
    });
}

#[muxy_ui::test]
fn a_terminal_moves_again_only_once_its_server_answered(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("select");
    let a = state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(97).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        let moved = model.state.clone();
        model.move_tab_to_place(a, TabPlace::end(home), cx);
        assert_eq!(model.state, moved);
        model.session_moved(ServerId::local(), session, Ok(()), cx);
        model.move_tab_to_place(a, TabPlace::end(home), cx);
        assert_eq!(listed(model, home), [a]);
    });
}

#[muxy_ui::test]
fn a_move_whose_answer_timed_out_is_sent_again_once(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("select");
    let a = state.open_terminal_tab(home).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let session = SessionId::new(99).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("session");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.servers.local.features = vec![muxy_protocol::Feature::SESSION_MOVE];
        model.move_tab_to_place(a, TabPlace::end(other), cx);
        let sent = |requests: &std::sync::mpsc::Receiver<(u64, Work)>| {
            requests
                .try_iter()
                .filter(|(_, work)| matches!(work, Work::MoveSession(id, _) if *id == session))
                .count()
        };
        assert_eq!(sent(&requests), 1);
        model.session_moved(
            ServerId::local(),
            session,
            Err(muxy_client::ClientError::Timeout),
            cx,
        );
        assert_eq!(sent(&requests), 1);
        model.session_moved(
            ServerId::local(),
            session,
            Err(muxy_client::ClientError::Timeout),
            cx,
        );
        assert_eq!(sent(&requests), 0);
        assert_eq!(model.state.pane_project(pane).map(|p| p.id), Some(other));
        assert!(
            model
                .state
                .pending_session_move(ServerId::local(), session)
                .is_some()
        );
    });
}

#[muxy_ui::test]
fn a_detached_window_moves_from_its_empty_header_and_drags_only_from_its_title_handle(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.move_tab_to_window(b, None, None, cx));
    cx.run_until_parked();
    let (id, pane) = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        (id, model.tab(b).expect("tab").panes[0].id)
    });
    let handle = view.read_with(cx, |model, _| model.tab_windows.handle(id).expect("handle"));
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    window.run_until_parked();

    for split in [false, true] {
        if split {
            view.update(&mut window, |model, cx| {
                model.enter_surface(Surface::Tab(id));
                model.focus_pane(pane, cx);
                model.split_pane(Direction::Right, cx);
            });
            window.run_until_parked();
        }
        let title = window
            .debug_bounds(format!("pane-handle-{pane}").leak())
            .expect("title");
        let empty = point(title.right() + px(16.0), title.center().y);
        let moves = view.read_with(&window, |model, _| model.window_moves_begun);
        press(&mut window, empty, false);
        pointer(&mut window, empty + point(px(16.0), px(16.0)));
        view.read_with(&window, |model, _| {
            assert_eq!(model.window_moves_begun, moves + 1);
            assert!(!model.layout_drag_pending());
            assert_eq!(model.move_drag.lifted(), None);
            assert_eq!(model.move_drag.target(), None);
        });
        release(&mut window, empty + point(px(16.0), px(16.0)));

        let moves = view.read_with(&window, |model, _| model.window_moves_begun);
        press(&mut window, title.center(), false);
        pointer(&mut window, title.center() + point(px(12.0), px(0.0)));
        view.read_with(&window, |model, _| {
            assert_eq!(model.window_moves_begun, moves);
            assert!(model.layout_drag_pending());
            assert_eq!(
                model.move_drag.lifted(),
                Some(crate::views::move_drag::Moving::Pane(pane))
            );
        });
        release(&mut window, title.center());
        view.read_with(&window, |model, _| {
            assert!(!model.layout_drag_pending());
            assert_eq!(model.move_drag.lifted(), None);
        });
    }
    view.read_with(&window, |model, _| {
        assert_eq!(model.tab(b).expect("tab").panes.len(), 2);
    });
}

#[muxy_ui::test]
fn dragging_a_pane_out_to_detach_works_from_its_title_handle_not_empty_header(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let a = state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let pane = state
        .project(home)
        .expect("project")
        .tabs
        .iter()
        .find(|tab| tab.id == b)
        .expect("tab")
        .panes[0]
        .id;
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let handle = cx
        .debug_bounds(format!("pane-handle-{pane}").leak())
        .expect("handle");
    let empty = point(handle.right() + px(16.0), handle.center().y);
    let outside = point(px(-40.0), px(-40.0));

    press(cx, empty, false);
    pointer(cx, outside);
    view.read_with(cx, |model, _| {
        assert!(!model.layout_drag_pending());
        assert_eq!(model.move_drag.lifted(), None);
        assert_eq!(model.move_drag.target(), None);
    });
    release(cx, outside);
    assert_eq!(windows(cx), 1);
    view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home), [a, b]);
        assert!(model.tab(b).is_some_and(|tab| !tab.detached()));
    });

    press(cx, handle.center(), false);
    pointer(cx, handle.center() + point(px(12.0), px(0.0)));
    pointer(cx, outside);
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.move_drag.target(),
            Some(crate::views::move_drag::Target::NewWindow)
        );
    });
    release(cx, outside);
    assert_eq!(windows(cx), 2);
    view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home), [a]);
        assert!(model.tab(b).is_some_and(muxy_app_core::Tab::detached));
    });
}

#[muxy_ui::test]
fn dragging_a_detached_windows_titlebar_moves_it_without_reattach_feedback(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.pane_headers = false;
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.move_tab_to_window(b, None, None, cx));
    cx.run_until_parked();
    let id = view.read_with(cx, |model, _| {
        model.state.tab_windows().next().expect("window").2.id
    });
    let handle = view.read_with(cx, |model, _| model.tab_windows.handle(id).expect("handle"));
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    window.run_until_parked();
    let bar = window
        .debug_bounds("tab-window-titlebar")
        .expect("titlebar");
    let moves = view.read_with(&window, |model, _| model.window_moves_begun);
    press(&mut window, bar.center(), false);
    pointer(&mut window, bar.center() + point(px(20.0), px(20.0)));
    view.read_with(&window, |model, _| {
        assert_eq!(model.window_moves_begun, moves + 1);
        assert!(!model.layout_drag_pending());
        assert_eq!(model.move_drag.lifted(), None);
        assert_eq!(model.move_drag.target(), None);
    });
    release(&mut window, bar.center() + point(px(20.0), px(20.0)));
}

#[muxy_ui::test]
fn shell_drag_split_ignores_other_windows_and_ends_on_lost_release(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    let tab = state.open_terminal_tab(project).expect("tab");
    let other = state.open_terminal_tab(project).expect("detached");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.move_tab_to_window(other, None, None, cx);
        model.enter_surface(Surface::Main);
        model.split_pane(Direction::Right, cx);
    });
    cx.run_until_parked();
    let (handle, divider) = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        let bounds = model.layout_drag.geometry.get(tab).expect("main tab").0;
        (
            model.tab_windows.handle(id).expect("handle"),
            bounds.center(),
        )
    });
    let mut second = VisualTestContext::from_window(handle.into(), cx);
    press(cx, divider, false);
    assert!(view.read_with(cx, |model, _| model.split_resize.active()));
    release(&mut second, divider);
    assert!(view.read_with(cx, |model, _| model.split_resize.active()));
    cx.simulate_event(runtime::MouseMoveEvent {
        position: divider,
        pressed_button: None,
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(!view.read_with(cx, |model, _| model.split_resize.active()));
    let before = view.read_with(cx, |model, _| model.tab(tab).expect("tab").layout.clone());
    pointer(cx, divider + point(px(40.), px(0.)));
    release(cx, divider);
    view.read_with(cx, |model, _| {
        assert_eq!(model.tab(tab).expect("tab").layout, before);
    });
}

#[cfg(target_os = "macos")]
#[muxy_ui::test]
fn dividers_claim_their_presses_in_every_window(cx: &mut TestAppContext) {
    fn divider_takes_press(cx: &mut VisualTestContext, selector: &'static str) -> bool {
        let grip = cx.debug_bounds(selector).expect("divider");
        let beside_scroll_bar = grip.center() - point(px(3.), px(3.));
        cx.simulate_mouse_move(beside_scroll_bar, None, Modifiers::none());
        let window = cx.update(|window, _| window.window_handle().window_id());
        muxy_ui::press_area::takes_press(window, beside_scroll_bar)
    }

    let mut state = state_with_project();
    let project = project_id(&state);
    let [main, detached] = [(); 2].map(|()| {
        let tab = state.open_terminal_tab(project).expect("tab");
        let pane = state.window().active_pane.expect("pane");
        state.split_pane(pane, Direction::Right).expect("split");
        tab
    });
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.move_tab_to_window(detached, None, None, cx);
        model.enter_surface(Surface::Main);
        model.select_tab(main, cx);
    });
    cx.run_until_parked();
    let handle = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        model.tab_windows.handle(id).expect("handle")
    });
    let mut second = VisualTestContext::from_window(handle.into(), cx);
    assert!(divider_takes_press(cx, "split-divider-[]"));
    assert!(divider_takes_press(&mut second, "split-divider-[]"));
}

#[derive(Clone, Copy)]
enum ResizeEnd {
    MainDeactivated,
    DetachedDeactivated,
    DetachedClosed,
}

fn abandon_resize(cx: &mut TestAppContext, end: ResizeEnd) {
    let mut state = state_with_project();
    let project = project_id(&state);
    let main = state.open_terminal_tab(project).expect("main");
    let a = state.window().active_pane.expect("main pane");
    let detached = state.open_terminal_tab(project).expect("detached");
    let b = state.window().active_pane.expect("detached pane");
    let (resized, split, grabbed, pane) = match end {
        ResizeEnd::MainDeactivated => (main, a, detached, b),
        ResizeEnd::DetachedDeactivated | ResizeEnd::DetachedClosed => (detached, b, main, a),
    };
    state.split_pane(split, Direction::Right).expect("split");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.move_tab_to_window(detached, None, None, cx);
    });
    cx.run_until_parked();
    let handle = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        model.tab_windows.handle(id).expect("handle")
    });
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let (source, other) = if resized == main {
        (cx, &mut window)
    } else {
        (&mut window, cx)
    };
    source.update(|window, _| window.activate_window());
    source.run_until_parked();
    let (divider, original) = view.read_with(source, |model, _| {
        (
            model
                .layout_drag
                .geometry
                .get(resized)
                .expect("split tab")
                .0
                .center(),
            model.tab(resized).expect("tab").layout.clone(),
        )
    });
    press(source, divider, false);
    pointer(source, divider + point(px(44.), px(0.)));
    let changed = view.read_with(source, |model, _| {
        assert!(model.split_resize.active());
        model.tab(resized).expect("tab").layout.clone()
    });
    assert_ne!(original, changed);
    match end {
        ResizeEnd::MainDeactivated | ResizeEnd::DetachedDeactivated => source.deactivate_window(),
        ResizeEnd::DetachedClosed => source.update(|window, _| window.remove_window()),
    }
    other.update(|window, _| window.activate_window());
    other.run_until_parked();
    let start = view.read_with(other, |model, _| {
        model
            .layout_drag
            .geometry
            .get(grabbed)
            .expect("other tab")
            .0
            .center()
    });
    other.simulate_mouse_move(start, None, Modifiers::none());
    press(other, start, true);
    pointer(other, start + point(px(24.), px(0.)));
    view.read_with(other, |model, _| {
        assert_eq!(
            model.move_drag.lifted(),
            Some(crate::views::move_drag::Moving::Pane(pane))
        );
        assert!(!model.split_resize.active());
        let saved = store::load(&model.path).expect("saved resize");
        let tab = first_project(&saved)
            .tabs
            .iter()
            .find(|tab| tab.id == resized)
            .expect("saved tab");
        assert_eq!(tab.layout, changed);
    });
    other.simulate_keystrokes("escape");
}

#[muxy_ui::test]
fn shell_drag_deactivation_saves_the_resize_and_frees_the_other_window(cx: &mut TestAppContext) {
    abandon_resize(cx, ResizeEnd::MainDeactivated);
    abandon_resize(cx, ResizeEnd::DetachedDeactivated);
}

#[muxy_ui::test]
fn shell_drag_closing_the_resizing_window_frees_the_main_window(cx: &mut TestAppContext) {
    abandon_resize(cx, ResizeEnd::DetachedClosed);
}

#[muxy_ui::test]
fn shell_drag_another_windows_deactivation_preserves_the_resize_until_release(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let project = project_id(&state);
    let main = state.open_terminal_tab(project).expect("main");
    let pane = state.window().active_pane.expect("main pane");
    state.split_pane(pane, Direction::Right).expect("split");
    let detached = state.open_terminal_tab(project).expect("detached");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.move_tab_to_window(detached, None, None, cx);
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let (other, divider) = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        let bounds = model.layout_drag.geometry.get(main).expect("main tab").0;
        (id, bounds.center())
    });
    press(cx, divider, false);
    pointer(cx, divider + point(px(24.), px(0.)));
    let first = view.update(cx, |model, cx| {
        assert!(model.split_resize.active());
        model.tab_window_activated(other, false, cx);
        model.tab(main).expect("main").layout.clone()
    });
    let end = divider + point(px(64.), px(0.));
    pointer(cx, end);
    release(cx, end);
    view.read_with(cx, |model, _| {
        assert!(!model.split_resize.active());
        let final_layout = &model.tab(main).expect("main").layout;
        assert_ne!(&first, final_layout);
        let saved = store::load(&model.path).expect("saved resize");
        let tab = first_project(&saved)
            .tabs
            .iter()
            .find(|tab| tab.id == main)
            .expect("saved main");
        assert_eq!(&tab.layout, final_layout);
    });
}

#[muxy_ui::test]
fn a_menu_closed_in_a_tab_window_hands_the_keyboard_back_to_its_pane(cx: &mut TestAppContext) {
    use crate::views::menu::{Command, Item};

    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let main = state.window().active_pane.expect("pane");
    let b = state.open_terminal_tab(home).expect("tab");
    let detached = state.window().active_pane.expect("pane");
    for (index, pane) in [main, detached].into_iter().enumerate() {
        state
            .set_pane_session(pane, SessionId::new(100 + index as u64))
            .expect("session");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        attach_panes(model, &[main, detached], cx);
        model.move_tab_to_window(b, None, None, cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.enter_surface(Surface::Main);
        model.focus_pane(main, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("a");
    let id = view.read_with(cx, |model, _| {
        model.state.pane_window(detached).expect("window")
    });
    let handle = view.read_with(cx, |model, _| model.tab_windows.handle(id).expect("handle"));
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    view.update(&mut window, |model, cx| {
        model.enter_surface(Surface::Tab(id));
        model.tab_windows.request_focus(id);
        cx.notify();
    });
    window.run_until_parked();
    let focused = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            let model = view.read(cx);
            let terminal = model.terminal(&detached).expect("terminal");
            terminal.view.read(cx).focus.is_focused(window)
        })
    };
    assert!(focused(&mut window));
    window.update(|window, cx| {
        view.update(cx, |model, cx| {
            let item = Item::action("Item", Command::SelectWorkspace(None));
            model.open_menu(vec![item], point(px(40.0), px(40.0)), window, cx);
        });
    });
    window.run_until_parked();
    assert!(!focused(&mut window));
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(view.read_with(&window, |model, _| model.overlay.is_none()));
    assert!(focused(&mut window));
}

#[cfg(not(windows))]
#[muxy_ui::test]
fn the_servers_popover_opened_from_a_tab_window_belongs_to_the_main_window(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let b = state.open_terminal_tab(home).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1200.0), px(1000.0)));
    view.update(cx, |model, cx| {
        model.appearance.sidebar_footer_visible = false;
        model.move_tab_to_window(b, None, None, cx);
    });
    cx.run_until_parked();
    let handle = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        model.tab_windows.handle(id).expect("handle")
    });
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    window.simulate_resize(size(px(700.0), px(400.0)));
    window.update(|window, _| window.activate_window());
    window.run_until_parked();
    window.dispatch_action(crate::views::workspace::ShowServersPopover);
    window.run_until_parked();
    cx.update(|window, cx| {
        let model = view.read(cx);
        assert!(matches!(model.overlay, Some(Overlay::RemoteServers)));
        assert!(window.is_window_active());
        assert!(model.overlay_focus.is_focused(window));
    });
    let popover = cx.debug_bounds("remote-servers-popover").expect("shown");
    assert!(popover.bottom() > px(900.0), "at the main window's foot");
}
