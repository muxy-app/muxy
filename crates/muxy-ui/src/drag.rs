use std::rc::Rc;

use gpui::{
    App, DispatchPhase, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Styled, Window, canvas,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Moved(Point<Pixels>),
    Released(Point<Pixels>),
    Lost,
}

pub fn track_drag(
    window: &mut Window,
    on_pointer: impl Fn(Pointer, &mut Window, &mut App) -> bool + 'static,
) {
    let on_pointer = Rc::new(on_pointer);
    let on_move = on_pointer.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let pointer = if event.pressed_button == Some(MouseButton::Left) {
            Pointer::Moved(event.position)
        } else {
            Pointer::Lost
        };
        if on_move(pointer, window, cx) {
            cx.stop_propagation();
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture
            && event.button == MouseButton::Left
            && on_pointer(Pointer::Released(event.position), window, cx)
        {
            cx.stop_propagation();
        }
    });
}

pub fn drag_tracker(
    on_pointer: impl Fn(Pointer, &mut Window, &mut App) -> bool + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| track_drag(window, on_pointer),
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Modifiers, Render, TestAppContext, point, px};

    struct Tracker(Vec<Pointer>);

    impl Render for Tracker {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            drag_tracker(cx.processor(|tracker, pointer, _, _| {
                tracker.0.push(pointer);
                false
            }))
        }
    }

    #[gpui::test]
    fn drag_ignores_right_release_and_detects_a_lost_left_button(cx: &mut TestAppContext) {
        let (tracker, cx) = cx.add_window_view(|_, _| Tracker(Vec::new()));
        cx.run_until_parked();
        let at = point(px(10.0), px(20.0));
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        tracker.read_with(cx, |tracker, _| {
            assert_eq!(
                tracker.0,
                [Pointer::Moved(at), Pointer::Lost, Pointer::Released(at)]
            );
        });
    }
}
