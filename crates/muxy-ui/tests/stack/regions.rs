use super::{show, style};
use gpui::{ScrollEvent, TestAppContext, VisualTestContext};
use muxy_ui::runtime::{
    Bounds, FluentBuilder, Modifiers, MouseButton, ScrollDelta, point, px, size,
};
use muxy_ui::{
    Anchor, AnchorPosition, Anchored, Direction, Layer, Length, Measure, Scroll, ScrollAxis,
    ScrollState, Space, Stack,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn modal_navigation_wraps_both_ways_without_focusing_the_background(cx: &mut TestAppContext) {
    use muxy_ui::popover::Popover;
    use muxy_ui::shortcuts;

    cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
    let container = cx.update(|cx| cx.focus_handle());
    let first = cx.update(|cx| cx.focus_handle().tab_stop(true));
    let middle = cx.update(|cx| cx.focus_handle().tab_stop(true));
    let last = cx.update(|cx| cx.focus_handle().tab_stop(true));
    let controls = [first.clone(), middle.clone(), last.clone()];
    let cx = show(cx, move |style| {
        let modal = Popover::new(style)
            .modal(
                size(px(400.0), px(300.0)),
                "dialog",
                "Details",
                Length::FULL,
            )
            .contain_focus(&container)
            .key_context("Panel")
            .children(controls.iter().enumerate().map(|(index, focus)| {
                Stack::new(style)
                    .id(("field", index))
                    .track_focus(focus)
                    .child("Field")
            }));
        Stack::new(style)
            .child(
                Stack::new(style)
                    .id("behind")
                    .tab_stop(true)
                    .child("Background"),
            )
            .child(modal)
    });
    cx.update(|window, cx| last.focus(window, cx));
    for expected in [&first, &middle, &last] {
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| expected.is_focused(window)));
    }
    for expected in [&middle, &first, &last] {
        cx.simulate_keystrokes("shift-tab");
        assert!(cx.update(|window, _| expected.is_focused(window)));
    }
}

#[gpui::test]
fn tracked_buttons_tab_and_activate_in_either_builder_order(cx: &mut TestAppContext) {
    use muxy_ui::controls::Button;
    use muxy_ui::shortcuts;

    cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
    let container = cx.update(|cx| cx.focus_handle());
    let custom = cx.update(|cx| cx.focus_handle().tab_index(1));
    let button = cx.update(|cx| cx.focus_handle());
    let tracked = [custom.clone(), button.clone()];
    let region = container.clone();
    let activated = Rc::new(Cell::new(None));
    let result = activated.clone();
    let cx = show(cx, move |style| {
        let first = result.clone();
        let second = result.clone();
        Stack::new(style)
            .contain_focus(&region)
            .child(
                Stack::new(style)
                    .id("custom")
                    .track_focus(&custom)
                    .on_activate(move |_, _, _| first.set(Some(0)))
                    .child("Custom"),
            )
            .child(
                Stack::new(style)
                    .id("skip")
                    .tab_stop(false)
                    .on_activate(|_, _, _| panic!("excluded control activated"))
                    .child("Skip"),
            )
            .child(
                Button::new(style, "run", "Run")
                    .on_activate(move |_, _, _| second.set(Some(1)))
                    .track_focus(&button),
            )
    });
    cx.update(|window, cx| container.focus(window, cx));
    for (index, handle) in tracked.iter().enumerate() {
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| handle.is_focused(window)));
        cx.simulate_keystrokes("enter");
        assert_eq!(activated.take(), Some(index));
    }
}

#[gpui::test]
fn keyboard_activation_skips_disabled_buttons_and_reaches_custom_controls(cx: &mut TestAppContext) {
    use muxy_ui::components::ActivateButton;
    use muxy_ui::controls::Button;
    use muxy_ui::runtime::Window;
    use muxy_ui::shortcuts;

    cx.update(|cx| {
        shortcuts::register(shortcuts::defaults(), cx);
        cx.bind_keys([gpui::KeyBinding::new(
            "ctrl-k",
            ActivateButton,
            Some("Panel && Button"),
        )]);
    });
    let activations = Rc::new(RefCell::new(Vec::new()));
    let log = activations.clone();
    let cx = show(cx, move |style| {
        let standard = log.clone();
        let custom = log.clone();
        Stack::new(style)
            .child(
                Button::new(style, ("run", 0usize), "Run").on_activate(move |click, _, _| {
                    standard.borrow_mut().push(("run", click.button));
                }),
            )
            .child(
                Button::new(style, "blocked", "Unavailable")
                    .enabled(false)
                    .on_activate(|_, _, _| panic!("disabled button activated")),
            )
            .child(
                Stack::new(style)
                    .id("dismiss")
                    .key_context("Panel")
                    .on_activate(move |click, _, _| {
                        custom.borrow_mut().push(("dismiss", click.button));
                    })
                    .child("Dismiss"),
            )
    });
    for key in ["enter", "ctrl-k"] {
        cx.update(Window::focus_next);
        cx.simulate_keystrokes(key);
    }
    assert_eq!(activations.take(), [("run", None), ("dismiss", None)]);
}

#[gpui::test]
fn scroll_tracks_input_reveals_children_and_clamps_when_content_shrinks(cx: &mut TestAppContext) {
    let state = ScrollState::new();
    let tracked = state.clone();
    let count = Rc::new(Cell::new(6));
    let rows = count.clone();
    let hit = Rc::new(Cell::new(None));
    let clicked = hit.clone();
    let height = px(40.0);
    state.scroll_to_item(3);
    let drag = muxy_ui::controls::SliderDrag::default();
    let cx = show(cx, move |style| {
        use gpui::IntoElement;
        Scroll::native(style, "rows", &tracked)
            .height(height * 2.0)
            .width(px(120.0))
            .clip(true)
            .into_element()
            .slider_drag(&drag, |_, _, _| {}, |(), _, _| {})
            .children((0..rows.get()).map(|index| {
                let clicked = clicked.clone();
                Stack::new(style)
                    .height(height)
                    .shrink(0.0)
                    .on_press(MouseButton::Left, move |_, _, _| clicked.set(Some(index)))
            }))
    });
    assert_eq!(state.max_offset().y, height * 4.0);
    assert_eq!(state.offset().y, -height * 2.0);
    let first = state.bounds().origin + point(px(10.0), height / 2.0);
    cx.simulate_click(first, Modifiers::none());
    assert_eq!(hit.take(), Some(2));
    cx.simulate_click(first + point(px(0.0), height), Modifiers::none());
    assert_eq!(hit.take(), Some(3));
    state.scroll_to_top_of_item(3);
    redraw(cx);
    assert_eq!(state.top_item(), 3);
    cx.simulate_click(first, Modifiers::none());
    assert_eq!(hit.take(), Some(3));
    cx.simulate_event(ScrollEvent {
        position: first,
        delta: ScrollDelta::Pixels(point(px(0.0), height)),
        ..Default::default()
    });
    assert_eq!(state.offset().y, -height * 2.0);
    state.set_offset(point(px(0.0), -height * 8.0));
    redraw(cx);
    assert_eq!(state.offset().y, -state.max_offset().y);
    cx.simulate_click(first, Modifiers::none());
    assert_eq!(hit.take(), Some(4));
    state.scroll_to_top_of_item(1);
    state.set_offset(point(px(0.0), -height * 3.0));
    redraw(cx);
    assert_eq!(state.offset().y, -height * 3.0);
    count.set(2);
    redraw(cx);
    assert_eq!(state.max_offset().y, px(0.0));
    assert_eq!(state.offset().y, px(0.0));
    state.scroll_to_item(5);
    redraw(cx);
    count.set(6);
    redraw(cx);
    assert_eq!(state.bottom_item(), 5);
}

#[gpui::test]
fn a_scroll_without_a_host_handle_keeps_its_position_only_for_the_same_id(cx: &mut TestAppContext) {
    let position = Rc::new(Cell::new(None));
    let measured = position.clone();
    let id = Rc::new(Cell::new("one"));
    let list = id.clone();
    let cx = show(cx, move |style| {
        let measured = measured.clone();
        Scroll::new(style, list.get())
            .width(px(120.0))
            .height(px(80.0))
            .child(
                Stack::new(style)
                    .height(px(300.0))
                    .shrink(0.0)
                    .child(Measure::new(style, move |bounds| {
                        measured.set(Some(bounds.top()));
                    })),
            )
    });
    let start = position.take().expect("initial position");
    let delta = px(-48.0);
    cx.simulate_event(ScrollEvent {
        position: point(px(10.0), px(20.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), delta)),
        ..Default::default()
    });
    redraw(cx);
    assert_eq!(position.take(), Some(start + delta));
    id.set("two");
    redraw(cx);
    assert_eq!(position.take(), Some(start));
}

