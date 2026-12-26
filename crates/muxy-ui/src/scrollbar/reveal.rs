use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, DispatchPhase, ElementId, MouseMoveEvent, Pixels, Point, Task, Window, px,
};

use super::{REVEAL_DURATION, ScrollbarRevealState};
use crate::ScrollInfo;
use crate::drag::observe_grab;

pub(super) type ScrollPosition = (usize, Pixels);

#[derive(Clone, Debug, Default)]
pub struct ScrollReveal {
    expected: Rc<Cell<bool>>,
    slot: Rc<RefCell<Weak<Slot>>>,
}

type Slot = RefCell<Visibility>;

#[derive(Debug, Default)]
struct Visibility {
    timing: ScrollbarRevealState,
    epoch: Option<Instant>,
    position: Option<ScrollPosition>,
    hovered: bool,
    grabbed: bool,
    hide: Option<Task<()>>,
}

impl Visibility {
    fn elapsed(&mut self, now: Instant) -> Duration {
        now.saturating_duration_since(*self.epoch.get_or_insert(now))
    }

    fn shown(&self, now: Instant) -> bool {
        self.epoch
            .is_some_and(|epoch| self.timing.allows_hit(now.saturating_duration_since(epoch)))
    }

    fn reveal(&mut self, window: &Window, cx: &App) {
        let now = self.elapsed(cx.background_executor().now());
        self.timing.reveal(now);
        self.hide = Some(window.spawn(cx, async move |cx| {
            cx.background_executor().timer(REVEAL_DURATION).await;
            let _ = cx.update(|window, _| window.refresh());
        }));
    }

    fn hold(&mut self, hovered: bool, grabbed: bool, window: &Window, cx: &App) {
        let held = self.hovered || self.grabbed;
        (self.hovered, self.grabbed) = (hovered, grabbed);
        match (held, hovered || grabbed) {
            (false, true) => self.timing.begin_drag(),
            (true, false) => {
                let now = self.elapsed(cx.background_executor().now());
                self.timing.end_drag(now);
                self.reveal(window, cx);
            }
            _ => {}
        }
    }
}

impl ScrollReveal {
    pub fn expect_scroll(&self) {
        self.expected.set(true);
    }

    pub fn expect_wheel(&self, scroll: &ScrollInfo) {
        if scroll.delta.pixel_delta(px(1.0)) != Point::default() {
            self.expect_scroll();
        }
    }

    pub(super) fn shown(&self, cx: &App) -> bool {
        self.slot
            .borrow()
            .upgrade()
            .is_some_and(|slot| slot.borrow().shown(cx.background_executor().now()))
    }

    pub(super) fn grab(&self, window: &Window, cx: &App) {
        if let Some(slot) = self.slot.borrow().upgrade() {
            let mut visibility = slot.borrow_mut();
            let hovered = visibility.hovered;
            visibility.hold(hovered, true, window, cx);
        }
    }

    pub(super) fn paint(
        &self,
        position: ScrollPosition,
        track: Bounds<Pixels>,
        window: &mut Window,
        cx: &App,
    ) -> bool {
        let id = ElementId::named_usize("scroll-reveal", Rc::as_ptr(&self.expected).addr());
        let slot = window.with_global_id(id, |id, window| {
            window.with_element_state(id, |slot: Option<Rc<Slot>>, _| {
                let slot = slot.unwrap_or_default();
                (slot.clone(), slot)
            })
        });
        *self.slot.borrow_mut() = Rc::downgrade(&slot);
        let expected = self.expected.take();
        let shown = {
            let mut visibility = slot.borrow_mut();
            let previous = visibility.position.replace(position);
            if expected && previous.is_some_and(|previous| previous != position) {
                visibility.reveal(window, cx);
            }
            let shown = visibility.shown(cx.background_executor().now());
            let hovered =
                shown && window.is_window_hovered() && track.contains(&window.mouse_position());
            let grabbed = visibility.grabbed;
            visibility.hold(hovered, grabbed, window, cx);
            shown
        };
        let [lost, released] = [slot.clone(), slot.clone()].map(|slot| {
            move |window: &Window, cx: &App| {
                let mut visibility = slot.borrow_mut();
                let hovered = visibility.hovered;
                visibility.hold(hovered, false, window, cx);
            }
        });
        observe_grab(
            window,
            move |window, cx| lost(window, cx),
            move |_, window, cx| released(window, cx),
        );
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            let mut visibility = slot.borrow_mut();
            if phase == DispatchPhase::Capture && visibility.shown(cx.background_executor().now()) {
                let grabbed = visibility.grabbed;
                visibility.hold(track.contains(&event.position), grabbed, window, cx);
            }
        });
        shown
    }
}
