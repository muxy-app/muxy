use muxy_app_core::settings::{ProjectOrder, SidebarView};
use muxy_ui::runtime::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    TestAppContext, point, px, size,
};

use super::sidebar_filter::{Places, filter, places, write};
use super::*;

struct Tabs {
    muxy: [TabId; 3],
    login: TabId,
    vito: TabId,
}

fn open(
    sessions: bool,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, Places, Tabs, &mut VisualTestContext) {
    let (mut state, places) = places();
    for _ in 0..2 {
        state.open_terminal_tab(places.muxy).expect("tab");
    }
    state.select_project(places.muxy).expect("current");
    let ids = |state: &AppState, project| -> Vec<TabId> {
        let project = state.project(project).expect("project");
        project.tabs.iter().map(|tab| tab.id).collect()
    };
    let tabs = Tabs {
        muxy: ids(&state, places.muxy).try_into().expect("three"),
        login: ids(&state, places.login)[0],
        vito: ids(&state, places.vito)[0],
    };
    if sessions {
        let pane = state.project(places.muxy).expect("project").tabs[0].panes[0].id;
        state
            .set_pane_session(pane, SessionId::new(7))
            .expect("session");
    }
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    boot.settings.appearance.sidebar_expanded = true;
    boot.settings.appearance.sidebar_project_order = ProjectOrder::Manual;
    let (view, cx) = launch(boot, cx);
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    redraw(cx);
    (view, places, tabs, cx)
}

fn row(tab: TabId, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(format!("tab-row-{tab}").leak())
        .expect("row")
}

fn label(project: ProjectId, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(format!("tab-group-project-{project}").leak())
        .expect("label")
}

fn press(cx: &mut VisualTestContext, button: MouseButton, position: Point<Pixels>) {
    cx.simulate_event(MouseDownEvent {
        position,
        button,
        click_count: 1,
        ..Default::default()
    });
    redraw(cx);
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    press(cx, MouseButton::Left, from);
    for position in [from + point(px(5.0), px(0.0)), to] {
        cx.simulate_event(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        });
        redraw(cx);
    }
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

fn tabs_of(view: &Entity<AppModel>, project: ProjectId, cx: &mut VisualTestContext) -> Vec<TabId> {
    view.read_with(cx, |model, _| {
        let project = model.state.project(project).expect("project");
        project.tabs.iter().map(|tab| tab.id).collect()
    })
}

#[muxy_ui::test]
fn a_tab_is_sorted_once_the_pointer_passes_the_middle_of_another(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let [a, b, c] = tabs.muxy;
    let from = row(a, cx).center();
    let last = row(c, cx);
    let short = point(from.x, last.top() + px(2.0));
    drag(cx, from, short);
    assert_eq!(tabs_of(&view, places.muxy, cx), [a, b, c]);
    let past = point(from.x, last.bottom() - px(2.0));
    cx.simulate_event(MouseMoveEvent {
        position: past,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::none(),
    });
    redraw(cx);
    release(cx, past);
    assert_eq!(tabs_of(&view, places.muxy, cx), [b, c, a]);
}

#[muxy_ui::test]
fn a_tab_moves_between_the_tabs_of_another_project(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let [a, b, c] = tabs.muxy;
    let target = row(tabs.vito, cx);
    let to = point(target.center().x, target.top() + px(3.0));
    let from = row(b, cx).center();
    drag(cx, from, to);
    assert_eq!(tabs_of(&view, places.vito, cx), [tabs.vito], "not yet");
    release(cx, to);
    assert_eq!(tabs_of(&view, places.vito, cx), [b, tabs.vito]);
    assert_eq!(tabs_of(&view, places.muxy, cx), [a, c]);
}

#[muxy_ui::test]
fn a_label_takes_a_tab_to_the_end_also_when_folded(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let [a, b, c] = tabs.muxy;
    view.update(cx, |model, cx| {
        model.set_group_folded(places.vito, true, cx);
    });
    redraw(cx);
    let from = row(a, cx).center();
    let to = label(places.vito, cx).center();
    drag(cx, from, to);
    release(cx, to);
    assert_eq!(tabs_of(&view, places.vito, cx), [tabs.vito, a]);
    let from = row(b, cx).center();
    let own = label(places.muxy, cx).center();
    drag(cx, from, own);
    release(cx, own);
    assert_eq!(tabs_of(&view, places.muxy, cx), [c, b]);
}

#[muxy_ui::test]
fn a_tab_dropped_on_the_edge_of_the_content_opens_beside_it(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let shown = view.read_with(cx, |model, _| model.active_tab().expect("tab"));
    let other = tabs
        .muxy
        .into_iter()
        .find(|tab| *tab != shown)
        .expect("tab");
    let content = view.read_with(cx, |model, _| {
        model.layout_drag.geometry.get(shown).expect("content").0
    });
    let to = point(content.right() - px(20.0), content.center().y);
    let from = row(other, cx).center();
    drag(cx, from, to);
    release(cx, to);
    view.read_with(cx, |model, _| {
        assert_eq!(model.visible_tabs(), [shown, other]);
        let project = model.state.project(places.muxy).expect("project");
        assert!(project.groups().is_some());
    });
}