#[gpui::test]
fn horizontal_reveal_and_explicit_offsets_follow_the_enabled_axes(cx: &mut TestAppContext) {
    let state = ScrollState::new();
    let tracked = state.clone();
    let axis = Rc::new(Cell::new(ScrollAxis::Horizontal));
    let rendered = axis.clone();
    let cx = show(cx, move |style| {
        Scroll::with_state(style, "columns", &tracked)
            .axis(rendered.get())
            .when(rendered.get() == ScrollAxis::Both, |s| {
                s.direction(Direction::Row)
            })
            .clip(false)
            .width(px(90.0))
            .height(px(60.0))
            .children((0..4).map(|_| {
                Stack::new(style)
                    .width(px(40.0))
                    .height(px(90.0))
                    .shrink(0.0)
            }))
    });
    assert_eq!(state.max_offset(), point(px(70.0), px(0.0)));
    state.scroll_to_item(2);
    redraw(cx);
    assert_eq!(state.offset(), point(px(-30.0), px(0.0)));
    axis.set(ScrollAxis::Both);
    redraw(cx);
    assert!(state.max_offset().y > px(0.0));
    state.set_offset(point(px(-10.0), px(-15.0)));
    redraw(cx);
    assert_eq!(state.offset(), point(px(-10.0), px(-15.0)));
    axis.set(ScrollAxis::Horizontal);
    redraw(cx);
    assert_eq!(state.offset(), point(px(-10.0), px(0.0)));
    state.set_offset(point(px(-20.0), px(-30.0)));
    redraw(cx);
    assert_eq!(state.offset(), point(px(-20.0), px(0.0)));
}

#[gpui::test]
fn layer_paints_back_to_front_and_the_frontmost_occluder_blocks_hits(cx: &mut TestAppContext) {
    let painted = Rc::new(RefCell::new(Vec::new()));
    let hits = Rc::new(RefCell::new(Vec::new()));
    let log = (painted.clone(), hits.clone());
    let occlude = Rc::new(Cell::new(true));
    let blocking = occlude.clone();
    let cx = show(cx, move |style| {
        let panel = |id, block| {
            let (painted, hits) = log.clone();
            Stack::new(style)
                .fill()
                .occlude(block)
                .on_press(MouseButton::Left, move |_, _, _| hits.borrow_mut().push(id))
                .child(gpui::canvas(
                    |_, _, _| (),
                    move |_, (), _, _| painted.borrow_mut().push(id),
                ))
        };
        Layer::new(style)
            .width(px(130.0))
            .height(px(80.0))
            .child_at(1, panel("overlay", blocking.get()))
            .child(panel("content", true))
            .id("surface")
            .child_at(-1, panel("background", false))
            .children([panel("decoration", false)])
    });
    assert_eq!(
        painted.take(),
        ["background", "content", "decoration", "overlay"]
    );
    let position = point(px(65.0), px(40.0));
    cx.simulate_click(position, Modifiers::none());
    assert_eq!(hits.take(), ["overlay"]);
    occlude.set(false);
    redraw(cx);
    cx.simulate_click(position, Modifiers::none());
    assert_eq!(hits.take(), ["overlay", "decoration", "content"]);
}

#[gpui::test]
fn anchored_snaps_points_and_flips_across_attached_bounds(cx: &mut TestAppContext) {
    let measured = Rc::new(Cell::new(None));
    let report = measured.clone();
    let position = Rc::new(Cell::new(AnchorPosition::Point(point(px(30.0), px(20.0)))));
    let target = position.clone();
    let margin = Space::scaled(8.0);
    let gap = Space::scaled(4.0);
    let cx = show(cx, move |style| {
        let report = report.clone();
        Stack::new(style).fill().child(
            Anchored::new(
                Stack::new(style)
                    .width(px(80.0))
                    .height(px(60.0))
                    .child(Measure::new(style, move |bounds| report.set(Some(bounds)))),
            )
            .position(target.get())
            .anchor(Anchor::TopRight)
            .offset(Length::ZERO, gap)
            .snap_to_window(margin),
        )
    });
    let edge = style().space(margin);
    let gap = style().space(gap);
    let snapped = measured.take().expect("snapped menu");
    assert_eq!(snapped.origin, point(edge, px(20.0) + gap));
    let viewport = cx.update(|window, _| window.viewport_size());
    let near_bottom = point(viewport.width / 2.0, viewport.height - px(16.0));
    position.set(near_bottom.into());
    redraw(cx);
    let snapped = measured.take().expect("bottom edge");
    assert_eq!(snapped.right(), near_bottom.x);
    assert_eq!(snapped.bottom(), viewport.height - edge);
    let trigger = Bounds::new(near_bottom, size(px(40.0), px(10.0)));
    position.set(AnchorPosition::Bounds(trigger, Anchor::BottomRight));
    redraw(cx);
    let flipped = measured.take().expect("above the trigger");
    assert_eq!(flipped.bottom(), trigger.top() - gap);
    assert_eq!(flipped.right(), trigger.right());
}

#[cfg(all(debug_assertions, feature = "test-support"))]
#[gpui::test]
fn selectors_route_clicks_and_keyboard_focus_through_overlays(cx: &mut TestAppContext) {
    use muxy_ui::runtime::VisualTestContext;

    let focus = cx.update(|cx| cx.focus_handle());
    let log = Rc::new(RefCell::new(Vec::new()));
    let events = log.clone();
    let cx: &mut VisualTestContext = show(cx, move |style| {
        let panel = events.clone();
        let list = events.clone();
        let menu = events.clone();
        let keys = events.clone();
        Layer::new(style)
            .test_selector(|| "panel".into())
            .width(px(240.0))
            .height(px(120.0))
            .id("panel")
            .on_click(move |_, _, _| panel.borrow_mut().push("panel"))
            .child(
                Scroll::new(style, "list")
                    .test_selector(|| "list".into())
                    .width(px(60.0))
                    .height(Length::FULL)
                    .on_click(move |_, _, cx| {
                        list.borrow_mut().push("list");
                        cx.stop_propagation();
                    }),
            )
            .child_at(
                1,
                Anchored::new(
                    Stack::new(style)
                        .id("menu")
                        .test_selector(|| "menu".into())
                        .width(px(60.0))
                        .height(px(50.0))
                        .occlude(true)
                        .track_focus(&focus)
                        .on_click(move |_, _, cx| {
                            menu.borrow_mut().push("menu");
                            cx.stop_propagation();
                        })
                        .on_key_down(move |_, _, _| keys.borrow_mut().push("key")),
                )
                .position(point(px(170.0), px(15.0))),
            )
    });
    for selector in ["panel", "list", "menu"] {
        let target = cx.debug_bounds(selector).expect("click target");
        cx.simulate_click(target.center(), Modifiers::none());
    }
    cx.simulate_keystrokes("a");
    assert_eq!(log.take(), ["panel", "list", "menu", "key"]);
}

#[cfg(feature = "test-support")]
#[gpui::test]
fn accessibility_comparison_preserves_semantics_across_identity_and_wrapper_changes(
    cx: &mut TestAppContext,
) {
    use muxy_ui::runtime::{IntoElement, Role, Toggled};
    use muxy_ui::testing::accessibility_tree;

    let wrapped = Rc::new(Cell::new(false));
    let selected = Rc::new(Cell::new(false));
    let input = (wrapped.clone(), selected.clone());
    let cx = show(cx, move |style| {
        let (wrapped, selected) = &input;
        let region = Scroll::new(style, format!("list-{}", wrapped.get()))
            .role(Role::List)
            .label("Results")
            .child(
                Stack::new(style)
                    .id("result")
                    .role(Role::ListItem)
                    .selected(selected.get())
                    .label("First")
                    .value("Ready"),
            );
        Layer::new(style)
            .id("container")
            .child_at(
                1,
                Stack::new(style)
                    .id("option")
                    .role(Role::CheckBox)
                    .label("Filter")
                    .toggled(Toggled::Mixed),
            )
            .child(if wrapped.get() {
                Stack::new(style).id("wrapper").child(region)
            } else {
                region.into_element()
            })
    });
    let before = accessibility_tree(cx);
    let roles: Vec<_> = before
        .iter()
        .map(|node| node["role"].as_str().expect("role"))
        .collect();
    assert_eq!(roles, ["Window", "List", "ListItem", "CheckBox"]);
    assert_eq!(before[1]["label"], "Results");
    assert_eq!(before[2]["value"], "Ready");
    assert_eq!(before[2]["selected"], false);
    assert_eq!(before[3]["toggled"], "Mixed");
    wrapped.set(true);
    assert_eq!(accessibility_tree(cx), before);
    selected.set(true);
    let after = accessibility_tree(cx);
    assert_eq!(after[2]["selected"], true);
    assert_ne!(before, after);
}

