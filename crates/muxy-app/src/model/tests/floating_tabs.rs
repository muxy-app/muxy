use super::active::hovering_shows;
use super::*;
use muxy_app_core::{Direction, FloatScope, TabWindowId};
use muxy_ui::runtime::{self, MouseButton, point};

use crate::model::tab_windows::Surface;
use crate::model::tab_windows::floating::panel;

fn windows(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| cx.windows().len())
}

fn listed(model: &AppModel, project: ProjectId) -> Vec<TabId> {
    model
        .state
        .project(project)
        .map_or_default(|project| project.listed_tabs().map(|tab| tab.id).collect())
}

fn float_of(model: &AppModel, pane: PaneId) -> TabWindowId {
    model.state.pane_window(pane).expect("floating tab")
}

fn floated(
    cx: &mut TestAppContext,
) -> (
    Entity<AppModel>,
    &mut VisualTestContext,
    ProjectId,
    ProjectId,
    PaneId,
    PaneId,
) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tab = state.open_terminal_tab(home).expect("tab");
    let main = state
        .project(home)
        .and_then(|project| project.tabs.iter().find(|candidate| candidate.id == tab))
        .map(|tab| tab.panes[0].id)
        .expect("pane");
    let pane = state.split_pane(main, Direction::Right).expect("split");
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.open_terminal_tab(other).expect("tab");
    let _ = state.select_project(home);
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.float_pane(pane, FloatScope::Project, cx);
    });
    redraw(cx);
    (view, cx, home, other, main, pane)
}

#[muxy_ui::test]
fn a_floating_pane_takes_the_keyboard_and_splits_inside_itself(cx: &mut TestAppContext) {
    let (view, cx, home, _, main, pane) = floated(cx);
    assert_eq!(windows(cx), 1);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        let tab = model.window_tab(id).expect("tab");
        assert_eq!(model.key_float(), Some(id));
        assert_eq!(model.active_tab(), Some(tab));
        assert_eq!(model.active_pane(), Some(pane));
        assert_eq!(listed(model, home).len(), 1);
        assert!(model.floating_members().contains(&panel(id)));
        assert!(model.tab_windows.handle(id).is_none());
        model.split_pane(Direction::Down, cx);
        let split = model.active_pane().expect("split");
        assert_eq!(model.tab(tab).expect("tab").layout.leaves(), [pane, split]);
        assert!(model.attached_panes().contains(&split));
        assert!(model.attached_panes().contains(&main));
        model.enter_surface(Surface::Main);
        assert_eq!(model.active_pane(), Some(main));
    });
    assert!(cx.debug_bounds("floating-tab").is_some());
}

#[muxy_ui::test]
fn a_project_float_shows_only_over_its_project(cx: &mut TestAppContext) {
    let (view, cx, home, other, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        model.select_project(other, cx);
        assert!(!model.float_shown(id));
        assert_eq!(model.key_float(), None);
        assert!(!model.attached_panes().contains(&pane));
        assert!(!model.floating_members().contains(&panel(id)));
        model.select_project(home, cx);
        assert!(model.float_shown(id));
        model.set_float_scope(id, FloatScope::AllProjects, cx);
        model.select_project(other, cx);
        assert!(model.float_shown(id));
        assert!(model.attached_panes().contains(&pane));
    });
    redraw(cx);
    assert!(cx.debug_bounds("floating-tab").is_some());
}

#[muxy_ui::test]
fn toggling_hides_every_float_and_hands_the_keyboard_back(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, pane) = floated(cx);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        model.toggle_floats(cx);
        assert!(model.state.floats_hidden());
        assert!(!model.float_shown(id));
        assert_eq!(model.key_float(), None);
        assert_eq!(model.active_pane(), Some(main));
        assert!(!model.attached_panes().contains(&pane));
        model.toggle_floats(cx);
        assert!(model.float_shown(id));
        assert_eq!(model.key_float(), Some(id));
        assert!(model.attached_panes().contains(&pane));
    });
}

#[muxy_ui::test]
fn showing_a_pane_in_a_hidden_float_reveals_it_over_its_project(cx: &mut TestAppContext) {
    let (view, cx, home, other, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        model.toggle_floats(cx);
        model.select_project(other, cx);
        assert!(model.raise_pane_window(pane, cx));
        assert!(model.float_shown(id));
        assert_eq!(model.state.current_project_id(), Some(home));
        assert_eq!(model.key_float(), Some(id));
    });
}

