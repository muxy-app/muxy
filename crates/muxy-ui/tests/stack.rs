use gpui::{
    AccessibleAction, AppContext, Context, Corners, Edges, ElementId, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, MouseUpEvent, Render, Role, TestAppContext, VisualTestContext,
    Window, point, px,
};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{
    BorderWidth, ClickInfo, Identified, Length, Paint, PressInfo, Radius, Sides, Space, Stack,
    Style, TextStyle,
};
use std::cell::Cell;
use std::rc::Rc;

fn style() -> Style {
    Style::new(
        Rc::new(Theme::from_scheme(&ColorScheme::default())),
        Metrics::new(1.5),
    )
}

struct Surface<F>(F);

impl<E: IntoElement, F: Fn(&Style) -> E + 'static> Render for Surface<F> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0(&style())
    }
}

fn show<E: IntoElement>(
    cx: &mut TestAppContext,
    render: impl Fn(&Style) -> E + 'static,
) -> &mut VisualTestContext {
    cx.add_window_view(|_, _| Surface(render)).1
}

#[derive(Debug, PartialEq)]
enum Input {
    Press(PressInfo),
    Click(ClickInfo),
    ParentPress,
    ParentClick,
}

struct Recorder(Vec<Input>);

impl Render for Recorder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = style();
        let child: Stack = Stack::new(&style)
            .width(Length::px(80.0))
            .height(Length::px(80.0))
            .on_press(
                MouseButton::Right,
                cx.listener(|log, press, _, cx| {
                    log.0.push(Input::Press(*press));
                    cx.stop_propagation();
                }),
            )
            .on_press(
                MouseButton::Left,
                cx.listener(|log, press, _, _| {
                    log.0.push(Input::Press(*press));
                }),
            );
        let child: Stack<Identified> =
            child.id("child").on_click(cx.listener(|log, click, _, cx| {
                log.0.push(Input::Click(*click));
                if click.modifiers.shift {
                    cx.stop_propagation();
                }
            }));
        let mut parent = Stack::new(&style).id("parent");
        for button in [MouseButton::Left, MouseButton::Right] {
            parent = parent.on_press(
                button,
                cx.listener(|log, _, _, _| {
                    log.0.push(Input::ParentPress);
                }),
            );
        }
        parent
            .on_click(cx.listener(|log, _, _, _| log.0.push(Input::ParentClick)))
            .child(child)
    }
}

#[gpui::test]
fn identifying_a_stack_preserves_press_handlers_and_clicks_bubble_independently(
    cx: &mut TestAppContext,
) {
    let (log, cx) = cx.add_window_view(|_, _| Recorder(Vec::new()));
    let take = |cx: &mut VisualTestContext| log.update(cx, |log, _| std::mem::take(&mut log.0));
    let down = point(px(11.0), px(21.0));
    let up = point(px(13.0), px(20.0));
    let press = PressInfo {
        button: MouseButton::Right,
        position: down,
        modifiers: Modifiers::alt(),
        click_count: 2,
    };
    cx.simulate_event(MouseDownEvent {
        button: press.button,
        position: down,
        modifiers: press.modifiers,
        click_count: press.click_count,
        first_mouse: false,
    });
    assert_eq!(take(cx), [Input::Press(press)]);
    cx.simulate_mouse_up(up, MouseButton::Right, Modifiers::none());
    assert_eq!(take(cx), []);

    cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::none());
    assert!(matches!(
        take(cx).as_slice(),
        [Input::Press(_), Input::ParentPress]
    ));
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: up,
        modifiers: Modifiers::shift(),
        click_count: 2,
    });
    assert_eq!(
        take(cx),
        [Input::Click(ClickInfo {
            button: Some(MouseButton::Left),
            position: up,
            modifiers: Modifiers::shift(),
            click_count: 2,
        })]
    );

    cx.simulate_click(down, Modifiers::none());
    assert!(matches!(
        take(cx).as_slice(),
        [
            Input::Press(_),
            Input::ParentPress,
            Input::Click(_),
            Input::ParentClick
        ]
    ));
    cx.simulate_mouse_down(down, MouseButton::Middle, Modifiers::none());
    assert_eq!(take(cx), []);
}

