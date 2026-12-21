use super::show;
use gpui::{Modifiers, MouseButton, MouseMoveEvent, TestAppContext, point, px};
use muxy_ui::drag::Pointer;
use muxy_ui::{Length, Stack};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[gpui::test]
fn capture_ends_once_and_never_steals_the_next_press(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let output = events.clone();
    let active = Rc::new(Cell::new(false));
    let cx = show(cx, move |style| {
        let start = active.clone();
        let armed = active.clone();
        let finish = active.clone();
        let log = output.clone();
        Stack::new(style)
            .width(Length::px(80.))
            .height(Length::px(80.))
            .move_drag(
                move |_, _| armed.get(),
                move |event, _, _| {
                    log.borrow_mut().push(event);
                    if !matches!(event, Pointer::Moved(_)) {
                        finish.set(false);
                    }
                    true
                },
            )
            .child(
                Stack::block(style)
                    .fill()
                    .on_press(MouseButton::Left, move |_, _, cx| {
                        start.set(true);
                        cx.stop_propagation();
                    }),
            )
    });
    let inside = point(px(10.), px(10.));
    let outside = point(px(160.), px(150.));
    for at in [inside, outside] {
        cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
        events.borrow_mut().clear();
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        assert_eq!(events.take(), [Pointer::Moved(at), Pointer::Released(at)]);
    }
    for button in [Some(MouseButton::Right), Some(MouseButton::Left), None] {
        cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
        events.borrow_mut().clear();
        if let Some(button) = button {
            cx.simulate_mouse_down(outside, button, Modifiers::none());
        } else {
            cx.simulate_event(MouseMoveEvent {
                position: outside,
                ..Default::default()
            });
        }
        cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        assert_eq!(events.take(), [Pointer::Lost]);
    }
    cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    assert_eq!(events.take(), [Pointer::Lost, Pointer::Released(inside)]);
}

#[gpui::test]
fn strip_observers_preserve_child_indices_and_distinguish_clipped_targets(cx: &mut TestAppContext) {
    let visible = Rc::new(Cell::new(None));
    let zones = visible.clone();
    let strip = Rc::new(Cell::new(None));
    let cells = strip.clone();
    let cx = show(cx, move |style| {
        let zones = zones.clone();
        let cells = cells.clone();
        Stack::new(style)
            .width(Length::px(90.))
            .height(Length::px(50.))
            .clip(true)
            .child(
                Stack::new(style)
                    .fixed()
                    .measure_strip(move |bounds, clip| {
                        let [_, second] = bounds else {
                            panic!("unexpected child count")
                        };
                        cells.set(Some((*second, clip)));
                        false
                    })
                    .move_drag(|_, _| false, |_, _, _| false)
                    .on_window_press(|_, _, _| {})
                    .child(Stack::block(style).width(Length::px(60.)))
                    .child(
                        Stack::block(style)
                            .relative()
                            .width(Length::px(60.))
                            .height(Length::px(30.))
                            .child(muxy_ui::Measure::drop_zone(style, move |_, area| {
                                zones.set(Some(area));
                            })),
                    ),
            )
    });
    cx.run_until_parked();
    let (second, clip) = strip.get().expect("strip");
    let target = visible.get().expect("drop target");
    assert!(target.size.width > px(0.) && target.size.width < second.size.width);
    assert_eq!(target, second.intersect(&clip));
}

#[gpui::test]
fn field_dropdown_covers_the_native_surface_between_layout_and_paint(cx: &mut TestAppContext) {
    use gpui::{Bounds, size};
    use muxy_ui::{Drawing, popover::below_field};

    let painted = Rc::new(Cell::new(false));
    let painted_menu = painted.clone();
    let cx = show(cx, move |style| {
        let field = Rc::new(Cell::new(Bounds::new(
            point(px(10.), px(10.)),
            size(px(120.), px(24.)),
        )));
        let measured = Rc::new(Cell::new(None));
        let laid_out = measured.clone();
        let cover = Rc::new(Cell::new(None));
        let covered = cover.clone();
        let painted = painted_menu.clone();
        let menu = Stack::block(style).id("results").child(
            Drawing::measured(
                style,
                move |area| laid_out.set(Some(area)),
                move |area, _| {
                    assert_eq!(covered.get(), Some(area));
                    painted.set(true);
                },
            )
            .width(Length::FULL)
            .height(Length::px(30.)),
        );
        Stack::block(style).relative().fill().child(below_field(
            style,
            field,
            muxy_ui::Space::S2,
            menu,
            move |bounds| {
                assert!(bounds.size.width > px(0.) && bounds.size.height > px(0.));
                assert_eq!(measured.get(), Some(bounds));
                cover.set(Some(bounds));
            },
        ))
    });
    cx.run_until_parked();
    assert!(painted.get());
}

