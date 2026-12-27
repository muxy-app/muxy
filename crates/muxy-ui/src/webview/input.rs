use std::cell::Cell;
use std::rc::Rc;

use super::{Cover, Pointer};
use crate::runtime::{Bounds, CursorStyle, MouseButton, Pixels, Window};
use gpui::{DispatchPhase, Hitbox, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent};
use gpui::{Styled, canvas};

#[derive(Clone)]
pub struct NativeSurface(pub(super) Rc<dyn Surface>);

pub(super) trait Surface {
    fn send(&self, event: Pointer);
    fn pressed_outside(&self) {}
    fn update_regions(
        &self,
        covers: &[Cover],
        grips: &[(Bounds<Pixels>, CursorStyle)],
        window: &mut Window,
    );
}

impl std::fmt::Debug for NativeSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeSurface").finish_non_exhaustive()
    }
}

impl NativeSurface {
    fn send(&self, event: Pointer) {
        self.0.send(event);
    }
}

macro_rules! native_surface {
    ($page:ty $(, $outside:ident)?) => {
        impl Surface for $page {
            $(fn pressed_outside(&self) {
                self.$outside();
            })?

            fn send(&self, event: Pointer) {
                self.pointer(event);
            }

            fn update_regions(
                &self,
                covers: &[Cover],
                grips: &[(Bounds<Pixels>, CursorStyle)],
                window: &mut Window,
            ) {
                self.occlude(covers, window);
                self.set_grips(grips);
            }
        }

        impl From<Rc<$page>> for NativeSurface {
            fn from(page: Rc<$page>) -> Self {
                Self(page)
            }
        }
    };
}

native_surface!(crate::browser::NativeBrowser);
native_surface!(super::NativeWebview, pressed_outside);
#[cfg(feature = "test-support")]
native_surface!(crate::testing::native::NativeBrowser);
#[cfg(feature = "test-support")]
native_surface!(crate::testing::native::NativeWebview);

#[derive(Debug, Default)]
pub struct PointerState {
    held: Cell<Option<MouseButton>>,
    over: Cell<bool>,
}

impl PointerState {
    pub fn surface(
        self: Rc<Self>,
        style: &crate::Style,
        interactive: bool,
        cursor: CursorStyle,
        sync: impl FnOnce(Bounds<Pixels>, Bounds<Pixels>, f32) + 'static,
        native: NativeSurface,
    ) -> crate::Stack {
        let surface = canvas(
            move |bounds, window, _| {
                sync(bounds, window.content_mask().bounds, window.scale_factor());
                interactive.then(|| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal))
            },
            move |bounds, hitbox, window, _| {
                if let Some(hitbox) = hitbox {
                    self.forward(native, bounds, hitbox, cursor, window);
                }
            },
        );
        crate::Stack::block(style)
            .absolute()
            .fill()
            .child(surface.size_full())
    }

    fn forward(
        self: Rc<Self>,
        native: NativeSurface,
        bounds: Bounds<Pixels>,
        hitbox: Hitbox,
        cursor: CursorStyle,
        window: &mut Window,
    ) {
        window.set_cursor_style(cursor, &hitbox);
        window.on_mouse_event({
            let (state, native, hitbox) = (self.clone(), native.clone(), hitbox.clone());
            move |event: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && !hitbox.is_hovered(window) {
                    native.0.pressed_outside();
                }
                if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                    state.held.set(Some(event.button));
                    native.send(Pointer::Pressed {
                        position: event.position - bounds.origin,
                        button: event.button,
                        modifiers: event.modifiers,
                    });
                }
            }
        });
        window.on_mouse_event({
            let (state, native, hitbox) = (self.clone(), native.clone(), hitbox.clone());
            move |event: &MouseUpEvent, phase, window, _| {
                let held = state.held.get() == Some(event.button);
                if phase == DispatchPhase::Bubble && (held || hitbox.is_hovered(window)) {
                    if held {
                        state.held.set(None);
                    }
                    native.send(Pointer::Released {
                        position: event.position - bounds.origin,
                        button: event.button,
                        modifiers: event.modifiers,
                    });
                }
            }
        });
        window.on_mouse_event({
            let (state, native, hitbox) = (self, native.clone(), hitbox.clone());
            move |event: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                if state.held.get().is_some() || hitbox.is_hovered(window) {
                    state.over.set(true);
                    native.send(Pointer::Moved {
                        position: event.position - bounds.origin,
                        pressed: event.pressed_button,
                        modifiers: event.modifiers,
                    });
                } else if state.over.replace(false) {
                    native.send(Pointer::Left);
                }
            }
        });
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                let line_height =
                    window.line_height() / crate::theme::Metrics::of_window(window).multiplier();
                native.send(Pointer::Scrolled {
                    position: event.position - bounds.origin,
                    delta: event.delta.pixel_delta(line_height),
                    modifiers: event.modifiers,
                });
            }
        });
    }
}