#[gpui::test]
fn sides_target_the_requested_layout_edges_and_painted_corners(cx: &mut TestAppContext) {
    let width = px(180.0);
    let cx = show(cx, move |style| {
        Stack::new(style)
            .relative()
            .width(width)
            .height(Space::S10)
            .child(
                Stack::new(style)
                    .width(Space::S10)
                    .margin(Sides::LEFT, -Space::S2)
                    .margin(Sides::TOP, Space::S1)
                    .height(Space::S4)
                    .background(Paint::Surface),
            )
            .child(
                Stack::new(style)
                    .absolute()
                    .inset(Sides::RIGHT, Space::S3)
                    .width(Space::S10)
                    .height(Length::FULL)
                    .border_width(Sides::RIGHT, BorderWidth::Hairline)
                    .border_paint(Paint::Border)
                    .radius_on(Sides::TOP | Sides::LEFT, Radius::SM),
            )
    });
    cx.update(|window, _| {
        let style = style();
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let flow = quads
            .iter()
            .find(|quad| quad.border_widths == Edges::default())
            .expect("flow background");
        let positioned = quads
            .iter()
            .find(|quad| quad.border_widths != Edges::default())
            .expect("positioned border");
        assert_eq!(flow.bounds.left(), style.space(-Space::S2).scale(scale));
        assert_eq!(flow.bounds.top(), style.space(Space::S1).scale(scale));
        assert_eq!(
            positioned.bounds.right(),
            (width - style.space(Space::S3)).scale(scale)
        );
        assert_eq!(
            positioned.border_widths,
            Edges {
                right: style.border_width(BorderWidth::Hairline).scale(scale),
                ..Edges::default()
            }
        );
        let radius = style.radius(Radius::SM).scale(scale);
        assert_eq!(
            positioned.corner_radii,
            Corners {
                top_left: radius,
                top_right: radius,
                bottom_left: radius,
                ..Corners::default()
            }
        );
    });
}

#[gpui::test]
fn occlusion_only_blocks_presses_inside_the_clip(cx: &mut TestAppContext) {
    let hits = Rc::new(Cell::new(0));
    let block = Rc::new(Cell::new(true));
    let blocking = block.clone();
    let behind = hits.clone();
    let cx = show(cx, move |style| {
        let behind = behind.clone();
        Stack::new(style)
            .relative()
            .height(Length::px(60.0))
            .child(
                Stack::new(style)
                    .absolute()
                    .inset(Sides::ALL, Length::ZERO)
                    .on_press(MouseButton::Left, move |_, _, _| {
                        behind.set(behind.get() + 1);
                    }),
            )
            .child(
                Stack::new(style).width(Length::px(50.0)).clip(true).child(
                    Stack::new(style)
                        .width(Length::px(100.0))
                        .shrink(0.0)
                        .occlude(true)
                        .id("overlay")
                        .occlude(blocking.get()),
                ),
            )
    });
    cx.simulate_click(point(px(25.0), px(10.0)), Modifiers::none());
    assert_eq!(hits.get(), 0);
    cx.simulate_click(point(px(75.0), px(10.0)), Modifiers::none());
    assert_eq!(hits.get(), 1);
    block.set(false);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.simulate_click(point(px(25.0), px(10.0)), Modifiers::none());
    assert_eq!(hits.get(), 2);
}

#[gpui::test]
fn a_runtime_selector_survives_identification_and_is_lazy_without_test_support(
    cx: &mut TestAppContext,
) {
    let calls = Rc::new(Cell::new(0));
    let counted = calls.clone();
    let cx = show(cx, move |style| {
        Stack::new(style)
            .test_selector(|| {
                counted.set(counted.get() + 1);
                format!("item-{}", style.metrics.multiplier())
            })
            .id("item")
            .height(Length::px(40.0))
    });
    let enabled = cfg!(all(debug_assertions, feature = "test-support"));
    assert_eq!(calls.get() > 0, enabled);
    assert_eq!(cx.debug_bounds("item-1.5").is_some(), enabled);
}