#[gpui::test]
fn recycled_rows_keep_their_scroll_anchor_and_route_input_to_the_new_data(cx: &mut TestAppContext) {
    use muxy_ui::runtime::IntoElement;
    use muxy_ui::{ListOffset, VirtualList, VirtualListState};

    let state = VirtualListState::new(1_000, px(0.0));
    let focus = cx.update(|cx| cx.focus_handle());
    state.splice_focusable(0..1, [Some(focus.clone())]);
    let focused = focus.clone();
    let routed = Rc::new(Cell::new(0));
    let input = routed.clone();
    let height = Rc::new(Cell::new(px(30.0)));
    let odd = height.clone();
    let tracked = state.clone();
    let hits = Rc::new(RefCell::new(Vec::new()));
    let clicked = hits.clone();
    let cx = show(cx, move |style| {
        let row_style = style.clone();
        let hits = clicked.clone();
        let focused = focused.clone();
        let input = input.clone();
        let odd = odd.clone();
        VirtualList::new(style, &tracked, move |row, is_focused, _| {
            let hits = hits.clone();
            Stack::new(&row_style)
                .width(px(120.0))
                .height(if row % 2 == 0 { px(40.0) } else { odd.get() })
                .when(row == 0, |item| {
                    let input = input.clone();
                    item.track_focus(&focused)
                        .when(is_focused(&focused), |item| {
                            item.on_key_down(move |_, _, _| input.set(input.get() + 1))
                        })
                })
                .on_press(MouseButton::Left, move |_, _, _| {
                    hits.borrow_mut().push(row);
                })
                .into_any_element()
        })
        .width(px(120.0))
        .height(px(80.0))
    });
    let target = state.viewport_bounds().origin + point(px(10.0), px(8.0));
    cx.simulate_click(target, Modifiers::none());
    let saved = ListOffset {
        item_ix: 503,
        offset_in_item: px(5.0),
    };
    cx.update(|window, cx| focus.focus(window, cx));
    state.scroll_to(saved);
    redraw(cx);
    let previous = state.bounds_for_item(saved.item_ix).expect("visible row");
    height.set(previous.size.height * 2.0);
    state.remeasure();
    assert!(state.bounds_for_item(saved.item_ix).is_none());
    redraw(cx);
    assert_eq!(state.logical_scroll_top(), saved);
    assert_eq!(
        state
            .bounds_for_item(saved.item_ix)
            .expect("remeasured")
            .size
            .height,
        height.get()
    );
    cx.simulate_keystrokes("right");
    assert_eq!(routed.get(), 1);
    cx.simulate_click(target, Modifiers::none());
    state.reset(1);
    redraw(cx);
    cx.simulate_click(target, Modifiers::none());
    assert_eq!(hits.take(), [0, 503, 0]);
}

#[gpui::test]
fn recording_only_intercepts_while_its_owner_has_focus_and_is_alive(cx: &mut TestAppContext) {
    use muxy_ui::KeystrokeRecorder;

    let focus = cx.update(|cx| cx.focus_handle());
    let other = cx.update(|cx| cx.focus_handle());
    let keys = Rc::new(RefCell::new(Vec::new()));
    let captured = keys.clone();
    let recorder = cx.update(|cx| {
        KeystrokeRecorder::new(&focus, cx, move |key, cx| {
            captured.borrow_mut().push(key.key.clone());
            cx.stop_propagation();
        })
    });
    let owned = focus.clone();
    let outside = other.clone();
    let cx = show(cx, move |style| {
        Stack::new(style)
            .id("pane")
            .track_focus(&owned)
            .child(Stack::new(style).id("input").track_focus(&outside))
    });
    cx.update(|window, cx| other.focus(window, cx));
    cx.simulate_keystrokes("a");
    cx.update(|window, cx| focus.focus(window, cx));
    cx.simulate_keystrokes("b");
    drop(recorder);
    cx.simulate_keystrokes("c");
    assert_eq!(keys.take(), ["b"]);
}

