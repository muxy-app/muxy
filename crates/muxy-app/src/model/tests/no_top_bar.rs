use muxy_app_core::settings::{Appearance, SidebarView};
use muxy_app_core::{Direction, Pane, PaneContent};
use muxy_ui::runtime::{
    MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px, size,
};

use super::*;

const HEADER: f32 = 32.0;
const UNDER_THE_BUTTONS: f32 = 0.05;

fn state() -> (AppState, ProjectId, TabId) {
    let mut state = state_with_project();
    let project = state.current_project_id().expect("project");
    let tab = state.open_terminal_tab(project).expect("tab");
    (state, project, tab)
}

fn open(
    state: AppState,
    change: impl FnOnce(&mut Appearance),
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    boot.settings.appearance.sidebar_expanded = true;
    change(&mut boot.settings.appearance);
    let (view, cx) = launch(boot, cx);
    redraw(cx);
    redraw(cx);
    (view, cx)
}

fn bounds(cx: &mut VisualTestContext, selector: String) -> Option<runtime::Bounds<Pixels>> {
    cx.debug_bounds(selector.leak())
}

fn make_narrow(cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(800.0), px(600.0)));
    redraw(cx);
    redraw(cx);
}

fn content_top(cx: &mut VisualTestContext) -> Pixels {
    cx.debug_bounds("workspace-content").expect("content").top()
}

#[muxy_ui::test]
fn only_the_tab_view_without_the_setting_and_groups_has_no_bar(cx: &mut TestAppContext) {
    let (state, project, first) = state();
    let (view, cx) = open(state, |_| (), cx);
    let bare = cx.debug_bounds("workspace-content").expect("content");
    assert_eq!(bare.top(), px(0.0));
    for change in [
        (|model: &mut AppModel| model.appearance.tab_view_top_bar = true) as fn(&mut AppModel),
        |model| {
            model.appearance.tab_view_top_bar = false;
            model.appearance.sidebar_view = SidebarView::Projects;
        },
    ] {
        view.update(cx, |model, cx| {
            change(model);
            cx.notify();
        });
        redraw(cx);
        assert!(content_top(cx) > px(0.0));
    }
    view.update(cx, |model, cx| {
        model.appearance.sidebar_view = SidebarView::Tabs;
        let second = model.state.open_terminal_tab(project).expect("tab");
        model
            .state
            .split_tab(second, first, Direction::Right)
            .expect("tab groups");
        cx.notify();
    });
    redraw(cx);
    assert!(content_top(cx) > px(0.0), "tab groups");
}

#[muxy_ui::test]
fn pane_headers_stay_clear_of_the_window_controls(cx: &mut TestAppContext) {
    for ratio in [0.5, UNDER_THE_BUTTONS] {
        let (mut state, _, tab) = state();
        let first = state.window().active_pane.expect("pane");
        let second = state.split_pane(first, Direction::Right).expect("split");
        state.set_ratio(tab, &[], ratio).expect("ratio");
        let (_view, cx) = open(state, |appearance| appearance.sidebar_expanded = false, cx);
        make_narrow(cx);
        let controls = cx.debug_bounds("titlebar-navigation").expect("controls");
        let covered = if ratio < 0.2 { second } else { first };
        let handle = bounds(cx, format!("pane-handle-{covered}")).expect("handle");
        assert!(handle.left() >= controls.right(), "{ratio}");
        if ratio > 0.2 {
            let header = bounds(cx, format!("pane-header-{second}")).expect("header");
            let handle = bounds(cx, format!("pane-handle-{second}")).expect("handle");
            assert!(handle.left() - header.left() < px(HEADER), "needs no room");
        }
    }
}

#[muxy_ui::test]
fn a_zoomed_pane_has_its_header_in_the_top_row(cx: &mut TestAppContext) {
    for (sidebar, headers) in [(false, true), (true, true), (false, false)] {
        let (mut state, _, _) = state();
        let first = state.window().active_pane.expect("pane");
        let second = state.split_pane(first, Direction::Right).expect("split");
        let (view, cx) = open(
            state,
            |appearance| {
                appearance.sidebar_expanded = sidebar;
                appearance.pane_headers = headers;
            },
            cx,
        );
        view.update(cx, |model, cx| {
            model.focus_pane(second, cx);
            model.toggle_zoom_pane(cx);
        });
        redraw(cx);
        let controls = cx.debug_bounds("titlebar-navigation").expect("controls");
        let header = bounds(cx, format!("pane-header-{second}")).expect("header");
        let handle = bounds(cx, format!("pane-handle-{second}")).expect("handle");
        let frame = cx.debug_bounds("zoomed-pane-frame").expect("frame");
        assert_eq!(header.top(), px(0.0));
        assert_eq!(frame.top(), header.bottom());
        assert!(handle.left() >= controls.right());
        let position = point(handle.right() + px(40.0), controls.center().y);
        press(cx, position);
        cx.run_until_parked();
        view.read_with(cx, |model, _| assert_eq!(model.window_moves_begun, 1));
        release(cx, position);
    }
}