fn bounds(cx: &mut VisualTestContext, selector: String) -> runtime::Bounds<runtime::Pixels> {
    cx.debug_bounds(selector.leak()).expect("drawn")
}

#[muxy_ui::test]
fn the_pane_header_moves_the_float_and_holds_its_scope_and_dock_buttons(cx: &mut TestAppContext) {
    let (view, cx, home, _, _, pane) = floated(cx);
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    assert!(cx.debug_bounds("floating-tab-bar").is_none());
    let frame = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            model
                .state
                .tab_window(id)
                .and_then(|(_, _, window)| window.floating())
                .and_then(|floating| floating.frame)
                .expect("placed")
        })
    };
    let before = frame(cx);
    let header = bounds(cx, format!("pane-header-{pane}"));
    let start = point(
        header.origin.x + header.size.width * 0.55,
        header.origin.y + header.size.height / 2.0,
    );
    let by = point(px(60.0), px(40.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(start + by, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(start + by, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let after = frame(cx);
    assert!(after[0] > before[0] && after[1] > before[1]);
    assert_eq!((after[2], after[3]), (before[2], before[3]));
    view.read_with(cx, |model, _| {
        assert_eq!(
            model
                .tab(model.window_tab(id).expect("tab"))
                .expect("tab")
                .panes
                .len(),
            1
        );
    });
    redraw(cx);
    let scope = bounds(cx, format!("pane-float-scope-{pane}")).center();
    cx.simulate_click(scope, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.float_scope(id), Some(FloatScope::AllProjects));
    });
    redraw(cx);
    let dock = bounds(cx, format!("pane-return-{pane}")).center();
    cx.simulate_click(dock, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home).len(), 2);
        assert!(model.state.floating_tabs().next().is_none());
        assert_eq!(model.key_float(), None);
        assert_eq!(model.active_pane(), Some(pane));
    });
}

#[muxy_ui::test]
fn a_float_shows_a_bar_of_its_own_without_pane_headers(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.appearance.pane_headers = false;
        cx.notify();
    });
    redraw(cx);
    assert!(cx.debug_bounds("floating-tab-bar").is_some());
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    click(cx, "floating-tab-scope");
    view.read_with(cx, |model, _| {
        assert_eq!(model.float_scope(id), Some(FloatScope::AllProjects));
    });
}

#[muxy_ui::test]
fn a_float_becomes_a_window_of_its_own_and_back(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.move_pane_to_window(pane, None, None, cx);
    });
    cx.run_until_parked();
    assert_eq!(windows(cx), 2);
    let id = view.read_with(cx, |model, _| {
        let id = model.state.pane_window(pane).expect("window");
        assert!(!model.is_float(id));
        assert!(model.tab_windows.handle(id).is_some());
        id
    });
    view.update(cx, |model, cx| {
        model.float_pane(pane, FloatScope::Project, cx);
    });
    cx.run_until_parked();
    assert_eq!(windows(cx), 1);
    view.read_with(cx, |model, _| {
        assert!(model.is_float(id));
        assert_eq!(model.key_float(), Some(id));
    });
}

#[muxy_ui::test]
fn a_pane_dropped_over_a_float_lands_in_the_float(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    let center = cx
        .debug_bounds("floating-tab-content")
        .expect("content")
        .center();
    let here = cx.update(|window, _| window.window_handle().window_id());
    view.read_with(cx, |model, _| {
        let float = model.window_tab(float_of(model, pane)).expect("tab");
        let placement = model.layout_drag.geometry.at(here, center).expect("placed");
        assert_eq!(placement.tab, float);
    });
}

#[muxy_ui::test]
fn the_command_palette_acts_on_the_float_that_opened_it(cx: &mut TestAppContext) {
    let (view, cx, home, _, _, pane) = floated(cx);
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    view.update_in(cx, |model, window, cx| {
        model.enter_surface(Surface::Main);
        model.focus_pane(pane, cx);
        assert_eq!(model.key_float(), Some(id));
        model.toggle_command_palette(window, cx);
        assert!(model.overlay.is_some());
        assert_eq!(model.key_float(), Some(id));
        assert_eq!(model.active_pane(), Some(pane));
    });
    redraw(cx);
    view.update(cx, |model, cx| {
        assert_eq!(model.key_float(), Some(id));
        model.dismiss_overlay(cx);
        model.return_tab_window(id, None, cx);
        assert_eq!(listed(model, home).len(), 2);
        assert_eq!(model.key_float(), None);
    });
}

