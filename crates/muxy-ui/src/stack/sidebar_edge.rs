use super::{Length, Measure, Sides, Stack, Style};
use gpui::{
    App, Bounds, DispatchPhase, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Styled, canvas,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EdgeEvent {
    Edge { held: bool },
    Reach { held: bool },
    Outside { held: bool },
    PressOutside,
    Leave,
}

#[derive(Debug, Default)]
struct EdgeState {
    bounds: Cell<Option<Bounds<Pixels>>>,
    reach: Cell<Option<Bounds<Pixels>>>,
    pointer: Cell<Option<(Point<Pixels>, bool)>>,
}

#[derive(Clone, Debug, Default)]
pub struct SidebarEdge(Rc<EdgeState>);

impl SidebarEdge {
    pub fn get(&self) -> Option<Bounds<Pixels>> {
        self.0.bounds.get()
    }

    pub fn at_edge(&self) -> bool {
        matches!(self.region(), EdgeEvent::Edge { .. })
    }

    pub fn within_reach(&self) -> bool {
        matches!(
            self.region(),
            EdgeEvent::Edge { .. } | EdgeEvent::Reach { .. }
        )
    }

    pub fn held(&self) -> bool {
        self.0.pointer.get().is_some_and(|(_, held)| held)
    }

    pub fn leave(&self) -> bool {
        self.0.pointer.take().is_some()
    }

    fn region(&self) -> EdgeEvent {
        let Some((point, held)) = self.0.pointer.get() else {
            return EdgeEvent::Leave;
        };
        if self.get().is_some_and(|bounds| bounds.contains(&point)) {
            EdgeEvent::Edge { held }
        } else if self
            .0
            .reach
            .get()
            .is_some_and(|bounds| bounds.contains(&point))
        {
            EdgeEvent::Reach { held }
        } else {
            EdgeEvent::Outside { held }
        }
    }

    fn update(&self, point: Point<Pixels>, held: bool) -> EdgeEvent {
        self.0.pointer.set(Some((point, held)));
        self.region()
    }
}

impl Measure {
    pub fn sidebar_edge(
        style: &Style,
        state: &SidebarEdge,
        width: impl Into<Length>,
        reach_width: Pixels,
        measure: impl FnOnce(Bounds<Pixels>) + 'static,
        handler: impl Fn(EdgeEvent, &mut App) + 'static,
    ) -> Stack {
        let handler = Rc::new(handler);
        let layout = state.0.clone();
        let state = state.clone();
        let edge = canvas(
            move |bounds, window, _| {
                layout.bounds.set(Some(bounds));
                let mut reach = bounds;
                reach.size.width = window.pixel_snap(reach_width);
                layout.reach.set(Some(reach));
                measure(bounds);
            },
            move |_, (), window, _| {
                let hover = handler.clone();
                let movement = state.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        hover(
                            movement.update(event.position, event.pressed_button.is_some()),
                            cx,
                        );
                    }
                });
                let press = handler.clone();
                let press_state = state.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture
                        && press_state.0.reach.get().is_some_and(|bounds| {
                            event.position.y >= bounds.top() && !bounds.contains(&event.position)
                        })
                    {
                        press(EdgeEvent::PressOutside, cx);
                    }
                });
                let release = handler.clone();
                let button = state.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        release(button.update(event.position, false), cx);
                    }
                });
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && state.leave() {
                        handler(EdgeEvent::Leave, cx);
                    }
                });
            },
        );
        Stack::block(style)
            .absolute()
            .inset(Sides::LEFT | Sides::VERTICAL, Length::ZERO)
            .width(width)
            .child(edge.size_full())
    }
}
