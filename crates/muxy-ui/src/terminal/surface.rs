use super::{MouseAction, PointerHost, ScrollbarHost, TerminalEvent, TerminalHost, ime};
use crate::{BorderWidth, Identified, Sides, Stack};
use gpui::{
    App, Bounds, Context, Entity, Modifiers, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Subscription, Window, WindowId,
};

pub(super) struct Binding {
    id: WindowId,
    _activation: Subscription,
    _closed: Subscription,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Grab {
    window: WindowId,
    generation: u64,
    pending: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LostGrab {
    Selection,
    Scrollbar,
}

pub(super) fn bound<H: TerminalHost>(host: &H, window: &Window) -> bool {
    host.terminal_state()
        .0
        .window
        .borrow()
        .as_ref()
        .is_some_and(|b| b.id == window.window_handle().window_id())
}

fn cancel<H: TerminalHost>(host: &mut H, id: WindowId, cx: &mut Context<H>) {
    let grab = &host.terminal_state().0.grab;
    if grab.get().is_some_and(|g| g.window == id) {
        grab.set(None);
        if !host.release_scrollbar(cx) && host.input_state().selecting {
            host.event(TerminalEvent::SelectionLost, cx);
        }
    }
}

pub(super) fn setup<H: TerminalHost>(host: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let here = window.window_handle().window_id();
    let state = host.terminal_state().clone();
    let previous = state.0.window.borrow().as_ref().map(|b| b.id);
    if previous != Some(here) {
        #[cfg(target_os = "macos")]
        state
            .0
            .native_epoch
            .set(state.0.native_epoch.get().wrapping_add(1));
        if let Some(id) = previous {
            cancel(host, id, cx);
        }
        let activation = cx.observe_window_activation(window, move |host, window, cx| {
            if !window.is_window_active() && bound(host, window) {
                #[cfg(target_os = "macos")]
                {
                    let epoch = &host.terminal_state().0.native_epoch;
                    epoch.set(epoch.get().wrapping_add(1));
                }
                cancel(host, here, cx);
            }
        });
        let weak = cx.weak_entity();
        let closed = cx.on_window_closed(move |cx, id| {
            if id == here {
                let _ = weak.update(cx, |host, cx| {
                    cancel(host, id, cx);
                    let state = &host.terminal_state().0;
                    if state.window.borrow().as_ref().is_some_and(|b| b.id == id) {
                        state.window.take();
                        #[cfg(target_os = "macos")]
                        state.native.take();
                    }
                });
            }
        });
        state.0.window.replace(Some(Binding {
            id: here,
            _activation: activation,
            _closed: closed,
        }));
        #[cfg(target_os = "macos")]
        if state
            .0
            .native
            .borrow_mut()
            .as_mut()
            .is_some_and(|native| native.move_to_window(window).is_err())
        {
            state.0.native.take();
        }
    }
    #[cfg(target_os = "macos")]
    {
        if state.0.native.borrow().is_none() {
            let weak = cx.weak_entity();
            state.0.native_sequence.set(0);
            let owner = std::rc::Rc::downgrade(&state.0);
            let app = cx.to_async();
            let native = crate::native_scroll::NativeScrollView::new(window, move |position| {
                let Some(state) = owner.upgrade() else { return };
                let epoch = state.native_epoch.get();
                let weak = weak.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |host, cx| {
                        let state = &host.terminal_state().0;
                        if state.native_epoch.get() == epoch && state.window.borrow().is_some() {
                            host.native_position(position, cx);
                        }
                    });
                })
                .detach();
            });
            state.0.native.replace(native);
        }
        state.set_native_visible(host.scroll_metrics(0).enabled);
    }
    host.hover_link(
        window.mouse_position(),
        window.modifiers().secondary(cx),
        cx,
    );
}

fn deliver<H: TerminalHost>(
    view: &Entity<H>,
    action: MouseAction,
    position: Point<Pixels>,
    modifiers: Modifiers,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    let host = view.read(cx);
    if !bound(host, window) {
        return;
    }
    let lost = host.terminal_state().0.lost_grab.get();
    let unheld = matches!(action, MouseAction::Motion { held: None });
    if unheld && lost == Some(LostGrab::Scrollbar) {
        return;
    }
    view.update(cx, |host, cx| {
        if matches!(action, MouseAction::Press { .. }) {
            host.focus().focus(window, cx);
            host.event(TerminalEvent::Focus, cx);
        }
        host.before_pointer(action, position, cx);
    });
    let mut event = view.read(cx).map_pointer(action, position, modifiers);
    view.update(cx, |host, cx| {
        let state = host.terminal_state().clone();
        if matches!(
            action,
            MouseAction::Release {
                button: MouseButton::Left
            }
        ) {
            state.0.grab.set(None);
        }
        if unheld && lost == Some(LostGrab::Selection) {
            event.report = None;
        }
        host.dispatch_pointer(event, cx);
        let input = host.input_state();
        if !input.selecting && !input.held_left && !host.scrollbar_dragging() {
            state.0.grab.set(None);
        } else if matches!(
            action,
            MouseAction::Press {
                button: MouseButton::Left,
                ..
            }
        ) {
            let generation = state.0.generation.get().wrapping_add(1);
            state.0.generation.set(generation);
            state.0.grab.set(Some(Grab {
                window: id,
                generation,
                pending: false,
            }));
        }
    });
}