#[muxy_ui::test]
fn closing_tabs_around_a_float_leaves_the_main_windows_tabs(cx: &mut TestAppContext) {
    use muxy_core::shortcuts::ShortcutId;

    let (view, cx, home, _, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.new_tab(cx);
        model.focus_pane(pane, cx);
        assert_eq!(model.key_float(), Some(float_of(model, pane)));
        assert_eq!(listed(model, home).len(), 2);
        let registry = model.command_registry(true, cx);
        for id in [
            ShortcutId::CloseOtherTabs,
            ShortcutId::CloseTabsToTheLeft,
            ShortcutId::CloseTabsToTheRight,
        ] {
            let command = registry.command(id.name()).expect("listed");
            assert!(command.is_disabled(), "{}", id.name());
        }
    });
    for action in [
        Box::new(crate::views::workspace::CloseOtherTabs) as Box<dyn runtime::Action>,
        Box::new(crate::views::workspace::CloseTabsToTheLeft),
        Box::new(crate::views::workspace::CloseTabsToTheRight),
    ] {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
    }
    view.read_with(cx, |model, _| {
        assert_eq!(listed(model, home).len(), 2);
        assert!(model.close_request.is_none());
    });
}

#[muxy_ui::test]
fn the_float_holding_the_keyboard_stays_the_surface_shortcuts_act_on(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, pane) = floated(cx);
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    cx.update(|window, _| window.activate_window());
    view.update(cx, |model, _| model.enter_surface(Surface::Main));
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.key_float(), Some(id));
        assert_eq!(model.active_pane(), Some(pane));
    });
    view.update_in(cx, |model, window, cx| {
        model.enter_surface(Surface::Main);
        model.focus_pane(main, cx);
        model.focus_active(window, cx);
    });
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.key_float(), None);
        assert_eq!(model.active_pane(), Some(main));
    });
}

#[muxy_ui::test]
fn floating_a_tab_windows_only_pane_gives_the_float_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.move_pane_to_window(pane, None, None, cx);
    });
    cx.run_until_parked();
    let id = view.read_with(cx, |model, _| {
        model.state.pane_window(pane).expect("window")
    });
    view.update(cx, |model, cx| {
        model.enter_surface(Surface::Tab(id));
        model.float_pane(pane, FloatScope::Project, cx);
        assert_eq!(model.key_float(), Some(id));
    });
    cx.run_until_parked();
    assert_eq!(windows(cx), 1);
    view.read_with(cx, |model, _| assert_eq!(model.key_float(), Some(id)));
}

#[muxy_ui::test]
fn a_press_just_inside_the_corner_resizes_the_float(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    let card = bounds(cx, format!("floating-tab-{id}"));
    let start = card.bottom_right() - point(px(3.0), px(3.0));
    let size = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            let frame = model
                .state
                .tab_window(id)
                .and_then(|(_, _, window)| window.floating())
                .and_then(|floating| floating.frame)
                .expect("placed");
            (frame[2], frame[3])
        })
    };
    let before = size(cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        start + point(px(60.0), px(40.0)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        start + point(px(60.0), px(40.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let after = size(cx);
    assert!(
        after.0 > before.0 && after.1 > before.1,
        "{before:?} -> {after:?}"
    );
}

#[muxy_ui::test]
fn the_pane_header_floats_a_terminal_in_place_of_detaching_it(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, _) = floated(cx);
    let float = bounds(cx, format!("pane-float-{main}")).center();
    cx.simulate_click(float, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.pane_floats(main));
        assert_eq!(model.key_float(), model.state.pane_window(main));
        assert!(model.state.pane(main).is_some());
    });
}

#[muxy_ui::test]
fn clicking_the_main_window_takes_the_keyboard_from_a_float_at_once(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, pane) = floated(cx);
    let focused = |cx: &mut VisualTestContext, id: PaneId| {
        view.read_with(cx, |model, cx| {
            model
                .terminal(&id)
                .is_some_and(|terminal| terminal.view.read(cx).focused)
        })
    };
    assert!(focused(cx, pane));
    assert!(!focused(cx, main));
    let header = bounds(cx, format!("pane-header-{main}"));
    let below = point(
        header.origin.x + px(40.0),
        header.origin.y + header.size.height + px(30.0),
    );
    cx.simulate_click(below, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.key_float(), None);
        assert_eq!(model.active_pane(), Some(main));
    });
    assert!(focused(cx, main));
    assert!(!focused(cx, pane));
}