#[muxy_ui::test]
fn escape_leaves_a_dragged_tab_where_it_was(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let to = row(tabs.vito, cx).center();
    let from = row(tabs.login, cx).center();
    drag(cx, from, to);
    assert!(view.read_with(cx, |model, _| model.tab_drag.is_active()));
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |model, _| model.tab_drag.is_active()));
    release(cx, to);
    assert_eq!(tabs_of(&view, places.login, cx), [tabs.login]);
    assert_eq!(tabs_of(&view, places.vito, cx), [tabs.vito]);
}

#[muxy_ui::test]
fn without_a_connection_a_running_terminal_stays_in_its_project(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(true, cx);
    view.update(cx, |model, _| {
        model.servers.local.connection = ConnectionState::Disconnected;
    });
    let from = row(tabs.muxy[0], cx).center();
    let to = label(places.vito, cx).center();
    drag(cx, from, to);
    release(cx, to);
    assert_eq!(tabs_of(&view, places.muxy, cx), tabs.muxy);
    assert_eq!(tabs_of(&view, places.vito, cx), [tabs.vito]);
    assert!(view.read_with(cx, |model, _| model.error.is_some()));
}

fn roots(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Vec<ProjectId> {
    view.read_with(cx, |model, _| {
        model
            .state
            .projects()
            .iter()
            .filter(|project| project.parent_id.is_none())
            .map(|project| project.id)
            .collect()
    })
}

#[muxy_ui::test]
fn labels_sort_projects_with_their_worktrees_in_manual_order(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let before = roots(&view, cx);
    let at = |order: &[ProjectId], project| order.iter().position(|id| *id == project);
    assert!(at(&before, places.muxy) < at(&before, places.vito));

    let from = label(places.vito, cx).center();
    let first = label(places.muxy, cx);
    let low = point(from.x, row(tabs.login, cx).bottom() - px(2.0));
    drag(cx, from, low);
    assert_eq!(roots(&view, cx), before, "still in the lower half");
    let to = point(from.x, first.top() + px(2.0));
    cx.simulate_event(MouseMoveEvent {
        position: to,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::none(),
    });
    redraw(cx);
    release(cx, to);
    let after = roots(&view, cx);
    assert!(at(&after, places.vito) < at(&after, places.muxy));
    let (vito, muxy) = (label(places.vito, cx), label(places.muxy, cx));
    assert!(vito.top() < muxy.top() && muxy.top() < label(places.login, cx).top());

    view.update(cx, |model, cx| {
        model.appearance.sidebar_project_order = ProjectOrder::Name;
        cx.notify();
    });
    redraw(cx);
    let sorted = roots(&view, cx);
    let (from, to) = (label(places.vito, cx), label(places.muxy, cx));
    let to = point(to.center().x, to.top() + px(2.0));
    drag(cx, from.center(), to);
    release(cx, to);
    assert_eq!(roots(&view, cx), sorted, "only in manual order");
}

#[muxy_ui::test]
fn nothing_is_sorted_while_the_filter_has_text(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let projects = roots(&view, cx);
    filter(cx);
    write("m", cx);
    redraw(cx);
    let from = row(tabs.muxy[0], cx).center();
    let last = row(tabs.muxy[2], cx);
    let to = point(from.x, last.bottom() - px(2.0));
    drag(cx, from, to);
    release(cx, to);
    assert_eq!(tabs_of(&view, places.muxy, cx), tabs.muxy);
    let from = label(places.muxy, cx).center();
    drag(cx, from, to);
    release(cx, to);
    assert_eq!(roots(&view, cx), projects);
}

#[muxy_ui::test]
fn the_list_scrolls_while_a_tab_is_held_at_its_edge(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    view.update(cx, |model, cx| {
        for _ in 0..30 {
            model.state.open_terminal_tab(places.vito).expect("tab");
        }
        model.select_project(places.muxy, cx);
    });
    redraw(cx);
    let offset = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| model.sidebar_filter.scroll.offset().y)
    };
    view.update(cx, |model, cx| {
        model.sidebar_filter.scroll.set_offset(Point::default());
        cx.notify();
    });
    redraw(cx);
    let list = cx.debug_bounds("tab-list").expect("list");
    let from = row(tabs.muxy[0], cx).center();
    let to = point(from.x, list.bottom() - px(4.0));
    let wait = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(80));
        redraw(cx);
    };
    drag(cx, from, list.center());
    wait(cx);
    assert_eq!(offset(cx), px(0.0), "away from the edges");
    cx.simulate_event(MouseMoveEvent {
        position: to,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::none(),
    });
    wait(cx);
    let scrolled = offset(cx);
    assert!(scrolled < px(0.0));
    wait(cx);
    assert!(offset(cx) < scrolled, "goes on while held");
    release(cx, to);
    let stopped = offset(cx);
    wait(cx);
    assert_eq!(offset(cx), stopped);
}

