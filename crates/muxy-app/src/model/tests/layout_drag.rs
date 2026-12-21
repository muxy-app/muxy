use super::*;
use muxy_app_core::Direction;
use muxy_ui::runtime::{self, Bounds, MouseButton, Point, point};

mod docking;
mod feedback;

fn state() -> (AppState, [TabId; 2], [PaneId; 4]) {
    let mut state = state_with_project();
    let a = state.open_terminal_tab(project_id(&state)).expect("tab");
    let first = state.window().active_pane.expect("pane");
    let second = state.split_pane(first, Direction::Right).expect("split");
    let third = state.split_pane(second, Direction::Down).expect("split");
    let b = state.open_terminal_tab(project_id(&state)).expect("tab");
    let fourth = state.window().active_pane.expect("pane");
    for (index, pane) in [first, second, third, fourth].iter().enumerate() {
        state
            .set_pane_session(*pane, SessionId::new(200 + index as u64))
            .expect("session");
    }
    state.select_tab(project_id(&state), a).expect("select");
    (state, [a, b], [first, second, third, fourth])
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

fn pointer(cx: &mut VisualTestContext, position: Point<runtime::Pixels>, pressed: bool) {
    cx.simulate_event(runtime::MouseMoveEvent {
        position,
        pressed_button: pressed.then_some(MouseButton::Left),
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

fn pane_bounds(
    view: &Entity<AppModel>,
    pane: PaneId,
    cx: &mut VisualTestContext,
) -> Bounds<runtime::Pixels> {
    view.read_with(cx, |model, _| assert!(model.grids.contains_key(&pane)));
    cx.debug_bounds(format!("pane-{pane}").leak())
        .expect("pane bounds")
}

#[muxy_ui::test]
fn dismissing_an_error_toast_over_a_pane_handle_does_not_grab_the_pane(cx: &mut TestAppContext) {
    let (mut state, _, [_, b, _, _]) = state();
    state
        .set_pane_title(b, "a pane title long enough to reach under the toast")
        .expect("title");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.fail("Could not open link".into(), cx));
    redraw(cx);
    let close = cx
        .debug_bounds("dismiss-workspace-toast")
        .expect("close button");
    let handle = cx
        .debug_bounds(format!("pane-handle-{b}").leak())
        .expect("handle");
    assert!(handle.contains(&close.center()));
    press(cx, close.center(), false);
    release(cx, close.center());
    view.read_with(cx, |model, _| {
        assert_eq!(model.visible_banner(), None);
        assert!(!model.layout_drag_pending());
    });
}

#[muxy_ui::test]
fn command_pressing_a_toast_over_a_pane_does_not_start_a_pane_drag(cx: &mut TestAppContext) {
    let (state, _, [_, b, _, _]) = state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.fail("Could not open link".into(), cx));
    redraw(cx);
    let toast = cx.debug_bounds("workspace-toast").expect("toast");
    let pane = cx
        .debug_bounds(format!("pane-header-{b}").leak())
        .expect("header");
    let at = point(pane.left() + px(8.0), toast.bottom() - px(4.0));
    assert!(toast.contains(&at));
    press(cx, at, true);
    assert!(!view.read_with(cx, |model, _| model.layout_drag_pending()));
}