#[gpui::test]
fn pan_survives_redraws_and_discards_a_drag_released_outside(cx: &mut TestAppContext) {
    use muxy_ui::PanState;

    let state = PanState::default();
    let position = Rc::new(Cell::new(point(0.0, 0.0)));
    let tracked = position.clone();
    let cx = show(cx, move |style| {
        let result = tracked.clone();
        let current = tracked.clone();
        Stack::new(style).id("image").size(px(80.0)).pan(
            &state,
            move |_| Some(current.get()),
            px(80.0),
            move |new, _, _| result.set(*new),
        )
    });
    position.set(point(0.5, 0.25));
    let start = point(px(20.0), px(20.0));
    let end = point(px(60.0), px(40.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    assert_eq!(position.get(), point(1.0, 0.5));
    redraw(cx);
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
    assert_eq!(position.get(), point(0.5, 0.25));
    let outside = point(px(200.0), px(10.0));
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    assert_eq!(position.get(), point(0.5, 0.25));
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    assert_eq!(position.get(), point(0.5, 0.25));
    for lost_at in [end, outside] {
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(lost_at, None, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        assert_eq!(position.get(), point(0.5, 0.25));
    }
}

#[gpui::test]
fn grid_controls_preserve_keyboard_traversal_and_activation(cx: &mut TestAppContext) {
    use gpui::Window;
    use muxy_ui::{Grid, controls, navigation, shortcuts};

    cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
    let hits = Rc::new(RefCell::new(Vec::new()));
    let events = hits.clone();
    let handles = cx.update(|cx| [cx.focus_handle(), cx.focus_handle()]);
    let tracked = handles.clone();
    let cx = show(cx, move |style| {
        let first = events.clone();
        let second = events.clone();
        let third = events.clone();
        let fourth = events.clone();
        Grid::new(style, 2)
            .width(px(300.0))
            .child(
                navigation::item(
                    style,
                    ("nav", 0usize),
                    "Entry",
                    false,
                    move |click, _, _| {
                        first.borrow_mut().push((0, click.button));
                    },
                )
                .key_context("Panel")
                .track_focus(&tracked[0])
                .child("Entry"),
            )
            .child(
                controls::Switch::new(style, "toggle", "Enable", false)
                    .on_activate(move |click, _, _| second.borrow_mut().push((1, click.button))),
            )
            .child(
                navigation::subitem(style, ("nav", 1usize), "More", false, move |click, _, _| {
                    third.borrow_mut().push((2, click.button));
                })
                .track_focus(&tracked[1])
                .key_context("Panel")
                .child("More"),
            )
            .child(
                controls::Checkbox::new(style, ("choice", 0usize), "Apply", false)
                    .on_activate(move |click, _, _| {
                        fourth.borrow_mut().push((3, click.button));
                    })
                    .key_context("Panel"),
            )
    });
    for i in 0..4 {
        cx.update(Window::focus_next);
        if i % 2 == 0 {
            assert!(cx.update(|window, _| handles[i / 2].is_focused(window)));
        }
        cx.simulate_keystrokes("enter");
    }
    assert_eq!(hits.take(), [(0, None), (1, None), (2, None), (3, None)]);
}

#[gpui::test]
fn a_disclosure_toggles_without_opening_or_focusing_its_row(cx: &mut TestAppContext) {
    use muxy_ui::navigation;

    let hits = Rc::new(RefCell::new(Vec::new()));
    let events = hits.clone();
    let focus = cx.update(|cx| cx.focus_handle());
    let tracked = focus.clone();
    let cx = show(cx, move |style| {
        let row = events.clone();
        let toggle = events.clone();
        Stack::new(style).width(px(200.0)).child(
            navigation::item(style, "row", "Terminal", true, move |_, _, _| {
                row.borrow_mut().push("row");
            })
            .test_selector(|| "row".into())
            .track_focus(&tracked)
            .child(
                navigation::disclosure(style, "toggle", false, move |_, _, _| {
                    toggle.borrow_mut().push("toggle");
                })
                .test_selector(|| "toggle".into()),
            )
            .child("Terminal"),
        )
    });
    let toggle = cx.debug_bounds("toggle").expect("disclosure");
    for at in [
        toggle.center(),
        toggle.origin + point(px(1.0), px(1.0)),
        toggle.bottom_right() - point(px(1.0), px(1.0)),
    ] {
        cx.simulate_click(at, Modifiers::none());
    }
    assert_eq!(hits.take(), ["toggle"; 3]);
    assert!(!cx.update(|window, _| focus.is_focused(window)));

    let row = cx.debug_bounds("row").expect("row");
    cx.simulate_click(row.center(), Modifiers::none());
    assert_eq!(hits.take(), ["row"]);
}

#[gpui::test]
fn disabled_choices_skip_tab_and_ignore_clicks(cx: &mut TestAppContext) {
    use muxy_ui::controls::{self, Checkbox, Choice, ControlSize};
    use muxy_ui::shortcuts;

    cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
    let activated = Rc::new(RefCell::new(Vec::new()));
    let events = activated.clone();
    let cx = show(cx, move |style| {
        let check = events.clone();
        let radio = events.clone();
        let mut locked = Choice::new("locked", "Locked");
        locked.enabled = false;
        Stack::new(style)
            .child(
                Checkbox::new(style, "check", "Select all", false)
                    .mixed(true)
                    .enabled(false)
                    .on_activate(move |_, _, _| check.borrow_mut().push("check".to_owned())),
            )
            .child(controls::segmented(
                style,
                ControlSize::Medium,
                "mode",
                "Mode",
                &[locked, Choice::new("available", "Available")],
                "locked",
                move |value, _, _| radio.borrow_mut().push(value.to_string()),
            ))
    });
    cx.update(gpui::Window::focus_next);
    cx.simulate_keystrokes("space");
    assert_eq!(activated.take(), ["available"]);
    for id in ["check", "settings-segment-mode-locked"] {
        let bounds = cx.debug_bounds(id).expect("choice");
        cx.simulate_click(bounds.center(), Modifiers::none());
    }
    assert_eq!(activated.take(), Vec::<String>::new());
}

#[gpui::test]
fn pressing_the_track_moves_the_scroll_state_before_starting_a_drag(cx: &mut TestAppContext) {
    use muxy_ui::scrollbar::{MINIMUM_THUMB_LENGTH, Scrollbar, ThumbGeometry};

    let state = ScrollState::new();
    let tracked = state.clone();
    let starts = Rc::new(RefCell::new(Vec::new()));
    let log = starts.clone();
    let active = Rc::new(Cell::new(false));
    let pointers = Rc::new(RefCell::new(Vec::new()));
    let output = pointers.clone();
    let cx = show(cx, move |style| {
        let handle = tracked.clone();
        let log = log.clone();
        let start = active.clone();
        let drag = active.clone();
        let finish = active.clone();
        let moves = output.clone();
        let events = output.clone();
        Stack::new(style)
            .id("scroll-surface")
            .track_drag(
                move |_| drag.get(),
                move |at, _, _| moves.borrow_mut().push(Some(*at)),
                move |(), _, _| {
                    assert!(finish.replace(false));
                    events.borrow_mut().push(None);
                },
            )
            .child(
                Scroll::with_state(style, "rows", &tracked)
                    .width(px(80.0))
                    .height(px(100.0))
                    .child(Stack::new(style).fixed().height(px(800.0))),
            )
            .child(
                Scrollbar::new(style, "track", &tracked)
                    .on_grab(move |grab, _, _| {
                        start.set(true);
                        log.borrow_mut().push((handle.offset().y, grab.ratio));
                    })
                    .margin(muxy_ui::Sides::TOP, px(30.0))
                    .height(px(60.0)),
            )
    });
    let bounds = state.bounds();
    let click = |y| point(bounds.right() + px(2.0), bounds.top() + px(y));
    cx.simulate_click(click(40.0), Modifiers::none());
    cx.simulate_click(click(89.0), Modifiers::none());
    let events = starts.take();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].0, px(0.0));
    let thumb = ThumbGeometry::from_lengths(800., 100., 0., 60., MINIMUM_THUMB_LENGTH).unwrap();
    let distance = (60. - thumb.length) * f64::from(events[0].1);
    assert!((distance - f64::from(f32::from(state.max_offset().y))).abs() < 0.01);
    assert_eq!(events[1].0, -state.max_offset().y);
    assert!(state.offset().y < px(0.0));
    assert_eq!(
        pointers.take(),
        [Some(click(40.0)), None, Some(click(89.0)), None]
    );
    cx.simulate_mouse_down(click(89.0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(bounds.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(click(40.0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(click(40.0), MouseButton::Left, Modifiers::none());
    assert_eq!(pointers.take(), [Some(bounds.center()), None]);
}

#[gpui::test]
fn cached_content_reuses_clean_frames_and_repaints_on_child_notification(cx: &mut TestAppContext) {
    use gpui::AppContext;
    use muxy_ui::{CachedRegion, Drawing};

    let count = Rc::new(Cell::new(0));
    let painted = Rc::new(Cell::new(0));
    let renders = count.clone();
    let frames = painted.clone();
    let child = cx.new(|_| {
        super::Surface(move |style: &muxy_ui::Style| {
            renders.set(renders.get() + 1);
            let version = renders.get();
            let frames = frames.clone();
            Drawing::new(style, move |bounds, canvas| {
                canvas.rect(bounds, px(0.0), muxy_ui::Paint::Fg);
                frames.set(version);
            })
            .fill()
        })
    });
    let view = child.clone();
    let (parent, cx) = cx.add_window_view(|_, _| {
        super::Surface(move |style: &muxy_ui::Style| {
            Stack::new(style).fill().child(
                CachedRegion::new(style, view.clone())
                    .id(("cached", 1usize))
                    .role(gpui::Role::Group)
                    .label("Cached results")
                    .test_selector(|| "cached".into())
                    .flexible()
                    .height(Length::FULL),
            )
        })
    });
    let initial = count.get();
    assert!(initial > 0);
    parent.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(count.get(), initial);
    child.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(count.get() > initial);
    assert_eq!(painted.get(), count.get());
    assert_eq!(
        cx.debug_bounds("cached").is_some(),
        cfg!(all(debug_assertions, feature = "test-support"))
    );
    #[cfg(feature = "test-support")]
    {
        assert!(
            muxy_ui::testing::accessibility_tree(cx)
                .iter()
                .any(|entry| entry["label"] == "Cached results")
        );
    }
}

#[gpui::test]
fn slider_tracks_a_new_grab_before_redraw_and_finishes_outside(cx: &mut TestAppContext) {
    use muxy_ui::controls::{self, SLIDER_WIDTH, SliderDrag};

    let width = style().metrics.scaled(SLIDER_WIDTH);
    let drag = SliderDrag::default();
    let host = drag.clone();
    let fractions = Rc::new(RefCell::new(Vec::new()));
    let changes = fractions.clone();
    let finishes = Rc::new(Cell::new(0));
    let completed = finishes.clone();
    let cx = show(cx, move |style| {
        let start = drag.clone();
        let finish = completed.clone();
        let values = changes.clone();
        Stack::new(style)
            .id("control")
            .width(width + px(40.0))
            .height(px(80.0))
            .child(controls::slider(
                style,
                "gain",
                "Gain",
                0.0,
                (0.0, 1.0),
                move |grab, _, _| {
                    start.start(grab);
                },
                |_, _, _| {},
            ))
            .slider_drag(
                &drag,
                move |value, _, _| values.borrow_mut().push(*value),
                move |(), _, _| finish.set(finish.get() + 1),
            )
    });
    let start = point(px(10.0), px(10.0));
    let inside = point(width + px(20.0), px(10.0));
    let outside = point(width + px(60.0), px(10.0));
    cx.simulate_click(inside, Modifiers::none());
    cx.simulate_click(outside, Modifiers::none());
    assert_eq!(finishes.get(), 0);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(width / 2.0, px(10.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    redraw(cx);
    cx.simulate_mouse_move(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    assert_eq!(finishes.get(), 1);
    cx.simulate_click(inside, Modifiers::none());
    assert_eq!(fractions.take(), [0.5, 1.0]);
    assert_eq!(finishes.get(), 1);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(inside, None, Modifiers::none());
    cx.simulate_mouse_move(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(fractions.take(), Vec::<f32>::new());
    assert_eq!(finishes.get(), 2);
    cx.simulate_click(start, Modifiers::none());
    assert_eq!(finishes.get(), 3);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    host.cancel();
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(finishes.get(), 3);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(fractions.take(), Vec::<f32>::new());
    assert_eq!(finishes.get(), 4);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::none());
    assert_eq!(finishes.get(), 4);
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    assert_eq!(finishes.get(), 5);
    cx.simulate_mouse_move(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(fractions.take(), Vec::<f32>::new());
    assert_eq!(finishes.get(), 5);
}

#[gpui::test]
fn an_animation_survives_redraws_and_restarts_for_new_content(cx: &mut TestAppContext) {
    use muxy_ui::motion::{Animate, Easing};
    use std::time::Duration;

    let id = Rc::new(Cell::new(0_usize));
    let progress = Rc::new(Cell::new(None));
    let item = id.clone();
    let seen = progress.clone();
    let cx = show(cx, move |style| {
        let record = seen.clone();
        Stack::new(style).animate(
            ("open", item.get()),
            Duration::from_secs(1),
            Easing::EaseOutQuint,
            move |card, delta| {
                record.set(Some(delta));
                card.opacity(delta)
            },
        )
    });
    let initial = progress.take().expect("initial frame");
    cx.executor().advance_clock(Duration::from_millis(500));
    redraw(cx);
    let mid = progress.take().expect("intermediate frame");
    assert!(mid > initial);
    id.set(1);
    redraw(cx);
    assert!(progress.take().expect("new content") < mid);
}

#[gpui::test]
fn an_ordered_anchor_and_a_stack_share_hit_precedence(cx: &mut TestAppContext) {
    let order = Rc::new(Cell::new(2));
    let priority = order.clone();
    let hits = Rc::new(RefCell::new(Vec::new()));
    let pressed = hits.clone();
    let cx = show(cx, move |style| {
        let surface = |name| {
            let pressed = pressed.clone();
            Stack::new(style).size(px(80.0)).occlude(true).on_press(
                MouseButton::Left,
                move |_, _, _| {
                    pressed.borrow_mut().push(name);
                },
            )
        };
        Stack::new(style)
            .fill()
            .child(
                Anchored::new(surface("popup"))
                    .position(point(px(0.), px(0.)))
                    .order(priority.get()),
            )
            .child(surface("panel").order(0))
    });
    let target = point(px(20.0), px(20.0));
    cx.simulate_click(target, Modifiers::none());
    order.set(-1);
    redraw(cx);
    cx.simulate_click(target, Modifiers::none());
    assert_eq!(hits.take(), ["popup", "panel"]);
}

#[gpui::test]
fn grid_routes_pointer_input_across_columns_and_rows(cx: &mut TestAppContext) {
    use muxy_ui::Grid;
    let hits = Rc::new(RefCell::new(Vec::new()));
    let log = hits.clone();
    let cx = show(cx, move |style| {
        Grid::new(style, 2)
            .width(px(120.0))
            .height(px(60.0))
            .children((0..4).map(|row| {
                let log = log.clone();
                Stack::new(style)
                    .height(px(30.0))
                    .on_press(MouseButton::Left, move |_, _, _| log.borrow_mut().push(row))
            }))
    });
    for (x, y) in [(90., 15.), (30., 45.), (90., 45.), (30., 15.)] {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    }
    assert_eq!(hits.take(), [1, 2, 3, 0]);
}

#[gpui::test]
fn responsive_content_is_measured_before_completion_and_painted_after_it(cx: &mut TestAppContext) {
    use muxy_ui::runtime::IntoElement;
    use muxy_ui::{Drawing, Responsive};
    let stages = Rc::new(RefCell::new(Vec::new()));
    let events = stages.clone();
    let cx = show(cx, move |style| {
        let begin = events.clone();
        let child = events.clone();
        let end = events.clone();
        let paint = events.clone();
        let content = style.clone();
        Stack::new(style).fill().child(
            Responsive::new(
                style,
                move |size, _| {
                    begin.borrow_mut().push(("build", Some(size)));
                    Stack::new(&content)
                        .fill()
                        .relative()
                        .child(Measure::new(&content, move |bounds| {
                            child.borrow_mut().push(("measure", Some(bounds.size)));
                        }))
                        .child(
                            Drawing::new(&content, move |bounds, _| {
                                paint.borrow_mut().push(("paint", Some(bounds.size)));
                            })
                            .fill(),
                        )
                        .into_any_element()
                },
                move || end.borrow_mut().push(("done", None)),
            )
            .id("responsive")
            .role(gpui::Role::Group)
            .label("Results")
            .test_selector(|| "responsive".into()),
        )
    });
    for extent in [size(px(360.), px(120.)), size(px(580.), px(240.))] {
        cx.simulate_resize(extent);
        stages.borrow_mut().clear();
        redraw(cx);
        assert_eq!(
            stages.take(),
            [
                ("build", Some(extent)),
                ("measure", Some(extent)),
                ("done", None),
                ("paint", Some(extent))
            ]
        );
    }
    assert_eq!(
        cx.debug_bounds("responsive").is_some(),
        cfg!(all(debug_assertions, feature = "test-support"))
    );
    #[cfg(feature = "test-support")]
    {
        assert!(
            muxy_ui::testing::accessibility_tree(cx)
                .iter()
                .any(|entry| entry["label"] == "Results")
        );
    }
}

#[gpui::test]
fn width_changes_notify_only_when_the_last_reported_width_is_exceeded(cx: &mut TestAppContext) {
    use gpui::AppContext;
    let owner = cx.new(|_| ());
    let changes = Rc::new(Cell::new(0));
    let notified = changes.clone();
    let _observation =
        cx.update(|cx| cx.observe(&owner, move |_, _| notified.set(notified.get() + 1)));
    let width = Rc::new(Cell::new(px(0.0)));
    let reported = width.clone();
    let available = Rc::new(Cell::new(px(80.)));
    let parent = available.clone();
    let cx = show(cx, move |style| {
        Stack::new(style)
            .relative()
            .width(parent.get())
            .height(px(10.))
            .child(Measure::width_changes(
                style,
                reported.clone(),
                px(2.),
                owner.entity_id(),
            ))
    });
    assert_eq!(width.get(), available.get());
    changes.set(0);
    available.set(px(82.));
    redraw(cx);
    assert_eq!(changes.get(), 0);
    available.set(px(83.));
    redraw(cx);
    redraw(cx);
    assert_eq!(changes.get(), 1);
    assert_eq!(width.get(), available.get());
    available.set(px(75.));
    redraw(cx);
    assert_eq!(changes.get(), 2);
}

#[gpui::test]
fn focus_reveal_waits_for_the_focused_row_and_is_consumed_once(cx: &mut TestAppContext) {
    let selected = cx.update(|cx| cx.focus_handle());
    let other = cx.update(|cx| cx.focus_handle());
    let focused = selected.clone();
    let pending = Rc::new(Cell::new(true));
    let trigger = pending.clone();
    let reveals = Rc::new(Cell::new(0));
    let requests = reveals.clone();
    let cx = show(cx, move |style| {
        let requests = requests.clone();
        Stack::new(style)
            .fill()
            .child(Stack::new(style).id("other").track_focus(&other))
            .child(
                Stack::new(style)
                    .id("row")
                    .relative()
                    .size(px(50.))
                    .track_focus(&focused)
                    .child(Measure::reveal(
                        style,
                        focused.clone(),
                        trigger.clone(),
                        false,
                    )),
            )
            .child(gpui::canvas(
                move |_, window, _| {
                    if window.take_autoscroll().is_some() {
                        requests.set(requests.get() + 1);
                    }
                },
                |_, (), _, _| {},
            ))
    });
    assert!(pending.get());
    assert_eq!(reveals.get(), 0);
    cx.update(|window, cx| selected.focus(window, cx));
    redraw(cx);
    redraw(cx);
    assert!(!pending.get());
    assert_eq!(reveals.get(), 1);
}

gpui::actions!(drag_test, [Zoom]);

#[gpui::test]
fn window_drag_moves_on_first_press_and_dispatches_zoom_on_double_click(cx: &mut TestAppContext) {
    use muxy_ui::controls::WindowDragArea;
    let focus = cx.update(|cx| cx.focus_handle());
    let active = focus.clone();
    let events = Rc::new(RefCell::new(Vec::new()));
    let captured = events.clone();
    let cx = show(cx, move |style| {
        let drag = captured.clone();
        let zoom = captured.clone();
        Stack::new(style)
            .track_focus(&active)
            .on_action(move |_: &Zoom, _, _| zoom.borrow_mut().push("zoom"))
            .child(
                WindowDragArea::new(style, ("drag", 7usize))
                    .on_drag(move |_, _, _| drag.borrow_mut().push("drag"), Zoom)
                    .size(px(100.)),
            )
    });
    cx.update(|window, cx| focus.focus(window, cx));
    let position = point(px(10.), px(10.));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), ["drag"]);
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    cx.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    assert!(events.borrow().is_empty());
    cx.simulate_event(gpui::MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
    assert_eq!(events.take(), ["zoom"]);
}

#[gpui::test]
fn decorated_menu_rows_and_their_panel_keep_keyboard_activation(cx: &mut TestAppContext) {
    use gpui::{Context, FocusHandle, IntoElement, Render, Window};
    use muxy_ui::menu::{FlatMenu, Host, Item, List, Popup};
    struct Panel {
        menu: FlatMenu<u8>,
        focus: FocusHandle,
        item: FocusHandle,
        selected: Option<u8>,
    }
    impl Host<u8, false> for Panel {
        fn menu(&mut self) -> Option<&mut FlatMenu<u8>> {
            Some(&mut self.menu)
        }
        fn finish(&mut self, command: Option<u8>, _: &mut Window, _: &mut Context<Self>) {
            self.selected = command;
        }
    }
    impl Render for Panel {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let s = style();
            Popup {
                theme: &s.theme,
                metrics: s.metrics,
                focus: &self.focus,
            }
            .list(
                &self.menu,
                List::Anchored("menu"),
                window,
                cx,
                |command, label, row| {
                    row.when(command == 7, |row| row.track_focus(&self.item))
                        .key_context("Panel")
                        .child(label)
                },
            )
            .key_context("Workspace")
        }
    }
    cx.update(|cx| {
        muxy_ui::shortcuts::register(muxy_ui::shortcuts::defaults(), cx);
        cx.bind_keys([gpui::KeyBinding::new(
            "ctrl-k",
            muxy_ui::components::ActivateButton,
            Some("Panel && Button"),
        )]);
    });
    let (panel, cx) = cx.add_window_view(|window, cx| {
        let item = cx.focus_handle();
        item.focus(window, cx);
        Panel {
            menu: FlatMenu::new(
                vec![Item::action("Choose", 7), Item::action("Other", 9)],
                gpui::Point::default(),
            )
            .highlight_first(),
            focus: cx.focus_handle(),
            item,
            selected: None,
        }
    });
    cx.simulate_keystrokes("ctrl-k");
    assert_eq!(panel.read_with(cx, |panel, _| panel.selected), Some(7));
    let focus = panel.read_with(cx, |panel, _| panel.focus.clone());
    cx.update(|window, cx| focus.focus(window, cx));
    cx.simulate_keystrokes("down enter");
    assert_eq!(panel.read_with(cx, |panel, _| panel.selected), Some(9));
    cx.simulate_keystrokes("up enter");
    assert_eq!(panel.read_with(cx, |panel, _| panel.selected), Some(7));
    cx.simulate_keystrokes("escape");
    assert_eq!(panel.read_with(cx, |panel, _| panel.selected), None);
}

#[gpui::test]
fn return_runs_the_flat_menu_row_the_pointer_lights(cx: &mut TestAppContext) {
    use gpui::{Context, FocusHandle, IntoElement, Render, Window};
    use muxy_ui::menu::{FlatMenu, Host, Item, List, Popup};
    struct Panel {
        menu: FlatMenu<u8>,
        focus: FocusHandle,
        ran: Vec<u8>,
    }
    impl Host<u8, false> for Panel {
        fn menu(&mut self) -> Option<&mut FlatMenu<u8>> {
            Some(&mut self.menu)
        }
        fn finish(&mut self, command: Option<u8>, _: &mut Window, _: &mut Context<Self>) {
            self.ran.extend(command);
        }
    }
    impl Render for Panel {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let s = style();
            Popup {
                theme: &s.theme,
                metrics: s.metrics,
                focus: &self.focus,
            }
            .list(
                &self.menu,
                List::Anchored("menu"),
                window,
                cx,
                |command, label, row| {
                    row.test_selector(move || format!("row-{command}"))
                        .child(label)
                },
            )
        }
    }
    cx.update(|cx| muxy_ui::shortcuts::register(muxy_ui::shortcuts::defaults(), cx));
    let (panel, cx) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Panel {
            menu: FlatMenu::new(
                vec![
                    Item::action("First", 1),
                    Item::action("Second", 2),
                    Item::action("Third", 3),
                    Item::action("Blocked", 4).enabled(false),
                ],
                gpui::Point::default(),
            ),
            focus,
            ran: Vec::new(),
        }
    });
    let ran = |panel: &gpui::Entity<Panel>, cx: &mut VisualTestContext| {
        panel.update(cx, |panel, _| std::mem::take(&mut panel.ran))
    };
    let third = cx.debug_bounds("row-3").expect("third row").center();
    let blocked = cx.debug_bounds("row-4").expect("blocked row").center();
    cx.simulate_keystrokes("down");
    cx.simulate_mouse_move(third, None, Modifiers::none());
    cx.simulate_keystrokes("x enter");
    assert_eq!(ran(&panel, cx), [3]);
    cx.simulate_keystrokes("up enter");
    assert_eq!(ran(&panel, cx), [2], "arrows go on from the pointed row");
    cx.simulate_mouse_move(third, None, Modifiers::none());
    cx.simulate_mouse_move(blocked, None, Modifiers::none());
    cx.simulate_keystrokes("enter");
    assert_eq!(ran(&panel, cx), [0u8; 0], "nothing is lit on a blocked row");
}

#[gpui::test]
fn outlined_button_activates_once_without_pressing_the_header(cx: &mut TestAppContext) {
    use muxy_ui::controls::{Button, ButtonKind};

    let hits = Rc::new(RefCell::new(Vec::new()));
    let events = hits.clone();
    let cx = show(cx, move |style| {
        let header = events.clone();
        let button = events.clone();
        Stack::block(style)
            .size(px(200.))
            .on_press(MouseButton::Left, move |_, _, _| {
                header.borrow_mut().push("header");
            })
            .child(
                Button::new(style, "browse", "Browse")
                    .kind(ButtonKind::Outlined)
                    .on_activate(move |_, _, _| button.borrow_mut().push("button")),
            )
    });
    cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
    assert_eq!(hits.take(), ["button"]);
    cx.simulate_click(point(px(10.), px(160.)), Modifiers::none());
    assert_eq!(hits.take(), ["header"]);
}

#[derive(Debug, PartialEq)]
enum SliderEvent {
    Start(f32),
    Commit(Option<f32>),
    Click,
    Overlay,
}

fn slider_surface<'a>(
    cx: &'a mut TestAppContext,
    events: &Rc<RefCell<Vec<SliderEvent>>>,
) -> &'a mut VisualTestContext {
    use muxy_ui::controls::{self, SLIDER_WIDTH, SliderDrag};

    let drag = SliderDrag::default();
    let pending = Rc::new(Cell::new(None));
    let events = events.clone();
    show(cx, move |style| {
        let start = drag.clone();
        let initial = pending.clone();
        let preview = pending.clone();
        let final_value = pending.clone();
        let starts = events.clone();
        let commits = events.clone();
        let clicks = events.clone();
        let presses = events.clone();
        let width = style.metrics.scaled(SLIDER_WIDTH);
        let slider = controls::slider(
            style,
            "volume",
            "Volume",
            0.0,
            (0.0, 1.0),
            move |grab, _, _| {
                let fraction = start.start(grab);
                assert_eq!(initial.replace(Some(fraction)), None);
                starts.borrow_mut().push(SliderEvent::Start(fraction));
            },
            |_, _, _| {},
        );
        let surface = Stack::block(style)
            .id("surface")
            .width(width + px(60.0))
            .height(px(80.0))
            .slider_drag(
                &drag,
                move |fraction, _, _| {
                    assert!(preview.replace(Some(*fraction)).is_some());
                },
                move |(), _, _| {
                    commits
                        .borrow_mut()
                        .push(SliderEvent::Commit(final_value.take()));
                },
            )
            .child(
                Stack::block(style)
                    .id("consuming-wrapper")
                    .on_click(move |_, _, cx| {
                        clicks.borrow_mut().push(SliderEvent::Click);
                        cx.stop_propagation();
                    })
                    .child(slider),
            );
        Stack::block(style).relative().child(surface).child(
            Stack::block(style)
                .absolute()
                .left(width)
                .top(Length::ZERO)
                .size(px(50.0))
                .occlude(true)
                .on_press(MouseButton::Left, move |_, _, cx| {
                    presses.borrow_mut().push(SliderEvent::Overlay);
                    cx.stop_propagation();
                }),
        )
    })
}

#[gpui::test]
fn slider_commits_before_a_descendant_consumes_the_click(cx: &mut TestAppContext) {
    use SliderEvent::{Click, Commit, Start};

    let events = Rc::default();
    let cx = slider_surface(cx, &events);
    let at = point(
        style().metrics.scaled(muxy_ui::controls::SLIDER_WIDTH) / 2.0,
        px(10.0),
    );
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), [Start(0.5)]);
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), [Commit(Some(0.5)), Click]);
    cx.simulate_mouse_move(at, None, Modifiers::none());
    assert_eq!(events.take(), Vec::<SliderEvent>::new());
}