#[muxy_ui::test]
fn the_gaps_of_the_list_belong_to_the_nearest_row(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let last = row(tabs.muxy[2], cx);
    let next = label(places.login, cx);
    assert!(next.top() - last.bottom() > px(2.0));
    let from = row(tabs.vito, cx).center();
    press(cx, MouseButton::Left, from);
    let mut y = last.top() + px(1.0);
    while y < next.bottom() {
        cx.simulate_event(MouseMoveEvent {
            position: point(from.x, y),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        });
        view.read_with(cx, |model, _| {
            assert!(model.move_drag.target().is_some(), "{y:?}");
        });
        y += px(1.0);
    }
    release(cx, from);
}

fn hold_at_the_lower_edge(from: Point<Pixels>, cx: &mut VisualTestContext) -> Point<Pixels> {
    let list = cx.debug_bounds("tab-list").expect("list");
    let to = point(list.center().x, list.bottom() - px(16.0));
    drag(cx, from, to);
    to
}

fn scroll_to_the_end(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    for _ in 0..300 {
        cx.executor().advance_clock(Duration::from_millis(16));
        redraw(cx);
    }
    view.read_with(cx, |model, _| {
        let scroll = &model.sidebar_filter.scroll;
        assert!(scroll.max_offset().y > px(0.0));
        assert_eq!(scroll.offset().y, -scroll.max_offset().y);
    });
}

fn fill_the_list(view: &Entity<AppModel>, places: &Places, cx: &mut VisualTestContext) {
    view.update(cx, |model, cx| {
        for _ in 0..30 {
            model.state.open_terminal_tab(places.vito).expect("tab");
        }
        model.select_project(places.muxy, cx);
        model.sidebar_filter.scroll.set_offset(Point::default());
    });
    redraw(cx);
}

#[muxy_ui::test]
fn a_held_label_is_sorted_among_the_projects_that_scroll_past(cx: &mut TestAppContext) {
    let (view, places, _tabs, cx) = open(false, cx);
    let last = view.update(cx, |model, _| {
        let last = model
            .state
            .add_project(ServerId::local(), crate::test_support::project_directory())
            .expect("project");
        model.state.open_terminal_tab(last).expect("tab");
        last
    });
    fill_the_list(&view, &places, cx);
    let from = label(places.muxy, cx).center();
    let to = hold_at_the_lower_edge(from, cx);
    let order = |cx: &mut VisualTestContext| {
        let mut order = roots(&view, cx);
        order.retain(|project| [places.muxy, places.vito, last].contains(project));
        order
    };
    assert_eq!(order(cx), [places.vito, places.muxy, last]);
    scroll_to_the_end(&view, cx);
    assert_eq!(order(cx), [places.vito, last, places.muxy]);
    release(cx, to);
}

#[muxy_ui::test]
fn a_held_pane_aims_at_the_row_that_scrolled_under_it(cx: &mut TestAppContext) {
    use crate::views::move_drag::Target;

    let (view, places, _tabs, cx) = open(false, cx);
    fill_the_list(&view, &places, cx);
    let pane = view.update(cx, |model, cx| {
        model.appearance.pane_headers = true;
        model.split_pane(Direction::Right, cx);
        model.active_pane().expect("pane")
    });
    redraw(cx);
    let from = cx
        .debug_bounds(format!("pane-handle-{pane}").leak())
        .expect("handle")
        .center();
    let to = hold_at_the_lower_edge(from, cx);
    let aim = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| match model.move_drag.target() {
            Some(Target::Place(place)) => place,
            other => panic!("no place in the list: {other:?}"),
        })
    };
    let before = aim(cx);
    scroll_to_the_end(&view, cx);
    let after = aim(cx);
    assert_ne!(after, before);
    release(cx, to);
    assert_eq!(tabs_of(&view, places.vito, cx).len(), 32);
}

#[muxy_ui::test]
fn a_held_pane_brings_out_no_close_button(cx: &mut TestAppContext) {
    let (view, _places, tabs, cx) = open(false, cx);
    let pane = view.update(cx, |model, cx| {
        model.appearance.pane_headers = true;
        model.split_pane(Direction::Right, cx);
        model.active_pane().expect("pane")
    });
    redraw(cx);
    let over = row(tabs.muxy[1], cx).center();
    let closes = |cx: &mut VisualTestContext| {
        redraw(cx);
        cx.debug_bounds(format!("close-row-{}", tabs.muxy[1]).leak())
            .is_some()
    };
    cx.simulate_mouse_move(over, None, Modifiers::default());
    assert!(closes(cx));
    let from = cx
        .debug_bounds(format!("pane-handle-{pane}").leak())
        .expect("handle")
        .center();
    drag(cx, from, over);
    assert!(!closes(cx));
}

#[muxy_ui::test]
fn a_middle_click_closes_a_tab(cx: &mut TestAppContext) {
    let (view, places, tabs, cx) = open(false, cx);
    let position = row(tabs.muxy[1], cx).center();
    press(cx, MouseButton::Middle, position);
    let left = tabs_of(&view, places.muxy, cx);
    assert_eq!(left, [tabs.muxy[0], tabs.muxy[2]]);
}