#[gpui::test]
fn window_presses_cancel_only_the_previous_grab_in_either_builder_order(cx: &mut TestAppContext) {
    for observer_first in [true, false] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let log = events.clone();
        let active = Rc::new(Cell::new(false));
        let cx = show(cx, move |style| {
            let start = active.clone();
            let armed = active.clone();
            let finish = active.clone();
            let log = log.clone();
            let observer = |stack: Stack| stack.on_window_press(move |_, _, _| start.set(true));
            let drag = |stack: Stack| {
                stack.move_drag(
                    move |_, _| armed.get(),
                    move |event, _, _| {
                        log.borrow_mut().push(event);
                        if !matches!(event, Pointer::Moved(_)) {
                            finish.set(false);
                        }
                        true
                    },
                )
            };
            let stack = Stack::block(style).fill();
            if observer_first {
                drag(observer(stack))
            } else {
                observer(drag(stack))
            }
        });
        let at = point(px(40.), px(20.));
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        assert_eq!(
            events.take(),
            [Pointer::Moved(at), Pointer::Lost, Pointer::Released(at)]
        );
    }
}

#[gpui::test]
fn consuming_a_drag_clears_the_child_click_before_the_next_release(cx: &mut TestAppContext) {
    for deferred in [false, true] {
        check_consumed_release(cx, deferred);
    }
}

fn check_consumed_release(cx: &mut TestAppContext, deferred: bool) {
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let active = Rc::new(Cell::new(false));
    let cx = show(cx, move |style| {
        let start = active.clone();
        let armed = active.clone();
        let finish = active.clone();
        let count = count.clone();
        let layer = Stack::block(style)
            .fill()
            .move_drag(
                move |_, _| armed.get(),
                move |event, window, _| {
                    if !matches!(event, Pointer::Moved(_)) {
                        finish.set(false);
                        window.refresh();
                    }
                    true
                },
            )
            .child(
                Stack::block(style)
                    .id("source")
                    .size(Length::px(80.))
                    .on_press(MouseButton::Left, move |_, _, _| start.set(true))
                    .on_click(move |_, _, _| count.set(count.get() + 1)),
            );
        if deferred {
            Stack::block(style).fill().child(layer.order(1))
        } else {
            layer
        }
    });
    let at = point(px(25.), px(20.));
    let outside = point(px(110.), px(20.));
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_move(
        at + point(px(10.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert_eq!(clicks.get(), 0);
}

#[gpui::test]
fn child_and_strip_measurements_both_run_in_either_order(cx: &mut TestAppContext) {
    for strip_first in [true, false] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let reports = calls.clone();
        let refresh = Rc::new(Cell::new(true));
        let cx = show(cx, move |style| {
            let children = reports.clone();
            let strip = reports.clone();
            let request = refresh.clone();
            let plain = |stack: Stack| {
                stack.measure_children(move |areas| {
                    children.borrow_mut().push(("children", areas[0]));
                })
            };
            let clipped = |stack: Stack| {
                stack.measure_strip(move |areas, clip| {
                    strip
                        .borrow_mut()
                        .push(("strip", areas[0].intersect(&clip)));
                    request.replace(false)
                })
            };
            let body = Stack::block(style)
                .fill()
                .child(Stack::block(style).size(Length::px(60.)));
            if strip_first {
                plain(clipped(body))
            } else {
                clipped(plain(body))
            }
        });
        cx.run_until_parked();
        let order = if strip_first {
            ["strip", "children"]
        } else {
            ["children", "strip"]
        };
        let check_reports = || {
            let observed = calls.take();
            let area = observed.first().expect("prepaint measurements").1;
            for pair in observed.chunks(2) {
                assert_eq!(pair, order.map(|observer| (observer, area)));
            }
        };
        check_reports();
        assert!(cx.update(gpui::Window::simulate_next_frame) > 0);
        cx.run_until_parked();
        check_reports();
    }
}

#[gpui::test]
fn the_last_mouse_blocking_policy_controls_scroll_through_an_overlay(cx: &mut TestAppContext) {
    for scroll_through in [true, false] {
        let events = Rc::new(Cell::new(0));
        let log = events.clone();
        let cx = show(cx, move |style| {
            let log = log.clone();
            let cover = Stack::block(style)
                .absolute()
                .inset(muxy_ui::Sides::ALL, Length::ZERO);
            Stack::block(style)
                .relative()
                .fill()
                .child(
                    Stack::block(style)
                        .fill()
                        .on_scroll(move |_, _, _| log.set(log.get() + 1)),
                )
                .child(if scroll_through {
                    cover.occlude(true).block_mouse_except_scroll()
                } else {
                    cover.block_mouse_except_scroll().occlude(true)
                })
        });
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(10.), px(15.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(40.))),
            ..Default::default()
        });
        assert_eq!(events.get(), i32::from(scroll_through));
    }
}