#[gpui::test]
fn chorded_movement_neither_previews_nor_commits_a_left_grab(cx: &mut TestAppContext) {
    use SliderEvent::{Commit, Start};

    let events = Rc::default();
    let cx = slider_surface(cx, &events);
    let width = style().metrics.scaled(muxy_ui::controls::SLIDER_WIDTH);
    let start = point(width / 4.0, px(10.0));
    let held = point(width / 2.0, px(10.0));
    let other = point(width * 0.75, px(10.0));
    let outside = point(width + px(90.0), px(10.0));
    for button in [MouseButton::Right, MouseButton::Middle] {
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(held, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_down(held, button, Modifiers::none());
        cx.simulate_mouse_move(other, button, Modifiers::none());
        cx.simulate_mouse_up(outside, button, Modifiers::none());
        assert_eq!(events.take(), [Start(0.25)]);
        cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        assert_eq!(events.take(), [Commit(Some(0.5))]);
    }
}

fn nested_slider(
    style: &muxy_ui::Style,
    events: Rc<RefCell<Vec<&'static str>>>,
) -> Stack<muxy_ui::Identified> {
    use muxy_ui::controls::{self, SliderDrag};

    let drag = SliderDrag::default();
    let preview = events.clone();
    Stack::block(style)
        .id("surface")
        .height(px(60.0))
        .slider_drag(
            &drag,
            move |_, _, _| preview.borrow_mut().push("preview"),
            move |(), _, _| events.borrow_mut().push("commit"),
        )
        .child(controls::slider(
            style,
            "volume",
            "Volume",
            0.0,
            (0.0, 1.0),
            move |grab, _, _| {
                drag.start(grab);
            },
            |_, _, _| {},
        ))
}

fn nested_pan(
    style: &muxy_ui::Style,
    events: Rc<RefCell<Vec<&'static str>>>,
) -> Stack<muxy_ui::Identified> {
    Stack::block(style).id("inner-pan").height(px(60.0)).pan(
        &muxy_ui::PanState::default(),
        |_| Some(point(0.0, 0.0)),
        px(100.0),
        move |_, _, _| events.borrow_mut().push("inner pan"),
    )
}

#[gpui::test]
fn nested_slider_and_pan_do_not_start_the_parent_pan(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = events.clone();
    let cx = show(cx, move |style| {
        let start = log.clone();
        let pan = log.clone();
        Stack::block(style)
            .id("outer")
            .fill()
            .pan(
                &muxy_ui::PanState::default(),
                move |_| {
                    start.borrow_mut().push("start");
                    Some(point(0.0, 0.0))
                },
                px(100.0),
                move |_, _, _| pan.borrow_mut().push("pan"),
            )
            .child(nested_slider(style, log.clone()))
            .child(nested_pan(style, log.clone()))
    });
    for (y, expected) in [
        (10., &["preview", "commit"][..]),
        (90., &["inner pan"]),
        (150., &["start", "pan"]),
    ] {
        cx.simulate_mouse_down(point(px(10.), px(y)), MouseButton::Left, Modifiers::none());
        let to = point(px(50.), px(y));
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        assert_eq!(events.take(), expected);
    }
}

#[gpui::test]
fn nested_slider_keeps_parent_presses_and_clicks_without_dragging_its_payload(
    cx: &mut TestAppContext,
) {
    use gpui::AppContext;

    let events = Rc::new(RefCell::new(Vec::new()));
    let log = events.clone();
    let cx = show(cx, move |style| {
        let press = log.clone();
        let click = log.clone();
        let drag = log.clone();
        Stack::block(style)
            .id("outer")
            .fill()
            .on_press(MouseButton::Left, move |_, _, _| {
                press.borrow_mut().push("press");
            })
            .on_click(move |_, _, _| click.borrow_mut().push("click"))
            .draggable(42, move |_, _, _, cx| {
                drag.borrow_mut().push("drag");
                cx.new(|_| gpui::Empty)
            })
            .child(nested_slider(style, log.clone()))
            .child(nested_pan(style, log.clone()))
    });
    let start = point(px(10.), px(10.));
    let outside = point(px(50.), px(150.));
    let inner = point(px(10.), px(90.));
    cx.simulate_mouse_down(inner, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(px(50.), px(90.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(inner, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), ["inner pan"]);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    redraw(cx);
    cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), ["press", "preview", "commit", "click"]);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    redraw(cx);
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    assert_eq!(events.take(), ["press", "commit"]);
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), ["press", "drag"]);
}

