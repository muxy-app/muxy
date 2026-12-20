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
    let cx = show(cx, move |style| {
        Scroll::native(style, "rows", &tracked)
            .height(height * 2.0)
            .width(px(120.0))
            .clip(true)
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
