use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gpui::{
    App, DispatchPhase, GlobalElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Window, WindowId,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Moved(Point<Pixels>),
    Released(Point<Pixels>),
    Lost,
}

type Slot<T> = RefCell<Option<T>>;

#[derive(Debug)]
pub(crate) struct GrabState<T> {
    slot: RefCell<Weak<Slot<T>>>,
}

impl<T> Default for GrabState<T> {
    fn default() -> Self {
        Self {
            slot: RefCell::default(),
        }
    }
}

impl<T: 'static> GrabState<T> {
    pub(crate) fn set(&self, value: Option<T>) {
        if let Some(slot) = self.slot.borrow().upgrade() {
            slot.replace(value);
        }
    }

    pub(crate) fn read<R>(&self, read: impl FnOnce(&T) -> R) -> Option<R> {
        self.slot.borrow().upgrade()?.borrow().as_ref().map(read)
    }

    pub(crate) fn track(
        &self,
        id: &GlobalElementId,
        window: &mut Window,
        update: impl Fn(&mut T, Point<Pixels>, &mut Window, &mut App) -> bool + 'static,
        finish: impl Fn(&mut Window, &mut App) + 'static,
    ) {
        let slot = window.with_element_state(id, |slot: Option<Rc<Slot<T>>>, _| {
            let slot = slot.unwrap_or_default();
            (slot.clone(), slot)
        });
        *self.slot.borrow_mut() = Rc::downgrade(&slot);
        capture_drag(window, move |pointer, window, cx| {
            if let Pointer::Moved(at) = pointer {
                return slot
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|grab| update(grab, at, window, cx));
            }
            if slot.take().is_some() {
                finish(window, cx);
            }
            false
        });
    }
}

#[derive(Clone, Default)]
pub(crate) struct SliderPress {
    pub(crate) blocks_drag: Rc<Cell<bool>>,
}

impl gpui::Global for SliderPress {}

impl SliderPress {
    pub(crate) fn track(
        id: &GlobalElementId,
        window: &mut Window,
        slider: crate::controls::SliderDrag,
    ) {
        let press = window.with_element_state(id, |press: Option<Self>, _| {
            let press = press.unwrap_or_default();
            (press.clone(), press)
        });
        let release = press.clone();
        let movement = press.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if event.button != MouseButton::Left {
                return;
            }
            if phase == DispatchPhase::Capture {
                press.blocks_drag.set(false);
            } else if slider.bounds().is_some() && !cx.has_global::<Self>() {
                cx.set_global(press.clone());
                cx.defer(|cx| {
                    cx.remove_global::<Self>();
                });
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                release.blocks_drag.set(false);
            }
        });
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
            if phase.bubble() && movement.blocks_drag.get() {
                cx.stop_propagation();
            }
        });
    }
}

pub(crate) fn capture_drag(
    window: &mut Window,
    on_pointer: impl Fn(Pointer, &mut Window, &mut App) -> bool + 'static,
) {
    let capture = Capture(Rc::new(move |pointer, window, cx| {
        on_pointer(pointer, window, cx) && matches!(pointer, Pointer::Moved(_))
    }));
    capture.cancel(window, false);
    capture.consume(window);
}

type PointerHandler = dyn Fn(Pointer, &mut Window, &mut App) -> bool;

pub(crate) struct Capture(Rc<PointerHandler>);

impl Capture {
    pub(crate) fn move_drag(
        active: impl Fn(WindowId, &App) -> bool + 'static,
        handler: impl Fn(Pointer, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        Self(Rc::new(move |pointer, window, cx| {
            active(window.window_handle().window_id(), cx) && handler(pointer, window, cx)
        }))
    }

    pub(crate) fn cancel(&self, window: &mut Window, any_press: bool) {
        let press = self.0.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && (any_press || event.button == MouseButton::Left) {
                press(Pointer::Lost, window, cx);
            }
        });
        let lost = self.0.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.pressed_button.is_none() {
                lost(Pointer::Lost, window, cx);
            }
        });
    }

    pub(crate) fn consume(self, window: &mut Window) {
        let movement = self.0.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && event.pressed_button == Some(MouseButton::Left)
                && movement(Pointer::Moved(event.position), window, cx)
            {
                cx.stop_propagation();
            }
        });
        let release = self.0;
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && release(Pointer::Released(event.position), window, cx)
            {
                cx.stop_propagation();
            }
        });
    }
}

pub(crate) fn observe_grab(
    window: &mut Window,
    lost: impl Fn(&mut Window, &mut App) + 'static,
    released: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
) {
    Capture(Rc::new(move |_, window, cx| {
        lost(window, cx);
        false
    }))
    .cancel(window, true);
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            released(event, window, cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, IntoElement, Modifiers, Render, TestAppContext, point, px};

    struct Tracker(Vec<Pointer>);

    impl Render for Tracker {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let track = cx.processor(|tracker, pointer, _, _| {
                tracker.0.push(pointer);
                false
            });
            let style = crate::Style::new(
                Rc::new(crate::theme::Theme::from_scheme(
                    &crate::theme::ColorScheme::default(),
                )),
                crate::theme::Metrics::new(1.0),
            );
            crate::Stack::block(&style)
                .fill()
                .move_drag(|_, _| true, track)
        }
    }

    #[gpui::test]
    fn drag_ignores_right_release_and_detects_a_lost_left_button(cx: &mut TestAppContext) {
        let (tracker, cx) = cx.add_window_view(|_, _| Tracker(Vec::new()));
        cx.run_until_parked();
        let at = point(px(10.0), px(20.0));
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at, MouseButton::Right, Modifiers::default());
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