#[gpui::test]
fn an_occluding_press_finishes_the_slider_before_the_overlay_handles_it(cx: &mut TestAppContext) {
    use SliderEvent::{Commit, Overlay, Start};

    let events = Rc::default();
    let cx = slider_surface(cx, &events);
    let width = style().metrics.scaled(muxy_ui::controls::SLIDER_WIDTH);
    let start = point(width / 4.0, px(10.0));
    let cover = point(width + px(20.0), px(10.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    redraw(cx);
    cx.simulate_mouse_down(cover, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), [Start(0.25), Commit(Some(0.25)), Overlay]);
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(cover, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), Vec::<SliderEvent>::new());
}

#[gpui::test]
fn each_slider_grab_commits_its_own_final_value_once(cx: &mut TestAppContext) {
    use SliderEvent::{Commit, Start};

    let events = Rc::default();
    let cx = slider_surface(cx, &events);
    let width = style().metrics.scaled(muxy_ui::controls::SLIDER_WIDTH);
    let start = point(width / 4.0, px(10.0));
    let next = point(width / 2.0, px(10.0));
    let outside = point(width + px(90.0), px(10.0));
    for lost_at in [Some(next), Some(outside), None] {
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(next, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::none());
        assert_eq!(*events.borrow(), [Start(0.25)]);
        if let Some(at) = lost_at {
            cx.simulate_mouse_move(at, None, Modifiers::none());
        } else {
            cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        }
        assert_eq!(events.take(), [Start(0.25), Commit(Some(0.5))]);
        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        assert_eq!(events.take(), Vec::<SliderEvent>::new());
    }
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(next, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), [Start(0.25), Commit(Some(0.25)), Start(0.5)]);
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), [Commit(Some(0.25))]);
}