#[muxy_ui::test]
fn the_pointer_takes_no_room_from_the_title_of_the_active_pane(cx: &mut TestAppContext) {
    let (mut state, _, _) = state();
    let first = state.window().active_pane.expect("pane");
    let second = state.split_pane(first, Direction::Right).expect("split");
    let (view, cx) = open(state, |appearance| appearance.pane_headers = true, cx);
    make_narrow(cx);
    for (pane, sidebar) in [
        (first, false),
        (first, true),
        (second, true),
        (first, false),
    ] {
        view.update(cx, |model, cx| {
            model.appearance.sidebar_expanded = sidebar;
            model.focus_pane(pane, cx);
            cx.notify();
        });
        redraw(cx);
        redraw(cx);
        let [here, away] = [pane, if pane == first { second } else { first }].map(|pane| {
            let header = bounds(cx, format!("pane-header-{pane}")).expect("header");
            point(header.center().x, px(300.0))
        });
        let [apart, under] = [away, here].map(|position| {
            cx.simulate_mouse_move(position, None, Modifiers::default());
            redraw(cx);
            bounds(cx, format!("pane-handle-{pane}")).expect("handle")
        });
        assert_eq!(under, apart, "sidebar shown: {sidebar}");
    }
}

#[muxy_ui::test]
fn every_pane_at_the_top_edge_gets_a_header(cx: &mut TestAppContext) {
    let (mut state, _, _) = state();
    let first = state.window().active_pane.expect("pane");
    let below = state.split_pane(first, Direction::Down).expect("split");
    let (view, cx) = open(state, |appearance| appearance.pane_headers = false, cx);
    assert!(bounds(cx, format!("pane-header-{first}")).is_some());
    assert!(bounds(cx, format!("pane-header-{below}")).is_none());
    view.update_in(cx, AppModel::open_settings);
    redraw(cx);
    let settings = view.read_with(cx, |model, _| {
        let tab = model.tab(model.active_tab().expect("tab")).expect("tab");
        assert!(matches!(
            tab.panes[..],
            [Pane {
                content: PaneContent::Settings,
                ..
            }]
        ));
        tab.panes[0].id
    });
    assert!(bounds(cx, format!("pane-header-{settings}")).is_some());
    view.update(cx, |model, cx| {
        model.appearance.tab_view_top_bar = true;
        cx.notify();
    });
    redraw(cx);
    assert!(bounds(cx, format!("pane-header-{settings}")).is_none());
}

fn press(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
}

fn release(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    redraw(cx);
}

#[muxy_ui::test]
fn the_top_header_moves_the_window_and_its_handle_the_pane(cx: &mut TestAppContext) {
    for (bar, below, handle, moves) in [
        (false, false, false, 1),
        (false, false, true, 0),
        (false, true, false, 0),
        (true, false, false, 0),
    ] {
        let (mut state, _, _) = state();
        let first = state.window().active_pane.expect("pane");
        let second = state.split_pane(first, Direction::Down).expect("split");
        let (view, cx) = open(state, |appearance| appearance.tab_view_top_bar = bar, cx);
        let pane = if below { second } else { first };
        let part = if handle { "handle" } else { "header" };
        let area = bounds(cx, format!("pane-{part}-{pane}")).expect("pane");
        let position = if handle {
            area.center()
        } else {
            point(area.right() - px(4.0), area.center().y)
        };
        press(cx, position);
        view.read_with(cx, |model, _| {
            assert_eq!(model.window_moves_begun, moves, "{bar} {below} {handle}");
            assert_eq!(model.layout_drag_pending(), handle);
        });
        release(cx, position);
    }
}

#[muxy_ui::test]
fn a_divider_under_the_buttons_starts_below_them(cx: &mut TestAppContext) {
    let (mut state, _, tab) = state();
    let first = state.window().active_pane.expect("pane");
    state.split_pane(first, Direction::Right).expect("split");
    state.set_ratio(tab, &[], UNDER_THE_BUTTONS).expect("ratio");
    let (view, cx) = open(state, |appearance| appearance.sidebar_expanded = false, cx);
    make_narrow(cx);
    let divider = cx.debug_bounds("split-divider-[]").expect("divider");
    let controls = cx.debug_bounds("titlebar-navigation").expect("controls");
    assert!(divider.right() < controls.right());
    let resizing =
        |cx: &VisualTestContext| view.read_with(cx, |model, _| model.split_resize.active());
    let at = |y: f32| point(divider.center().x, px(y));
    press(cx, at(HEADER / 2.0));
    assert!(!resizing(cx));
    release(cx, at(HEADER / 2.0));
    press(cx, at(HEADER + 8.0));
    assert!(resizing(cx));
    release(cx, at(HEADER + 8.0));
}

#[muxy_ui::test]
fn the_empty_page_moves_the_window_at_its_top(cx: &mut TestAppContext) {
    let (view, cx) = open(state_with_project(), |_| (), cx);
    let width = cx.debug_bounds("workspace-content").expect("content");
    let position = point(width.center().x, px(HEADER / 2.0));
    press(cx, position);
    cx.run_until_parked();
    view.read_with(cx, |model, _| assert_eq!(model.window_moves_begun, 1));
    release(cx, position);
}
