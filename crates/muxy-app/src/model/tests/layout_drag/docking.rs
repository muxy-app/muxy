use super::*;

fn drag_to(
    view: &Entity<AppModel>,
    source: PaneId,
    target: Point<gpui::Pixels>,
    cx: &mut VisualTestContext,
) {
    let from = pane_bounds(view, source, cx).center();
    press(cx, from, true);
    pointer(cx, target, true);
    let preview = view.read_with(cx, |model, _| {
        model.layout_drag.preview.clone().expect("preview")
    });
    release(cx, target);
    assert_eq!(pane_bounds(view, source, cx), preview.bounds);
    view.read_with(cx, |model, _| {
        assert_eq!(store::load(&model.path).expect("saved"), model.state);
        assert!(!model.layout_drag_pending());
        assert!(model.error.is_none(), "{:?}", model.error);
    });
}

#[gpui::test]
fn outer_edge_gesture_makes_three_columns_instead_of_splitting_one_pane(cx: &mut TestAppContext) {
    let (state, [tab, _], [a, b, c, _]) = state();
    let (mut boot, _requests) = stub_boot(state);
    boot.terminal.options.padding_x = [0.0; 2];
    boot.terminal.options.padding_y = [0.0; 2];
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1001.0), px(701.0)));
    cx.run_until_parked();
    let bounds = view.read_with(cx, |model, _| {
        model.layout_drag.geometry.get(tab).expect("geometry").0
    });
    drag_to(
        &view,
        c,
        point(bounds.right() - px(6.0), bounds.center().y),
        cx,
    );
    let rectangles = [a, b, c].map(|pane| pane_bounds(&view, pane, cx));
    for rectangle in rectangles {
        assert_eq!(rectangle.top(), bounds.top());
        assert_eq!(rectangle.bottom(), bounds.bottom());
        assert!((rectangle.size.width - bounds.size.width / 3.0).abs() <= px(2.0));
    }
    assert!(rectangles[0].right() < rectangles[1].left());
    assert!(rectangles[1].right() < rectangles[2].left());
    assert_eq!(
        view.read_with(cx, |model, _| model.tab(tab).expect("tab").layout.leaves()),
        [a, b, c]
    );
}

#[gpui::test]
fn stale_plans_cancel_if_the_tree_or_window_geometry_changes(cx: &mut TestAppContext) {
    for resize in [false, true] {
        let (state, [tab, _], [a, _, c, _]) = state();
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
        cx.run_until_parked();
        let from = pane_bounds(&view, a, cx).center();
        let target = pane_bounds(&view, c, cx).center();
        press(cx, from, true);
        pointer(cx, target, true);
        assert!(view.read_with(cx, |model, _| model.layout_drag.preview.is_some()));
        if resize {
            cx.simulate_resize(size(px(1301.0), px(901.0)));
        } else {
            cx.update(|_, cx| {
                view.update(cx, |model, cx| {
                    model.state.set_ratio(tab, &[], 0.61).expect("ratio");
                    cx.notify();
                });
            });
        }
        cx.run_until_parked();
        let before = view.read_with(cx, |model, _| model.state.clone());
        release(cx, target);
        view.read_with(cx, |model, _| {
            assert_eq!(model.state, before);
            assert!(!model.layout_drag_pending());
            assert!(model.layout_drag.preview.is_none());
        });
    }
}

#[gpui::test]
fn dragging_a_panes_title_handle_moves_it_without_command_and_empty_header_only_focuses(
    cx: &mut TestAppContext,
) {
    let (state, [tab, _], [a, b, c, _]) = state();
    let (mut boot, _requests) = stub_boot(state);
    boot.terminal.options.padding_x = [0.0; 2];
    boot.terminal.options.padding_y = [0.0; 2];
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1001.0), px(701.0)));
    cx.run_until_parked();
    let bounds = view.read_with(cx, |model, _| {
        model.layout_drag.geometry.get(tab).expect("geometry").0
    });
    let handle = |pane: PaneId, cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("pane-handle-{pane}").leak())
            .expect("handle")
    };

    let empty = {
        let handle = handle(c, cx);
        point(handle.right() + px(16.0), handle.center().y)
    };
    let target = point(bounds.right() - px(6.0), bounds.center().y);
    let before = view.read_with(cx, |model, _| model.tab(tab).expect("tab").layout.clone());
    press(cx, empty, false);
    pointer(cx, target, true);
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_pane(), Some(c));
        assert!(!model.layout_drag_pending());
        assert!(model.layout_drag.preview.is_none());
    });
    release(cx, target);
    view.read_with(cx, |model, _| {
        assert_eq!(model.tab(tab).expect("tab").layout, before);
    });

    let from = handle(c, cx).center();
    press(cx, from, false);
    pointer(cx, target, true);
    assert!(view.read_with(cx, |model, _| model.layout_drag.preview.is_some()));
    release(cx, target);
    assert_eq!(
        view.read_with(cx, |model, _| model.tab(tab).expect("tab").layout.leaves()),
        [a, b, c]
    );
    let rectangles = [a, b, c].map(|pane| pane_bounds(&view, pane, cx));
    assert!(rectangles[0].right() < rectangles[1].left());
    assert!(rectangles[1].right() < rectangles[2].left());

    let still = handle(b, cx).center();
    press(cx, still, false);
    release(cx, still);
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_pane(), Some(b));
        assert!(!model.layout_drag_pending());
        assert_eq!(model.tab(tab).expect("tab").layout.leaves(), [a, b, c]);
    });
}