fn release<H: TerminalHost>(
    view: &Entity<H>,
    event: &MouseUpEvent,
    window: &mut Window,
    cx: &mut App,
) {
    deliver(
        view,
        MouseAction::Release {
            button: event.button,
        },
        event.position,
        event.modifiers,
        window,
        cx,
    );
}

pub(super) fn listeners<H: TerminalHost>(
    mut surface: Stack<Identified>,
    host: &H,
    cx: &Context<H>,
) -> Stack<Identified> {
    let view = cx.entity();
    let observer = view.clone();
    surface = surface.gesture(move |_, _, window| {
        let lost = observer.clone();
        crate::drag::observe_grab(
            window,
            move |window, cx| {
                let id = window.window_handle().window_id();
                let host = lost.read(cx);
                let state = host.terminal_state();
                if state.0.grab.get().is_some_and(|grab| grab.window == id) {
                    let kind = if host.scrollbar_dragging() {
                        Some(LostGrab::Scrollbar)
                    } else {
                        host.input_state().selecting.then_some(LostGrab::Selection)
                    };
                    if let Some(kind) = kind {
                        let state = state.clone();
                        state.0.lost_grab.set(Some(kind));
                        cx.defer(move |_| state.0.lost_grab.set(None));
                    }
                    lost.update(cx, |host, cx| cancel(host, id, cx));
                }
            },
            move |ev, window, cx| {
                let state = &observer.read(cx).terminal_state().0;
                let Some(mut grab) = state.grab.get() else {
                    return;
                };
                if grab.window != window.window_handle().window_id() {
                    return;
                }
                grab.pending = true;
                state.grab.set(Some(grab));
                let weak = observer.downgrade();
                let ev = ev.clone();
                window.defer(cx, move |window, cx| {
                    if let Some(view) = weak.upgrade()
                        && view.read(cx).terminal_state().0.grab.get() == Some(grab)
                    {
                        release(&view, &ev, window, cx);
                    }
                });
            },
        );
    });
    for button in MouseButton::all() {
        let press = view.clone();
        let up = view.clone();
        surface = surface
            .on_press(button, move |ev, window, cx| {
                if !matches!(button, MouseButton::Navigate(_)) {
                    deliver(
                        &press,
                        MouseAction::Press {
                            button,
                            clicks: ev.click_count,
                        },
                        ev.position,
                        ev.modifiers,
                        window,
                        cx,
                    );
                }
            })
            .release_inside_or_outside(button, move |ev, window, cx| release(&up, ev, window, cx));
    }
    if host.input_state().accepts_drops {
        let color = crate::color::rgb(host.terminal_style().palette.cursor);
        surface = surface
            .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                style
                    .border_width(Sides::ALL, BorderWidth::Hairline)
                    .border_paint(color)
            })
            .on_drop_paths(cx.listener(|host, ev: &gpui::ExternalPaths, window, cx| {
                host.focus().focus(window, cx);
                host.event(TerminalEvent::Focus, cx);
                host.event(TerminalEvent::DroppedPaths(ev.paths()), cx);
                cx.stop_propagation();
            }));
    }
    surface
        .on_modifiers_changed(
            cx.listener(|host, ev: &gpui::ModifiersChangedEvent, window, cx| {
                host.hover_link(window.mouse_position(), ev.modifiers.secondary(cx), cx);
            }),
        )
        .on_scroll(cx.listener(|host, ev: &crate::ScrollInfo, _, cx| {
            host.event(TerminalEvent::Scroll(*ev), cx);
        }))
        .on_key_down(cx.listener(|host, ev, window, cx| {
            host.event(TerminalEvent::KeyDown(ev, window), cx);
        }))
        .on_key_up(cx.listener(|host, ev, window, cx| {
            host.event(TerminalEvent::KeyUp(ev, window), cx);
        }))
}

pub(super) fn paint<H: TerminalHost>(
    view: &Entity<H>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let focus = view.read(cx).focus().clone();
    window.handle_input(
        &focus,
        ime::Handler {
            view: view.clone(),
            element_bounds: bounds,
        },
        cx,
    );
    let view = view.clone();
    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
        if phase.bubble() {
            deliver(
                &view,
                MouseAction::Motion {
                    held: ev.pressed_button,
                },
                ev.position,
                ev.modifiers,
                window,
                cx,
            );
        }
    });
}
