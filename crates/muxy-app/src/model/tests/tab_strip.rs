use super::*;
use crate::model::project_apps::Listed;
use crate::opener::ProjectApp;
use muxy_app_core::Direction;
use muxy_app_core::settings::InterfaceSize;
use muxy_ui::runtime::{self, MouseButton, point};
use std::time::Duration;

fn many_tabs(count: usize) -> (AppState, ProjectId, Vec<TabId>) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tabs: Vec<_> = (0..count)
        .map(|_| state.open_terminal_tab(home).expect("tab"))
        .collect();
    state.select_tab(home, tabs[0]).expect("select");
    (state, home, tabs)
}

fn zed() -> Listed {
    Listed {
        app: ProjectApp {
            id: "dev.zed.Zed".into(),
            name: "Zed".into(),
            path: PathBuf::from("/Applications/Zed.app"),
        },
        icon: None,
    }
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> runtime::Bounds<runtime::Pixels> {
    cx.debug_bounds(selector.to_owned().leak())
        .unwrap_or_else(|| panic!("{selector}"))
}

fn assert_inside(cx: &mut VisualTestContext, inner: &str, outer: &str) {
    let (inner, outer) = (bounds(cx, inner), bounds(cx, outer));
    assert!(
        inner.left() >= outer.left() - px(0.5) && inner.right() <= outer.right() + px(0.5),
        "{inner:?} outside {outer:?}"
    );
}

#[muxy_ui::test]
fn the_strip_scrolls_to_the_current_tab(cx: &mut TestAppContext) {
    let (state, _, tabs) = many_tabs(40);
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    redraw(cx);
    assert_inside(cx, "tab-cell-0", "tabs-scroll");
    for index in [39, 0, 25] {
        view.update(cx, |model, cx| model.select_tab(tabs[index], cx));
        redraw(cx);
        redraw(cx);
        assert_inside(cx, &format!("tab-cell-{index}"), "tabs-scroll");
    }
    let (cell, strip) = (bounds(cx, "tab-cell-25"), bounds(cx, "tabs-scroll"));
    assert!(cell.right() <= strip.right() - px(23.5), "under the fade");
}

#[muxy_ui::test]
fn the_current_tab_is_in_view_again_after_visiting_a_project_without_tabs(cx: &mut TestAppContext) {
    let (mut state, home, tabs) = many_tabs(40);
    let empty = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(home).expect("project");
    state.select_tab(home, tabs[39]).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    redraw(cx);
    assert_inside(cx, "tab-cell-39", "tabs-scroll");
    for project in [empty, home] {
        view.update(cx, |model, cx| model.select_project(project, cx));
        redraw(cx);
        redraw(cx);
    }
    assert_inside(cx, "tab-cell-39", "tabs-scroll");
}

#[muxy_ui::test]
fn side_by_side_groups_that_fit_their_tabs_do_not_scroll(cx: &mut TestAppContext) {
    let (mut state, home, tabs) = many_tabs(3);
    state
        .split_tab(tabs[2], tabs[0], Direction::Right)
        .expect("group");
    state.select_tab(home, tabs[0]).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    redraw(cx);
    redraw(cx);
    view.read_with(cx, |model, _| {
        for (_, scroll) in model.tab_strips.scrolls() {
            assert!(
                scroll.max_offset().x < px(0.25),
                "{:?}",
                scroll.max_offset()
            );
        }
    });
}

#[muxy_ui::test]
fn dragging_a_tab_to_the_edge_scrolls_the_strip(cx: &mut TestAppContext) {
    let (state, _, _) = many_tabs(40);
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    redraw(cx);
    let cell = bounds(cx, "tab-cell-1");
    let from = point(cell.left() + px(4.0), cell.center().y);
    let strip = bounds(cx, "tabs-scroll");
    let edge = point(strip.right() - px(3.0), from.y);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_move(edge, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
    view.read_with(cx, |model, _| {
        let (_, scroll) = model.tab_strips.scrolls().remove(0);
        assert!(scroll.offset().x < px(-100.0), "{:?}", scroll.offset());
    });
    cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::none());
}

#[muxy_ui::test]
fn a_narrow_group_keeps_new_tab_and_its_current_tab_in_view(cx: &mut TestAppContext) {
    let (mut state, home, tabs) = many_tabs(2);
    state
        .split_tab(tabs[1], tabs[0], Direction::Right)
        .expect("group");
    state.set_group_ratio(home, &[], 0.82).expect("ratio");
    state.select_tab(home, tabs[1]).expect("select");
    let mut narrow = vec![tabs[1]];
    narrow.extend((0..6).map(|_| state.open_terminal_tab(home).expect("tab")));
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    for index in [6, 0, 6] {
        let tab = narrow[index];
        view.update(cx, |model, cx| model.select_tab(tab, cx));
        redraw(cx);
        redraw(cx);
        let strip = format!("group-strip-{tab}");
        assert_inside(cx, &format!("group-tab-{tab}"), &strip);
        assert_inside(cx, "group-new-tab-button", &strip);
    }
    for tab in narrow {
        view.update(cx, |model, cx| model.close_tab(tab, cx));
    }
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert!(
            model
                .tab_strips
                .scrolls()
                .iter()
                .all(|(group, _)| group.is_none())
        );
    });
}

