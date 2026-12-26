use super::{ScrollAxis, ScrollState};
use crate::native_scroll::{NativeScrollView, ScrollGeometry, ScrollPosition};
use gpui::{App, Bounds, Div, InteractiveElement, Pixels, Window, point};
use std::cell::{Cell, OnceCell};
use std::rc::{Rc, Weak};

#[derive(Default)]
struct Position {
    last: Cell<Option<(Pixels, Pixels)>>,
    revision: Cell<u64>,
}

impl Position {
    fn request(&self, maximum: Pixels, offset: Pixels) -> (u64, f64) {
        let next = Some((maximum, offset));
        if self.last.replace(next) != next {
            self.revision.set(self.revision.get().wrapping_add(1));
        }
        (self.revision.get(), f64::from(maximum) + f64::from(offset))
    }

    fn reflect(&self, maximum: Pixels, position: ScrollPosition) -> Option<Pixels> {
        if position.revision != self.revision.get() {
            return None;
        }
        let offset =
            Pixels::from(position.from_bottom - f64::from(maximum)).clamp(-maximum, Pixels::ZERO);
        self.last.set(Some((maximum, offset)));
        Some(offset)
    }
}

struct Region {
    state: ScrollState,
    view: Option<NativeScrollView>,
    position: Position,
}

impl Region {
    fn new(state: &ScrollState, window: &Window, cx: &App) -> Rc<Self> {
        let app = cx.to_async();
        let owner = window.current_view();
        Rc::new_cyclic(|region: &Weak<Self>| {
            let region = region.clone();
            let view = NativeScrollView::new(window, move |position| {
                if let Some(region) = region.upgrade()
                    && region.reflect(position)
                {
                    app.spawn(async move |cx| cx.update(|cx| cx.notify(owner)))
                        .detach();
                }
            });
            Self {
                state: state.clone(),
                view,
                position: Position::default(),
            }
        })
    }

    fn sync(&self, bounds: Bounds<Pixels>, line_height: Pixels, dark: bool) {
        let Some(view) = &self.view else { return };
        let maximum = self.state.max_offset().y;
        let (revision, from_bottom) = self.position.request(maximum, self.state.offset().y);
        view.sync(ScrollGeometry {
            bounds,
            content_height: f64::from(bounds.size.height) + f64::from(maximum),
            from_bottom,
            line_height: line_height.into(),
            revision,
            dark,
        });
        view.set_visible(true);
    }

    fn reflect(&self, position: ScrollPosition) -> bool {
        let Some(y) = self.position.reflect(self.state.max_offset().y, position) else {
            return false;
        };
        let offset = point(Pixels::ZERO, y);
        if self.state.offset() == offset {
            return false;
        }
        self.state.set_offset(offset);
        true
    }
}

pub(super) fn region(element: Div, state: &ScrollState, dark: bool) -> Div {
    let state = state.clone();
    let mounted = Rc::new(OnceCell::new());
    let wheel = mounted.clone();
    element
        .on_children_prepainted(move |_, window, cx| {
            let bounds = state.bounds().intersect(&window.content_mask().bounds);
            if state.axis() != ScrollAxis::Vertical
                || bounds.is_empty()
                || state.max_offset().y <= Pixels::ZERO
            {
                return;
            }
            window.with_global_id("native-scroll".into(), |id, window| {
                window.with_element_state(id, |previous: Option<Rc<Region>>, window| {
                    let region = previous
                        .filter(|region| Rc::ptr_eq(&region.state.0, &state.0))
                        .unwrap_or_else(|| Region::new(&state, window, cx));
                    region.sync(bounds, window.line_height(), dark);
                    let _ = mounted.set(Rc::downgrade(&region));
                    ((), region)
                });
            });
        })
        .on_scroll(move |_, _, _| {
            if let Some(region) = wheel.get().and_then(Weak::upgrade)
                && let Some(view) = &region.view
                && let Some(position) = view.forward_wheel()
            {
                region.reflect(position);
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn native_motion_does_not_echo_or_undo_a_later_jump() {
        let position = Position::default();
        let maximum = px(10_000_000.0);
        let (revision, from_bottom) = position.request(maximum, px(-0.25));
        let scrolled = ScrollPosition {
            revision,
            sequence: 1,
            from_bottom: from_bottom - 13.5,
        };
        let offset = position.reflect(maximum, scrolled).expect("native motion");
        assert_eq!(offset, px(-13.75));
        assert_eq!(position.request(maximum, offset).0, revision);
        let (jump, _) = position.request(maximum, -maximum);
        assert!(position.reflect(maximum, scrolled).is_none());
        let bounce = ScrollPosition {
            revision: jump,
            from_bottom: -8.0,
            ..scrolled
        };
        assert_eq!(position.reflect(maximum, bounce), Some(-maximum));
    }
}
