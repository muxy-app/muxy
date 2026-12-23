use std::cell::RefCell;
use std::ptr;
use std::rc::{Rc, Weak};

use gpui::{
    Bounds, HitboxBehavior, IntoElement, MouseMoveEvent, Pixels, Point, Styled, Window, WindowId,
    canvas,
};

thread_local! {
    static HOVERED: RefCell<Vec<Weak<PressArea>>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug)]
pub(crate) struct PressArea {
    pub(crate) window: WindowId,
    pub(crate) bounds: Bounds<Pixels>,
}

impl PressArea {
    pub(crate) fn set_hovered(self: &Rc<Self>, hovered: bool) {
        HOVERED.with_borrow_mut(|areas| {
            areas.retain(|area| {
                area.strong_count() > 0 && !ptr::eq(area.as_ptr(), Rc::as_ptr(self))
            });
            if hovered {
                areas.push(Rc::downgrade(self));
            }
        });
    }
}

pub fn takes_press(window: WindowId, at: Point<Pixels>) -> bool {
    HOVERED.with_borrow(|areas| {
        areas
            .iter()
            .filter_map(Weak::upgrade)
            .any(|area| area.window == window && area.bounds.contains(&at))
    })
}

pub(crate) fn over_scroll_bars() -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        |_, hitbox, window: &mut Window, _| {
            let area = Rc::new(PressArea {
                window: window.window_handle().window_id(),
                bounds: hitbox.bounds.intersect(&hitbox.content_mask.bounds),
            });
            area.set_hovered(hitbox.should_handle_scroll(window));
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                if phase.capture() {
                    area.set_hovered(hitbox.should_handle_scroll(window));
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        Context, InteractiveElement, Modifiers, ParentElement, Render, TestAppContext,
        VisualTestContext, div, point, px,
    };

    struct Preview {
        divider: bool,
        covered: bool,
    }

    impl Render for Preview {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let strip = || div().absolute().top_0().h_full();
            div()
                .relative()
                .size_full()
                .children(self.divider.then(|| {
                    strip()
                        .left(px(100.0))
                        .w(px(10.0))
                        .block_mouse_except_scroll()
                        .child(over_scroll_bars())
                }))
                .children(
                    self.covered
                        .then(|| strip().left(px(50.0)).w(px(100.0)).occlude()),
                )
        }
    }

    #[gpui::test]
    fn an_area_takes_presses_only_while_it_is_what_the_pointer_is_on(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Preview {
            divider: true,
            covered: false,
        });
        let window = cx.update(|window, _| window.window_handle().window_id());
        let on = point(px(102.0), px(40.0));
        let off = point(px(98.0), px(40.0));
        assert!(!takes_press(window, on), "before the pointer arrives");
        cx.simulate_mouse_move(on, None, Modifiers::none());
        assert!(takes_press(window, on));
        assert!(!takes_press(window, off), "beside the area");
        assert!(!takes_press(WindowId::from(u64::MAX), on), "another window");
        cx.simulate_keystrokes("a");
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(takes_press(window, on), "typing while the pointer rests");

        let mut show = |divider, covered| {
            view.update(cx, |view, cx| {
                (view.divider, view.covered) = (divider, covered);
                cx.notify();
            });
            cx.run_until_parked();
            takes_press(window, on)
        };
        assert!(!show(true, true), "under something that covers it");
        assert!(show(true, false), "uncovered again");
        assert!(!show(false, false), "after it is gone");
        assert!(show(true, false));
        cx.simulate_mouse_move(off, None, Modifiers::none());
        assert!(!takes_press(window, on), "after the pointer leaves");
    }

    #[gpui::test]
    fn a_repaint_elsewhere_leaves_the_hovered_area_its_presses(cx: &mut TestAppContext) {
        let open = |cx: &mut TestAppContext| {
            cx.add_window(|_, _| Preview {
                divider: true,
                covered: false,
            })
        };
        let (behind, front) = (open(cx), open(cx));
        let on = point(px(102.0), px(40.0));
        for window in [behind, front] {
            VisualTestContext::from_window(window.into(), cx).simulate_mouse_move(
                on,
                None,
                Modifiers::none(),
            );
        }
        behind.update(cx, |_, _, cx| cx.notify()).expect("window");
        cx.run_until_parked();
        assert!(takes_press(front.window_id(), on));
    }
}