#[gpui::test]
fn plain_wrappers_preserve_the_accessible_child_and_its_action(cx: &mut TestAppContext) {
    let id = ElementId::from(("entry", 4_usize));
    let expected_id = format!("{id:?}");
    let label = "Working directory";
    let description = "Unsaved changes";
    let cx = show(cx, move |style| {
        Stack::new(style).children([Stack::new(style)
            .id(id.clone())
            .role(Role::Tab)
            .label(label)
            .description(description)
            .selected(true)
            .on_accessible_action(AccessibleAction::Click, |_, _, _| {})])
    });
    cx.simulate_accessibility_activation();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    let tree: serde_json::Value = serde_json::from_str(&json).expect("accessibility JSON");
    let node = tree["nodes"]
        .as_object()
        .expect("nodes")
        .values()
        .find(|node| node["aria"]["label"] == label)
        .expect("accessible child");
    if cfg!(debug_assertions) {
        assert_eq!(node["element_id"], expected_id);
    }
    let aria = &node["aria"];
    assert_eq!(aria["role"], format!("{:?}", Role::Tab));
    assert_eq!(aria["description"], description);
    assert_eq!(aria["selected"], true);
    assert!(
        aria["on_action"]
            .as_array()
            .expect("actions")
            .iter()
            .any(|action| action == &format!("{:?}", AccessibleAction::Click))
    );
}

#[gpui::test]
fn group_hover_local_hover_and_active_styles_restore_in_reverse_order(cx: &mut TestAppContext) {
    let cx = show(cx, |style| {
        Stack::new(style)
            .width(Length::px(100.0))
            .height(Length::px(50.0))
            .group("controls")
            .child(
                Stack::new(style)
                    .id("action")
                    .width(Length::relative(0.5))
                    .height(Length::FULL)
                    .background(Paint::Surface)
                    .group_hover("controls", |state| state.opacity(0.5))
                    .hover(|state| state.background(Paint::Accent))
                    .active(|state| state.opacity(1.0)),
            )
    });
    let painted = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            window
                .painted_quads()
                .into_iter()
                .map(|quad| quad.background)
                .collect::<Vec<_>>()
        })
    };
    let outside = point(px(200.0), px(10.0));
    let beside = point(px(80.0), px(10.0));
    let inside = point(px(20.0), px(10.0));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    let idle = painted(cx);
    cx.simulate_mouse_move(beside, None, Modifiers::none());
    let group = painted(cx);
    assert_ne!(idle, group);
    cx.simulate_mouse_move(inside, None, Modifiers::none());
    let hover = painted(cx);
    assert_ne!(group, hover);
    cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
    assert_ne!(painted(cx), hover);
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(painted(cx), hover);
    cx.simulate_mouse_move(beside, None, Modifiers::none());
    assert_eq!(painted(cx), group);
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    assert_eq!(painted(cx), idle);
}

#[gpui::test]
fn opaque_descendants_inherit_the_surface_text_across_identification(cx: &mut TestAppContext) {
    let inherited = Rc::new(Cell::new(None));
    let captured = inherited.clone();
    show(cx, move |style| {
        let captured = captured.clone();
        Stack::new(style)
            .text_style(TextStyle::BODY)
            .id("parent")
            .text_paint(Paint::FgMuted)
            .child(Stack::new(style).child(gpui::canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let text = window.text_style();
                    captured.set(Some((
                        text.font_size.to_pixels(window.rem_size()),
                        text.color,
                    )));
                },
            )))
    });
    let style = style();
    assert_eq!(
        inherited.get(),
        Some((style.metrics.font_body(), style.theme.fg_muted))
    );
}

#[gpui::test]
fn dragging_delivers_the_payload_and_cancels_the_click(cx: &mut TestAppContext) {
    let dragged = Rc::new(Cell::new(None));
    let received = dragged.clone();
    let cx = show(cx, move |style| {
        let received = received.clone();
        Stack::new(style)
            .id("source")
            .height(Length::px(80.0))
            .on_click(|_, _, _| panic!("drag also clicked"))
            .draggable(42, move |value, _, _, cx| {
                received.set(Some(*value));
                cx.new(|_| gpui::Empty)
            })
    });
    let down = point(px(20.0), px(10.0));
    let to = point(px(50.0), px(20.0));
    cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::none());
    assert!(dragged.get().is_none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    assert_eq!(dragged.get(), Some(42));
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn an_identified_stack_shows_its_tooltip_only_while_hovered(cx: &mut TestAppContext) {
    let cx = show(cx, |style| {
        Stack::new(style)
            .id("trigger")
            .width(Length::px(80.0))
            .height(Length::px(80.0))
            .tooltip("Details")
    });
    let outside = point(px(200.0), px(200.0));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    cx.simulate_mouse_move(point(px(20.0), px(20.0)), None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip:Details").is_some());
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    assert!(cx.debug_bounds("tooltip:Details").is_none());
}
