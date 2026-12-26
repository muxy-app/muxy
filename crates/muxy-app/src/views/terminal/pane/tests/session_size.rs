use super::*;
use muxy_ui::runtime;

fn frame(size: Size, seq: u64) -> ScreenFrame {
    ScreenFrame {
        size,
        graphics: None,
        seq,
        reset: true,
        rows: Vec::new(),
        cursor: Cursor {
            shape: muxy_protocol::CursorShape::default(),
            row: 0,
            col: 0,
            visible: true,
        },
        modes: Modes::default(),
    }
}

fn moved(x: f32) -> runtime::MouseMoveEvent {
    runtime::MouseMoveEvent {
        position: point(px(x), px(5.0)),
        ..runtime::MouseMoveEvent::default()
    }
}

#[muxy_ui::test]
fn working_in_a_pane_takes_back_a_size_another_client_changed(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    let cx = cx.add_empty_window();
    let requested = record(&pane, cx, |event| match event {
        PaneEvent::Viewport(size) => Some(*size),
        _ => None,
    });
    let phone = Size { cols: 8, rows: 2 };
    let mut own = None;
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            let viewport = pane.viewport.unwrap();
            own = Some(viewport);

            pane.apply(&frame(viewport, 1), cx);
            pane.mouse_move(&moved(5.0), cx);
            pane.send_text("a", cx);

            pane.apply(&frame(phone, 2), cx);
            pane.mouse_move(&moved(250.0), cx);
            pane.mouse_move(&moved(5.0), cx);
            pane.mouse_move(&moved(15.0), cx);
            assert_eq!(pane.grid.as_ref().unwrap().size, viewport);

            pane.apply(&frame(phone, 3), cx);
            pane.send_text("a", cx);

            pane.apply(&frame(phone, 4), cx);
            pane.set_focused(false, cx);
            pane.set_focused(true, cx);

            pane.apply(&frame(phone, 5), cx);
            pane.mouse_down(
                &runtime::MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(5.0), px(5.0)),
                    ..runtime::MouseDownEvent::default()
                },
                window,
                cx,
            );

            pane.apply(&frame(phone, 6), cx);
            pane.state = PaneState::Exited {
                reason: Some(ExitReason::Ended),
                unavailable: false,
            };
            pane.mouse_move(&moved(5.0), cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(*requested.borrow(), vec![own.unwrap(); 4]);
}