#[muxy_ui::test]
fn showing_floats_again_puts_the_one_with_the_keyboard_in_front(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.float_pane(main, FloatScope::Project, cx);
    });
    redraw(cx);
    view.update(cx, AppModel::toggle_floats);
    redraw(cx);
    view.update(cx, |model, cx| {
        model.toggle_floats(cx);
        let key = model.key_float().expect("a float has the keyboard");
        assert_eq!(model.floating.stack.frontmost(), Some(&panel(key)));
        assert!(model.float_shown(float_of(model, pane)));
    });
    redraw(cx);
    view.read_with(cx, |model, _| {
        let key = model.key_float().expect("a float has the keyboard");
        assert_eq!(model.floating.stack.frontmost(), Some(&panel(key)));
    });
}

#[muxy_ui::test]
fn floating_a_tab_windows_terminal_shows_it_over_its_own_project(cx: &mut TestAppContext) {
    let (view, cx, home, other, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.move_pane_to_window(pane, None, None, cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.select_project(other, cx);
        let id = model.state.pane_window(pane).expect("window");
        model.enter_surface(Surface::Tab(id));
        model.float_pane(pane, FloatScope::Project, cx);
        assert_eq!(model.state.current_project_id(), Some(home));
        assert!(model.float_shown(id));
        assert_eq!(model.key_float(), Some(id));
    });
}

#[muxy_ui::test]
fn selecting_the_shown_tab_from_a_float_gives_the_main_pane_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, pane) = floated(cx);
    let tab = view.read_with(cx, |model, _| model.state.pane_tab(main).expect("tab"));
    view.update(cx, |model, cx| {
        assert!(model.key_float().is_some());
        model.select_tab(tab, cx);
        assert_eq!(model.key_float(), None);
    });
    redraw(cx);
    view.read_with(cx, |model, cx| {
        assert_eq!(model.active_pane(), Some(main));
        assert!(
            model
                .terminal(&main)
                .is_some_and(|t| t.view.read(cx).focused)
        );
        assert!(
            !model
                .terminal(&pane)
                .is_some_and(|t| t.view.read(cx).focused)
        );
    });
}

#[muxy_ui::test]
fn showing_floats_again_gives_back_the_one_that_had_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, _) = floated(cx);
    view.update(cx, |model, cx| {
        model.float_pane(main, FloatScope::Project, cx);
    });
    redraw(cx);
    let first = view.read_with(cx, |model, _| float_of(model, main));
    view.update(cx, |model, cx| {
        assert_ne!(
            model.state.floating_tabs().last().map(|(_, _, w)| w.id),
            Some(first)
        );
        model.focus_pane(main, cx);
        assert_eq!(model.key_float(), Some(first));
        model.toggle_floats(cx);
    });
    redraw(cx);
    view.update(cx, AppModel::toggle_floats);
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.key_float(), Some(first));
        assert_eq!(model.floating.stack.frontmost(), Some(&panel(first)));
    });
}

fn minimize_and_restore(cx: &mut TestAppContext, headers: bool) {
    let (view, cx, _, _, main, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.appearance.pane_headers = headers;
        cx.notify();
    });
    redraw(cx);
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    let card = bounds(cx, format!("floating-tab-{id}"));
    let control = if headers {
        format!("pane-minimize-{pane}")
    } else {
        "floating-tab-minimize".to_owned()
    };
    let minimize = bounds(cx, control).center();
    cx.simulate_click(minimize, Modifiers::none());
    redraw(cx);
    view.read_with(cx, |model, cx| {
        assert_eq!(model.minimized_floats(), [id]);
        assert!(!model.float_shown(id));
        assert!(!model.floating_members().contains(&panel(id)));
        assert!(model.floating.drag.is_none());
        assert_eq!(model.key_float(), None);
        assert_eq!(model.active_pane(), Some(main));
        assert!(
            model
                .terminal(&main)
                .is_some_and(|t| t.view.read(cx).focused)
        );
        assert!(model.state.pane(pane).is_some());
        assert!(!model.attached_panes().contains(&pane));
        assert!(model.terminal(&pane).is_none());
    });
    let pill = bounds(cx, format!("minimized-float-{id}"));
    assert!(pill.left() > px(900.0));
    assert!(pill.top() > px(700.0));
    assert!(pill.bottom() < px(800.0));
    cx.simulate_click(pill.center(), Modifiers::none());
    redraw(cx);
    view.read_with(cx, |model, cx| {
        assert_eq!(model.minimized_floats(), []);
        assert!(model.float_shown(id));
        assert_eq!(model.key_float(), Some(id));
        assert_eq!(model.active_pane(), Some(pane));
        assert_eq!(model.floating.stack.frontmost(), Some(&panel(id)));
        assert!(
            model
                .terminal(&pane)
                .is_some_and(|t| t.view.read(cx).focused)
        );
    });
    assert_eq!(bounds(cx, format!("floating-tab-{id}")), card);
}

