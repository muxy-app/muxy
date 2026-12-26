use super::*;
use muxy_ui::runtime::{self, Bounds, MouseButton, Point, point};

fn state() -> (AppState, [TabId; 3]) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tabs = [0, 1, 2].map(|index| {
        let tab = state.open_terminal_tab(home).expect("tab");
        let pane = state.window().active_pane.expect("pane");
        state
            .set_pane_session(pane, SessionId::new(300 + index))
            .expect("session");
        tab
    });
    state.select_tab(home, tabs[0]).expect("select");
    (state, tabs)
}

fn open(state: AppState, cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (mut boot, _requests) = stub_boot(state);
    boot.terminal.options.padding_x = [0.0; 2];
    boot.terminal.options.padding_y = [0.0; 2];
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1201.0), px(801.0)));
    cx.run_until_parked();
    (view, cx)
}

fn drag(cx: &mut VisualTestContext, from: Point<runtime::Pixels>, to: Point<runtime::Pixels>) {
    cx.simulate_event(runtime::MouseDownEvent {
        position: from,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
    for position in [from + point(px(0.0), px(6.0)), to] {
        cx.simulate_event(runtime::MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        });
        cx.run_until_parked();
    }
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

fn content(
    view: &Entity<AppModel>,
    tab: TabId,
    cx: &mut VisualTestContext,
) -> Bounds<runtime::Pixels> {
    view.read_with(cx, |model, _| {
        model.layout_drag.geometry.get(tab).expect("tab geometry").0
    })
}

fn cell(cx: &mut VisualTestContext, selector: &str) -> Point<runtime::Pixels> {
    cx.debug_bounds(selector.to_owned().leak())
        .unwrap_or_else(|| panic!("{selector}"))
        .center()
}

fn groups(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Vec<Vec<TabId>> {
    view.read_with(cx, |model, _| {
        first_project(&model.state)
            .groups()
            .map_or_else(Vec::new, |groups| {
                groups
                    .layout()
                    .leaves()
                    .into_iter()
                    .filter_map(|id| groups.group(id))
                    .map(|group| group.tabs().to_vec())
                    .collect()
            })
    })
}

fn first_pane(model: &AppModel, tab: TabId) -> PaneId {
    model.tab(tab).expect("tab").layout.leaves()[0]
}

#[muxy_ui::test]
fn dragging_a_tab_to_an_edge_opens_it_beside_the_previous_tab(cx: &mut TestAppContext) {
    let (state, [a, b, c]) = state();
    let (view, cx) = open(state, cx);
    let bounds = content(&view, a, cx);
    let target = point(bounds.right() - px(20.0), bounds.center().y);
    let from = cell(cx, "tab-cell-2");
    drag(cx, from, target);
    let preview = view.read_with(cx, |model, _| model.tab_drag.preview().expect("preview"));
    assert_eq!(preview.left(), bounds.center().x);
    release(cx, target);
    assert_eq!(groups(&view, cx), [vec![a, b], vec![c]]);
    view.read_with(cx, |model, _| {
        assert_eq!(model.visible_tabs(), [a, c]);
        assert_eq!(model.active_tab(), Some(c));
        assert!(model.tab_drag.preview().is_none());
        for tab in [a, c] {
            assert!(model.grids.contains_key(&first_pane(model, tab)));
        }
        assert!(!model.grids.contains_key(&first_pane(model, b)));
        assert!(model.error.is_none(), "{:?}", model.error);
    });
    let left = content(&view, a, cx);
    let right = content(&view, c, cx);
    assert!(left.right() <= right.left());
    assert!(cx.debug_bounds("group-divider-[]").is_some());
}

#[muxy_ui::test]
fn closing_an_unselected_tab_from_its_button_leaves_the_selection_alone(cx: &mut TestAppContext) {
    let (state, [a, b, c]) = state();
    let (view, cx) = open(state, cx);
    let tab = cx.debug_bounds("tab-cell-1").expect("tab");
    let close = point(tab.right() - px(17.0), tab.center().y);
    cx.simulate_mouse_move(close, None, Modifiers::none());
    cx.simulate_mouse_down(close, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| assert_eq!(model.active_tab(), Some(a)));
    release(cx, close);
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_tab(), Some(a));
        let tabs: Vec<_> = first_project(&model.state)
            .listed_tabs()
            .map(|tab| tab.id)
            .collect();
        assert_eq!(tabs, [a, c]);
        assert!(model.tab(b).is_none());
    });
}

#[muxy_ui::test]
fn clicking_the_middle_of_a_narrow_tab_only_selects_it(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tabs: Vec<_> = (0..30)
        .map(|_| state.open_terminal_tab(home).expect("tab"))
        .collect();
    state.select_tab(home, tabs[0]).expect("select");
    let (view, cx) = open(state, cx);
    let narrow = cx.debug_bounds("tab-cell-1").expect("tab");
    assert!(narrow.size.width < px(80.0), "{:?}", narrow.size.width);
    assert!(cx.debug_bounds("close-tab-button").is_none());
    for _ in 0..2 {
        cx.simulate_mouse_move(narrow.center(), None, Modifiers::none());
        cx.simulate_click(narrow.center(), Modifiers::none());
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            assert_eq!(model.active_tab(), Some(tabs[1]));
            assert_eq!(first_project(&model.state).tabs.len(), tabs.len());
        });
    }
}