#[muxy_ui::test]
fn a_new_title_bar_button_keeps_the_current_tab_in_view_only_if_it_was(cx: &mut TestAppContext) {
    let (mut state, home, tabs) = many_tabs(40);
    state.select_tab(home, tabs[39]).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        cx.notify();
    });
    redraw(cx);
    redraw(cx);
    assert_inside(cx, "tab-cell-39", "tabs-scroll");
    let show_button = |model: &mut AppModel, cx: &mut Context<AppModel>| {
        model.project_apps.listed = Some(vec![zed()]);
        cx.notify();
    };
    view.update(cx, show_button);
    redraw(cx);
    redraw(cx);
    assert!(cx.debug_bounds("open-in-ide").is_some());
    assert_inside(cx, "tab-cell-39", "tabs-scroll");
    view.update(cx, |model, cx| {
        model.project_apps.listed = None;
        cx.notify();
    });
    redraw(cx);
    view.read_with(cx, |model, _| {
        let (_, scroll) = model.tab_strips.scrolls().remove(0);
        scroll.set_offset(point(px(0.0), px(0.0)));
    });
    redraw(cx);
    view.update(cx, show_button);
    redraw(cx);
    redraw(cx);
    assert!(cx.debug_bounds("open-in-ide").is_some());
    view.read_with(cx, |model, _| {
        let (_, scroll) = model.tab_strips.scrolls().remove(0);
        assert_eq!(scroll.offset().x, px(0.0));
    });
}

#[muxy_ui::test]
fn a_small_window_folds_the_title_bar_buttons_to_leave_room_for_tabs(cx: &mut TestAppContext) {
    let (state, _, _) = many_tabs(12);
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.interface_size = InterfaceSize::Huge;
    boot.settings.appearance.sidebar_expanded = true;
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1400.0), px(600.0)));
    redraw(cx);
    assert!(cx.debug_bounds("more-actions").is_none());
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        model.project_apps.listed = Some(vec![zed()]);
        cx.notify();
    });
    redraw(cx);
    assert!(cx.debug_bounds("open-in-ide").is_some());
    cx.simulate_resize(size(px(640.0), px(520.0)));
    redraw(cx);
    redraw(cx);
    let room = bounds(cx, "tabs-scroll").size.width;
    let tab = bounds(cx, "tab-cell-0").size.width;
    let fits = if cfg!(windows) { 1.0 } else { 2.0 };
    assert!(room >= tab * fits, "{room:?} for tabs of {tab:?}");
    assert!(cx.debug_bounds("toggle-agent-sessions").is_none());
    assert!(cx.debug_bounds("open-in-ide").is_none());
    click(cx, "more-actions");
    redraw(cx);
    let chooser = bounds(cx, "menu-label-Choose App to Open Project").center();
    cx.simulate_mouse_move(chooser, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(500));
    redraw(cx);
    assert!(cx.debug_bounds("menu-label-Zed").is_some());
}