#[muxy_ui::test]
fn the_pane_header_minimizes_and_the_bottom_pill_restores(cx: &mut TestAppContext) {
    minimize_and_restore(cx, true);
}

#[muxy_ui::test]
fn the_floating_bar_minimizes_without_pane_headers(cx: &mut TestAppContext) {
    minimize_and_restore(cx, false);
}

#[muxy_ui::test]
fn minimized_floats_follow_project_scope_and_stay_minimized_when_toggled(cx: &mut TestAppContext) {
    let (view, cx, home, other, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        model.minimize_float(id, cx);
        model.select_project(other, cx);
        assert_eq!(model.minimized_floats(), []);
        model.select_project(home, cx);
        assert_eq!(model.minimized_floats(), [id]);
        model.set_float_scope(id, FloatScope::AllProjects, cx);
        model.select_project(other, cx);
        assert_eq!(model.minimized_floats(), [id]);
        model.toggle_floats(cx);
        assert_eq!(model.minimized_floats(), []);
        model.toggle_floats(cx);
        assert_eq!(model.minimized_floats(), [id]);
        assert!(!model.float_shown(id));
        assert_eq!(model.key_float(), None);
        assert!(!model.attached_panes().contains(&pane));
    });
}

#[muxy_ui::test]
fn revealing_a_minimized_pane_restores_it_over_its_project(cx: &mut TestAppContext) {
    let (view, cx, home, other, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        model.minimize_float(id, cx);
        model.toggle_floats(cx);
        model.select_project(other, cx);
        assert!(model.raise_pane_window(pane, cx));
        assert_eq!(model.state.current_project_id(), Some(home));
        assert_eq!(model.key_float(), Some(id));
        assert!(model.float_shown(id));
        assert_eq!(model.minimized_floats(), []);
    });
    redraw(cx);
    assert!(cx.debug_bounds("floating-tab").is_some());
}

#[muxy_ui::test]
fn minimizing_a_split_float_keeps_every_pane_and_restores_them_together(cx: &mut TestAppContext) {
    let (view, cx, _, _, main, pane) = floated(cx);
    view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        model.split_pane(Direction::Down, cx);
        let split = model.active_pane().expect("split");
        model.minimize_float(id, cx);
        model.minimize_float(id, cx);
        assert_eq!(model.minimized_floats(), [id]);
        assert!(!model.attached_panes().contains(&split));
        assert!(!model.attached_panes().contains(&pane));
        assert_eq!(model.active_pane(), Some(main));
        model.reveal_float(id, cx);
        assert!(model.attached_panes().contains(&split));
        assert!(model.attached_panes().contains(&pane));
        assert_eq!(model.active_pane(), Some(split));
    });
}

#[muxy_ui::test]
fn several_minimized_floats_restore_independently_and_docking_removes_the_pill(
    cx: &mut TestAppContext,
) {
    let (view, cx, _, _, main, pane) = floated(cx);
    let (first, second) = view.update(cx, |model, cx| {
        let first = float_of(model, pane);
        model.minimize_float(first, cx);
        model.float_pane(main, FloatScope::Project, cx);
        let second = float_of(model, main);
        model.minimize_float(second, cx);
        assert_eq!(model.minimized_floats().len(), 2);
        (first, second)
    });
    redraw(cx);
    let first_pill = bounds(cx, format!("minimized-float-{first}"));
    let second_pill = bounds(cx, format!("minimized-float-{second}"));
    assert!(!first_pill.intersects(&second_pill));
    cx.simulate_click(first_pill.center(), Modifiers::none());
    redraw(cx);
    view.update(cx, |model, cx| {
        assert!(model.float_shown(first));
        assert_eq!(model.minimized_floats(), [second]);
        model.return_tab_window(second, None, cx);
        assert_eq!(model.minimized_floats(), []);
        assert!(model.state.pane(main).is_some());
    });
}