impl super::OptionMenu {
    pub fn popup<I: Into<gpui::ElementId>>(
        &self,
        style: &crate::Style,
        id: impl Into<gpui::ElementId>,
        option_id: impl Fn(usize, &super::MenuOption) -> I,
        select: impl Fn(&Option<usize>, &mut Window, &mut gpui::App) + 'static,
    ) -> crate::Stack {
        use gpui::{IntoElement, Role, prelude::FluentBuilder};
        let popover = crate::popover::Popover::new(style);
        let select = Rc::new(select);
        let rows = self.options.iter().enumerate().map(|(index, option)| {
            let id = option_id(index, option);
            if option.heading {
                return popover
                    .header()
                    .child(crate::accessibility::label(id, option.label.clone()))
                    .into_any_element();
            }
            let select = select.clone();
            popover
                .row(id, option.enabled, option.selected)
                .role(Role::MenuItem)
                .label(option.label.clone())
                .disabled(!option.enabled)
                .when(option.selected, |row| row.toggled(gpui::Toggled::True))
                .child(option.label.clone())
                .when(option.enabled, |row| {
                    row.on_click(move |_, window, cx| select(&Some(index), window, cx))
                })
                .into_any_element()
        });
        let options = popover
            .scroll(id)
            .role(Role::Menu)
            .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(rows)
            .into_element();
        crate::Stack::block(style)
            .absolute()
            .inset(crate::Sides::ALL, crate::Length::ZERO)
            .occlude(true)
            .on_press(MouseButton::Left, move |_, window, cx| {
                select(&None, window, cx);
                cx.stop_propagation();
            })
            .child(crate::popover::contained_dropdown(
                self.anchor,
                style.metrics.scaled(240.0),
                options,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webview::Pointer as Native;
    use crate::{
        Length, Stack, Style,
        theme::{ColorScheme, Metrics, Theme},
    };
    use gpui::{Context, IntoElement, Modifiers, Render, TestAppContext, point, px};
    use std::cell::RefCell;

    struct Page {
        state: Rc<PointerState>,
        measured: Rc<Cell<Option<Bounds<Pixels>>>>,
        sink: NativeSurface,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let style = &Style::new(
                Rc::new(Theme::from_scheme(&ColorScheme::default())),
                Metrics::new(1.),
            );
            let measured = self.measured.clone();
            Stack::block(style)
                .absolute()
                .left(Length::px(40.))
                .top(Length::px(20.))
                .width(Length::px(100.))
                .height(Length::px(80.))
                .child(self.state.clone().surface(
                    style,
                    true,
                    CursorStyle::Arrow,
                    move |bounds, _, _| measured.set(Some(bounds)),
                    self.sink.clone(),
                ))
        }
    }
    impl Surface for RefCell<Vec<Native>> {
        fn send(&self, event: Pointer) {
            self.borrow_mut().push(event);
        }

        fn update_regions(&self, _: &[Cover], _: &[(Bounds<Pixels>, CursorStyle)], _: &mut Window) {
        }
    }

    #[gpui::test]
    fn native_grab_forwards_local_positions_outside_the_surface_then_leaves_once(
        cx: &mut TestAppContext,
    ) {
        let events = Rc::new(RefCell::new(Vec::new()));

        let bounds = Rc::new(Cell::new(None));
        let (_, cx) = cx.add_window_view(|_, _| Page {
            state: Rc::default(),
            measured: bounds.clone(),
            sink: NativeSurface(events.clone()),
        });
        let area = bounds.get().expect("surface");
        let inside = area.center();
        let outside = area.bottom_right() + point(px(35.), px(10.));
        cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        for _ in 0..2 {
            cx.simulate_event(MouseMoveEvent {
                position: outside,
                ..Default::default()
            });
        }
        let events = events.take();
        assert!(events.contains(&Native::Pressed {
            position: inside - area.origin,
            button: MouseButton::Left,
            modifiers: Modifiers::none()
        }));
        assert!(
            events.ends_with(&[
                Native::Moved {
                    position: outside - area.origin,
                    pressed: Some(MouseButton::Left),
                    modifiers: Modifiers::none()
                },
                Native::Released {
                    position: outside - area.origin,
                    button: MouseButton::Left,
                    modifiers: Modifiers::none()
                },
                Native::Left
            ]),
            "{events:?}"
        );
    }
}