#[gpui::test]
fn popup_preserves_option_indices_skips_disabled_rows_and_dismisses_outside(
    cx: &mut TestAppContext,
) {
    use muxy_ui::webview::{MenuOption, OptionMenu};
    let choices = Rc::new(RefCell::new(Vec::new()));
    let output = choices.clone();
    let anchor = gpui::Bounds::new(point(px(20.), px(20.)), gpui::size(px(180.), px(24.)));
    let cx = show(cx, move |style| {
        let output = output.clone();
        let options = [
            ("Group", true, true),
            ("Unavailable", false, false),
            ("Open", false, true),
            ("Save", false, true),
        ]
        .map(|(label, heading, enabled)| MenuOption {
            label: label.into(),
            heading,
            enabled,
            selected: false,
        });
        Stack::block(style).relative().fill().child(
            OptionMenu {
                anchor,
                options: options.into(),
            }
            .popup(
                style,
                "options",
                |index, _| ("option", index),
                move |index, _, _| output.borrow_mut().push(*index),
            ),
        )
    });
    let x = anchor.center().x;
    let mut hits = Vec::new();
    for offset in (10_u16..210).step_by(4) {
        cx.simulate_click(
            point(x, anchor.bottom() + px(f32::from(offset))),
            Modifiers::none(),
        );
        hits.extend(choices.take());
    }
    hits.dedup();
    assert_eq!(hits, [Some(2), Some(3), None]);
    cx.simulate_mouse_down(point(px(2.), px(2.)), MouseButton::Left, Modifiers::none());
    assert_eq!(choices.take(), [None]);
}

#[gpui::test]
fn sidebar_reports_every_move_and_release_with_the_current_region(cx: &mut TestAppContext) {
    use muxy_ui::{EdgeEvent, Measure, SidebarEdge};
    let events = Rc::new(RefCell::new(Vec::new()));
    let output = events.clone();
    let edge = SidebarEdge::default();
    let cx = show(cx, move |style| {
        let output = output.clone();
        let state = edge.clone();
        Stack::block(style)
            .fill()
            .relative()
            .child(Measure::sidebar_edge(
                style,
                &edge,
                Length::px(20.),
                px(120.),
                |_| {},
                move |event, _| {
                    output.borrow_mut().push((
                        event,
                        state.at_edge(),
                        state.within_reach(),
                        state.held(),
                    ));
                },
            ))
    });
    for x in [9., 12., 22., 42., 151., 172.] {
        cx.simulate_mouse_move(point(px(x), px(50.)), MouseButton::Left, Modifiers::none());
    }
    let outside = point(px(150.), px(50.));
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    assert_eq!(
        events.take(),
        [
            (EdgeEvent::Edge { held: true }, true, true, true),
            (EdgeEvent::Edge { held: true }, true, true, true),
            (EdgeEvent::Reach { held: true }, false, true, true),
            (EdgeEvent::Reach { held: true }, false, true, true),
            (EdgeEvent::Outside { held: true }, false, false, true),
            (EdgeEvent::Outside { held: true }, false, false, true),
            (EdgeEvent::Outside { held: false }, false, false, false),
            (EdgeEvent::PressOutside, false, false, false),
            (EdgeEvent::Outside { held: false }, false, false, false),
        ]
    );
}

#[test]
fn a_snapshot_preserves_the_native_image_fit_in_wide_and_tall_viewports() {
    use gpui::{
        AppContext, HeadlessAppContext, HeadlessAtlas, NoopTextSystem, PlatformHeadlessRenderer,
        Styled, size,
    };
    use muxy_ui::{Image, Radius, Style};
    use std::sync::Arc;

    #[derive(Default)]
    struct Renderer(Arc<HeadlessAtlas>);

    impl PlatformHeadlessRenderer for Renderer {
        fn sprite_atlas(&self) -> Arc<dyn gpui::PlatformAtlas> {
            self.0.clone()
        }

        fn render_scene(
            &mut self,
            _: &gpui::Scene,
            _: gpui::Size<gpui::DevicePixels>,
        ) -> gpui::Result<()> {
            Ok(())
        }

        fn render_scene_to_image(
            &mut self,
            scene: &gpui::Scene,
            _: gpui::Size<gpui::DevicePixels>,
        ) -> gpui::Result<image::RgbaImage> {
            let [first, second] = scene.polychrome_sprites.as_slice() else {
                return Err(std::io::Error::other("both page frames must render").into());
            };
            assert_eq!(first.bounds.size, second.bounds.size);
            assert_eq!(first.bounds.origin.y, second.bounds.origin.y);
            Ok(image::RgbaImage::default())
        }
    }

    let mut cx = HeadlessAppContext::with_platform(Arc::new(NoopTextSystem), Arc::new(()), || {
        Ok(Some(Box::<Renderer>::default()))
    });
    for (width, height) in [(360., 180.), (180., 360.)] {
        let data = Arc::new(gpui::RenderImage::new([image::Frame::new(
            image::RgbaImage::new(144, 96),
        )]));
        let window = cx
            .open_window(size(px(width * 2.), px(height)), |_, cx| {
                cx.new(|_| {
                    super::Surface(move |style: &Style| {
                        let pane = || {
                            Stack::block(style)
                                .relative()
                                .width(Length::px(width))
                                .height(Length::px(height))
                                .clip(true)
                        };
                        Stack::new(style)
                            .child(pane().child(gpui::img(data.clone()).absolute().size_full()))
                            .child(pane().child(Image::snapshot(
                                style,
                                data.clone(),
                                Radius::px(0.),
                            )))
                    })
                })
            })
            .expect("headless window");
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .expect("draw");
        cx.capture_screenshot(window.into()).expect("inspect scene");
    }
}