#[muxy_ui::test]
fn minimized_floats_scroll_in_a_small_window_and_restore_inside_it(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    view.update(cx, |model, cx| {
        model.minimize_float(float_of(model, pane), cx);
        for _ in 0..3 {
            model.new_tab(cx);
            model.float_active_pane(cx);
            model.minimize_float(model.key_float().expect("float"), cx);
        }
        model.appearance.status_bar_visible = false;
        cx.notify();
    });
    cx.simulate_resize(size(px(420.0), px(400.0)));
    redraw(cx);
    let row = cx.debug_bounds("minimized-floats").expect("row");
    assert!(row.left() >= px(0.0));
    assert!(row.right() <= px(420.0));
    assert!(row.bottom() <= px(400.0));
    let last = view.read_with(cx, |model, _| {
        *model.minimized_floats().last().expect("float")
    });
    let before = bounds(cx, format!("minimized-float-{last}"));
    assert!(before.right() > row.right());
    cx.simulate_event(runtime::ScrollEvent {
        source: runtime::ScrollSource::Pointer,
        position: row.center(),
        delta: runtime::ScrollDelta::Pixels(point(px(-1000.0), px(0.0))),
        modifiers: Modifiers::none(),
        touch_phase: runtime::TouchPhase::Moved,
    });
    redraw(cx);
    let after = bounds(cx, format!("minimized-float-{last}"));
    assert!(after.right() <= row.right());
    cx.simulate_click(after.center(), Modifiers::none());
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.key_float(), Some(last));
        assert_eq!(model.minimized_floats().len(), 3);
    });
    let card = bounds(cx, format!("floating-tab-{last}"));
    assert!(card.left() >= px(0.0) && card.right() <= px(420.0));
    assert!(card.top() >= px(0.0) && card.bottom() <= px(400.0));
}

#[muxy_ui::test]
fn a_working_agent_keeps_its_icon_in_the_minimized_pill(cx: &mut TestAppContext) {
    let (view, cx, home, _, _, pane) = floated(cx);
    let (id, tab) = view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        let tab = model.window_tab(id).expect("tab");
        let session = SessionId::new(42).expect("session");
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        model.servers.local.activity.snapshot.agents = vec![muxy_protocol::AgentActivity {
            session,
            project: home,
            provider: muxy_protocol::AgentProvider::Codex,
            state: muxy_protocol::AgentState::Working,
            title: None,
        }];
        model.minimize_float(id, cx);
        (id, tab)
    });
    redraw(cx);
    let pill = bounds(cx, format!("minimized-float-{id}"));
    let icon = bounds(cx, format!("tab-provider-{tab}-Codex"));
    assert!(pill.contains(&icon.center()));
    assert!(icon.size.width > px(0.0) && icon.size.height > px(0.0));
}

#[muxy_ui::test]
fn minimized_panes_keep_keyboard_focus_across_redraws_and_restore_with_enter_or_space(
    cx: &mut TestAppContext,
) {
    let (view, cx, _, _, _, pane) = floated(cx);
    let id = view.read_with(cx, |model, _| float_of(model, pane));
    for key in ["enter", "space"] {
        view.update(cx, |model, cx| model.minimize_float(id, cx));
        redraw(cx);
        let focus = cx.update(|window, cx| {
            window.blur(cx);
            window.focus_prev(cx);
            window.focused(cx).expect("minimized pane is a tab stop")
        });
        redraw(cx);
        cx.update(|window, _| assert!(focus.is_focused(window)));
        cx.simulate_keystrokes(key);
        redraw(cx);
        view.read_with(cx, |model, cx| {
            assert!(
                model.minimized_floats().is_empty(),
                "{key} restores the pane"
            );
            assert_eq!(model.key_float(), Some(id));
            assert_eq!(model.active_pane(), Some(pane));
            assert!(
                model
                    .terminal(&pane)
                    .is_some_and(|t| t.view.read(cx).focused)
            );
        });
    }
}

#[muxy_ui::test]
fn a_cut_off_name_on_a_minimized_float_shows_in_a_tooltip(cx: &mut TestAppContext) {
    let (view, cx, _, _, _, pane) = floated(cx);
    let name = "migrate-database-statements-to-the-new-schema";
    let id = view.update(cx, |model, cx| {
        let id = float_of(model, pane);
        let tab = model.window_tab(id).expect("tab");
        model
            .state
            .set_tab_title(tab, Some(name.into()))
            .expect("title");
        model.minimize_float(id, cx);
        id
    });
    redraw(cx);
    assert!(hovering_shows(cx, format!("minimized-float-{id}"), name));
}