#[gpui::test]
fn pan_preserves_the_host_child_measurement_and_stops_on_a_consumed_click(cx: &mut TestAppContext) {
    let count = Rc::new(Cell::new(None));
    let measured = count.clone();
    let clicks = Rc::new(Cell::new(0));
    let consumed = clicks.clone();
    let state = muxy_ui::PanState::default();
    let cx = show(cx, move |style| {
        let report = measured.clone();
        let child = consumed.clone();
        Stack::block(style)
            .measure_children(move |children| report.set(Some(children.len())))
            .id("pannable")
            .size(px(100.0))
            .pan(
                &state,
                |_| Some(point(0.0, 0.0)),
                px(100.0),
                |_, _, _| panic!("pan resumed after release"),
            )
            .child(
                Stack::block(style)
                    .id("item")
                    .fill()
                    .on_click(move |_, _, cx| {
                        child.set(child.get() + 1);
                        cx.stop_propagation();
                    }),
            )
    });
    assert_eq!(count.get(), Some(1));
    let at = point(px(10.0), px(10.0));
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(clicks.get(), 1);
    cx.simulate_mouse_move(
        point(px(50.0), px(50.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
}

#[gpui::test]
fn pan_is_keyed_to_the_surface_across_redraws(cx: &mut TestAppContext) {
    let identity = Rc::new(Cell::new(0_usize));
    let key = identity.clone();
    let moves = Rc::new(RefCell::new(Vec::new()));
    let output = moves.clone();
    let cx = show(cx, move |style| {
        let output = output.clone();
        Stack::block(style)
            .id(("editor", key.get()))
            .size(px(100.0))
            .pan(
                &muxy_ui::PanState::default(),
                |_| Some(point(0.0, 0.0)),
                px(100.0),
                move |offset, _, _| output.borrow_mut().push(*offset),
            )
    });
    let from = point(px(10.0), px(10.0));
    let to = point(px(60.0), px(35.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    redraw(cx);
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    assert_eq!(moves.take(), [point(0.5, 0.25)]);
    identity.set(1);
    redraw(cx);
    cx.simulate_mouse_move(from, MouseButton::Left, Modifiers::none());
    assert_eq!(moves.take(), Vec::<gpui::Point<f32>>::new());
}

#[gpui::test]
fn list_scrollbar_stops_dragging_on_a_new_press_and_on_button_loss(cx: &mut TestAppContext) {
    use muxy_ui::runtime::IntoElement;
    use muxy_ui::scrollbar::ListScrollbar;
    use muxy_ui::{VirtualList, VirtualListState};

    let state = VirtualListState::new(100, px(0.0));
    let rows = state.clone();
    let scrollbar = ListScrollbar::default();
    let cx = show(cx, move |style| {
        let row = style.clone();
        Stack::new(style)
            .id("results")
            .height(px(120.0))
            .child(
                VirtualList::new(style, &rows, move |_, _, _| {
                    Stack::block(&row).height(px(20.0)).into_any_element()
                })
                .width(px(100.0))
                .height(Length::FULL),
            )
            .child(rows.scrollbar(&scrollbar, style))
    });
    let bounds = state.viewport_bounds();
    let top = point(bounds.right() + px(5.0), bounds.top() + px(5.0));
    let mid = point(top.x, bounds.center().y);
    let away = point(bounds.left() + px(10.0), bounds.bottom() - px(2.0));
    cx.simulate_mouse_down(top, MouseButton::Left, Modifiers::none());
    redraw(cx);
    cx.simulate_mouse_move(mid, MouseButton::Left, Modifiers::none());
    redraw(cx);
    let held = state.logical_scroll_top();
    assert!(held.item_ix > 0);
    cx.simulate_mouse_down(away, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(top, MouseButton::Left, Modifiers::none());
    redraw(cx);
    assert_eq!(state.logical_scroll_top(), held);
    cx.simulate_mouse_down(top, MouseButton::Left, Modifiers::none());
    redraw(cx);
    let sought = state.logical_scroll_top();
    assert!(sought.item_ix < held.item_ix);
    cx.simulate_mouse_move(away, None, Modifiers::none());
    cx.simulate_mouse_move(mid, MouseButton::Left, Modifiers::none());
    redraw(cx);
    assert_eq!(state.logical_scroll_top(), sought);
    cx.simulate_mouse_down(mid, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::none());
    redraw(cx);
    let released = state.logical_scroll_top();
    assert!(released.item_ix > sought.item_ix);
    cx.simulate_mouse_move(top, MouseButton::Left, Modifiers::none());
    redraw(cx);
    assert_eq!(state.logical_scroll_top(), released);
}

#[gpui::test]
fn panel_resize_clears_the_grab_before_saving_and_before_a_new_press(cx: &mut TestAppContext) {
    use muxy_ui::panel::{
        PanelFrame, PanelMode, PanelPlacement, PanelPosition, PanelResizeState, PanelSizeBounds,
        PanelSizing,
    };

    let drag = PanelResizeState::default();
    let state = drag.clone();
    let sizes = Rc::new(RefCell::new(Vec::new()));
    let log = sizes.clone();
    let cx = show(cx, move |style| {
        let placement = PanelPlacement::new("tools", PanelPosition::Right, PanelMode::Pinned);
        let sizing = PanelSizing::new(
            &placement,
            200.0,
            PanelSizeBounds::new(80.0, 360.0),
            state.clone(),
        );
        let active = state.clone();
        let output = log.clone();
        PanelFrame::new(
            placement,
            sizing,
            Stack::new(style),
            Stack::new(style),
            move |value, _, _| output.borrow_mut().push((value, active.is_active())),
            style.clone(),
        )
    });
    let edge = point(px(1.0), px(20.0));
    let inside = point(px(51.0), px(20.0));
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    assert!(drag.is_active());
    cx.simulate_mouse_move(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(sizes.take(), [(150.0, true), (150.0, false)]);
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    assert!(drag.is_active());
    cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
    assert!(!drag.is_active());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(sizes.take(), Vec::<(f32, bool)>::new());
}

#[gpui::test]
fn profiling_brackets_each_child_phase_and_preserves_view_caching(cx: &mut TestAppContext) {
    use gpui::AppContext;
    use muxy_ui::{CachedRegion, RenderPhase, profile};

    struct Guard(Rc<Cell<Option<RenderPhase>>>);

    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.set(None);
        }
    }

    let current = Rc::new(Cell::new(None));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let rendered = Rc::new(Cell::new(0));
    let count = rendered.clone();
    let child = cx.new(|_| {
        super::Surface(move |style: &muxy_ui::Style| {
            count.set(count.get() + 1);
            Stack::block(style).fill()
        })
    });
    let view = child.clone();
    let phases = calls.clone();
    let active = current.clone();
    let (parent, cx) = cx.add_window_view(|_, _| {
        super::Surface(move |_: &muxy_ui::Style| {
            let outer = active.clone();
            let inner = active.clone();
            let phases = phases.clone();
            let content = profile(CachedRegion::full_size(view.clone()), move |phase| {
                assert_eq!(inner.get(), Some(phase));
                phases.borrow_mut().push(phase);
            });
            profile(content, move |phase| {
                assert_eq!(outer.replace(Some(phase)), None);
                Guard(outer.clone())
            })
        })
    });
    let initial = rendered.get();
    assert!(initial > 0);
    calls.borrow_mut().clear();
    parent.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(rendered.get(), initial);
    assert_eq!(current.get(), None);
    assert_eq!(
        calls.take(),
        [
            RenderPhase::Layout,
            RenderPhase::Prepaint,
            RenderPhase::Paint
        ]
    );
    child.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(rendered.get() > initial);
}

#[gpui::test]
fn a_control_that_takes_the_keyboard_below_the_fold_scrolls_into_view(cx: &mut TestAppContext) {
    let cx = show(cx, |style| {
        Scroll::new(style, "fields")
            .width(px(120.0))
            .height(px(80.0))
            .test_selector(|| "fields".into())
            .child(Stack::new(style).height(px(300.0)).shrink(0.0))
            .child(
                Stack::new(style)
                    .id("field")
                    .height(px(20.0))
                    .shrink(0.0)
                    .tab_stop(true)
                    .test_selector(|| "field".into()),
            )
    });
    let region = cx.debug_bounds("fields").expect("region");
    let hidden = cx.debug_bounds("field").expect("field");
    assert!(hidden.top() >= region.bottom());
    cx.update(gpui::Window::focus_next);
    redraw(cx);
    redraw(cx);
    let shown = cx.debug_bounds("field").expect("field");
    assert!(
        shown.top() >= region.top() && shown.bottom() <= region.bottom(),
        "{shown:?} is outside {region:?}"
    );
}

#[gpui::test]
fn a_control_outside_a_scrolled_region_takes_the_keyboard_without_moving_it(
    cx: &mut TestAppContext,
) {
    let state = ScrollState::new();
    let region = state.clone();
    let cx = show(cx, move |style| {
        Stack::new(style)
            .direction(Direction::Column)
            .child(
                Stack::new(style)
                    .id("search")
                    .height(px(20.0))
                    .shrink(0.0)
                    .tab_stop(true),
            )
            .child(
                Scroll::with_state(style, "list", &region)
                    .width(px(120.0))
                    .height(px(80.0))
                    .child(Stack::new(style).height(px(300.0)).shrink(0.0)),
            )
    });
    state.set_offset(point(px(0.0), px(-120.0)));
    redraw(cx);
    let scrolled = state.offset();
    assert_eq!(scrolled, point(px(0.0), px(-120.0)));
    cx.update(gpui::Window::focus_next);
    redraw(cx);
    redraw(cx);
    assert_eq!(state.offset(), scrolled);
}
