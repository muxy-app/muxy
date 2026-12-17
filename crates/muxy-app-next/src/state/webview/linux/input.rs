use super::{
    Desktop, PaneId,
    engine::WebKit,
    ffi::{
        self, GdkEventAny, GdkEventButton, GdkEventCrossing, GdkEventFocus, GdkEventKey,
        GdkEventMotion, GdkEventScroll, gpointer,
    },
    focus,
};
use rune::{El, Key, KeyEvent, Mods, Phase, PointerButton, Tx};
use std::ffi::{CString, c_int};
use std::ptr;

fn pastes(ev: &KeyEvent) -> bool {
    let m = ev.mods;
    !m.alt
        && !m.logo
        && match &ev.key {
            Key::Command('v') => m.ctrl && !m.shift,
            Key::Insert => m.shift && !m.ctrl,
            _ => false,
        }
}

fn key(d: &Desktop, id: PaneId, ev: &KeyEvent, down: bool, tx: &mut Tx) -> bool {
    let Some(page) = d.pages.hosts.get(&id) else {
        return false;
    };
    if !tx.key_on_focused() || page.owner != Some(super::Win::key(tx.window_key())) {
        return false;
    }
    let ev = ev.clone();
    if pastes(&ev) {
        if down {
            let slot = page.id;
            tx.read_clipboard(move |d: &mut Desktop, clip, tx| {
                if let Some(page) = d.pages.hosts.get(&id)
                    && page.id == slot
                    && tx.focused() == Some(&format!("pane-{id}"))
                {
                    let text = clip.text().to_owned();
                    page.send(move |v| {
                        v.offer(&text);
                        v.key(&ev, true);
                        v.key(&ev, false);
                    });
                }
            });
        }
    } else {
        page.send(move |v| v.key(&ev, down));
    }
    tx.live_only();
    true
}

pub(super) fn bind(host: El, id: PaneId, [left, top]: [f32; 2]) -> El {
    let send = move |d: &Desktop, kind, x: f32, y: f32, mods| {
        if let Some(p) = d.pages.hosts.get(&id) {
            p.send(move |v| v.pointer(kind, x + left, y + top, mods));
        }
    };
    host.pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_key(move |d: &mut Desktop, e, tx| key(d, id, e, true, tx))
        .on_key_up(move |d: &mut Desktop, e, tx| key(d, id, e, false, tx))
        .on_drag(move |d: &mut Desktop, p, tx| {
            let button = match tx.button() {
                PointerButton::Primary => 1,
                PointerButton::Middle => 2,
                PointerButton::Secondary => 3,
                _ => return,
            };
            let mods = if p.phase == Phase::Down {
                if !d.model.host.views.contains_key(&id) && !focus(d, id, tx) {
                    return;
                }
                if let Some(c) = d.pages.controls.get_mut(&id) {
                    c.clicked = Some(std::time::Instant::now());
                }
                p.press_mods()
            } else {
                tx.mods()
            };
            send(d, Pointer::Button(p.phase, button), p.x, p.y, mods);
        })
        .on_pointer_move_local(move |d: &mut Desktop, p, tx| {
            if !p.pressing {
                send(d, Pointer::Move, p.x, p.y, tx.mods());
            }
            tx.live_only();
        })
        .on_hover_change(move |d: &mut Desktop, on, tx| {
            if !on {
                send(d, Pointer::Left, 0., 0., tx.mods());
            }
        })
        .on_wheel(move |d: &mut Desktop, p, tx| {
            send(d, Pointer::Scroll(p.dx, p.dy), p.x, p.y, p.mods);
            tx.live_only();
            true
        })
}

#[derive(Clone, Copy)]
enum Pointer {
    Move,
    Button(Phase, u32),
    Scroll(f32, f32),
    Left,
}

fn state(m: Mods) -> u32 {
    (u32::from(m.shift) * ffi::SHIFT_MASK)
        | (u32::from(m.ctrl) * ffi::CONTROL_MASK)
        | (u32::from(m.alt) * ffi::ALT_MASK)
        | (u32::from(m.logo) * ffi::SUPER_MASK)
}

fn keyval(ev: &KeyEvent, unicode: impl FnOnce(u32) -> u32) -> u32 {
    match &ev.key {
        Key::Text(s) => s.chars().next().map_or(0, |c| unicode(u32::from(c))),
        Key::Command(c) => unicode(u32::from(if ev.mods.shift {
            c.to_ascii_uppercase()
        } else {
            *c
        })),
        Key::Enter => 0xff0d,
        Key::Tab if ev.mods.shift => 0xfe20,
        Key::Tab => 0xff09,
        Key::Backspace => 0xff08,
        Key::Escape => 0xff1b,
        Key::Delete => 0xffff,
        Key::Insert => 0xff63,
        Key::Home => 0xff50,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::End => 0xff57,
        Key::Function(n) => 0xffbd + u32::from(*n),
        _ => 0,
    }
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text)
        .to_string()
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

impl WebKit {
    fn offer(&self, text: &str) {
        let script = CString::new(format!("window.__muxyPaste&&__muxyPaste({})", quoted(text)))
            .unwrap_or_default();
        unsafe {
            self.g.webkit_web_view_evaluate_javascript(
                self.view,
                script.as_ptr(),
                -1,
                super::policy::world(self.source.is_none()),
                ptr::null(),
                ptr::null_mut(),
                None,
                ptr::null_mut(),
            );
        }
    }

    pub(super) fn focus(&self, on: bool) {
        if (on && !self.shown.get()) || self.focused.replace(on) == on {
            return;
        }
        unsafe {
            self.dispatch(
                ffi::EVENT_FOCUS_CHANGE,
                self.window,
                |e: &mut GdkEventFocus, _| e.focused = i16::from(on),
            );
            if on {
                self.g.gtk_widget_grab_focus(self.view);
            }
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn time(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    unsafe fn dispatch<T>(
        &self,
        kind: c_int,
        widget: gpointer,
        fill: impl FnOnce(&mut T, gpointer),
    ) {
        let g = self.g;
        unsafe {
            let window = g.gtk_widget_get_window(widget);
            if window.is_null() {
                return;
            }
            let seat = g.gdk_display_get_default_seat(g.gdk_display_get_default());
            let device = if matches!(
                kind,
                ffi::EVENT_KEY_PRESS | ffi::EVENT_KEY_RELEASE | ffi::EVENT_FOCUS_CHANGE
            ) {
                g.gdk_seat_get_keyboard(seat)
            } else {
                g.gdk_seat_get_pointer(seat)
            };
            let event = g.gdk_event_new(kind);
            let any = &mut *event.cast::<GdkEventAny>();
            any.window = g.g_object_ref(window);
            any.send_event = 1;
            fill(&mut *event.cast::<T>(), device);
            if !device.is_null() {
                g.gdk_event_set_device(event, device);
            }
            g.gtk_main_do_event(event);
            g.gdk_event_free(event);
        }
    }

    fn key(&self, ev: &KeyEvent, down: bool) {
        let g = self.g;
        unsafe {
            let val = keyval(ev, |c| g.gdk_unicode_to_keyval(c));
            if val == 0 || !self.shown.get() {
                return;
            }
            let mut entries = ptr::null_mut();
            let mut count = 0;
            let map = g.gdk_keymap_get_for_display(g.gdk_display_get_default());
            let ok =
                g.gdk_keymap_get_entries_for_keyval(map, val, &raw mut entries, &raw mut count)
                    != 0;
            let kind = if down {
                ffi::EVENT_KEY_PRESS
            } else {
                ffi::EVENT_KEY_RELEASE
            };
            self.dispatch(kind, self.view, |e: &mut GdkEventKey, _| {
                e.time = self.time();
                e.state = state(ev.mods);
                e.keyval = val;
                if ok && count > 0 {
                    e.hardware_keycode = u16::try_from((*entries).keycode).unwrap_or_default();
                    e.group = u8::try_from((*entries).group).unwrap_or_default();
                }
            });
            g.g_free(entries.cast());
        }
    }

    fn pointer(&self, kind: Pointer, x: f32, y: f32, mods: Mods) {
        if !self.shown.get() {
            return;
        }
        let units = |v: f32| f64::from(v) * self.factor.get();
        let (x, y, time, state) = (units(x), units(y), self.time(), state(mods));
        let button = if let Pointer::Button(_, b) = kind {
            b
        } else {
            0
        };
        let mask = match button {
            1 => ffi::BUTTON1_MASK,
            2 => ffi::BUTTON2_MASK,
            3 => ffi::BUTTON3_MASK,
            _ => 0,
        };
        unsafe {
            match kind {
                Pointer::Left => self.dispatch(
                    ffi::EVENT_LEAVE_NOTIFY,
                    self.view,
                    |e: &mut GdkEventCrossing, _| e.time = time,
                ),
                Pointer::Scroll(dx, dy) => self.dispatch(
                    ffi::EVENT_SCROLL,
                    self.view,
                    |e: &mut GdkEventScroll, device| {
                        (e.x, e.y, e.time, e.state, e.device) = (x, y, time, state, device);
                        e.direction = ffi::SCROLL_SMOOTH;
                        e.delta_x = -units(dx) / 40.;
                        e.delta_y = -units(dy) / 40.;
                    },
                ),
                Pointer::Button(phase @ (Phase::Down | Phase::Up), _) => {
                    let down = phase == Phase::Down;
                    if down {
                        self.focus(true);
                    }
                    let event = if down {
                        ffi::EVENT_BUTTON_PRESS
                    } else {
                        ffi::EVENT_BUTTON_RELEASE
                    };
                    self.dispatch(event, self.view, |e: &mut GdkEventButton, device| {
                        (e.x, e.y, e.time, e.button, e.device) = (x, y, time, button, device);
                        e.state = if down { state } else { state | mask };
                    });
                }
                _ => self.dispatch(
                    ffi::EVENT_MOTION_NOTIFY,
                    self.view,
                    |e: &mut GdkEventMotion, device| {
                        (e.x, e.y, e.time, e.state, e.device) = (x, y, time, state | mask, device);
                    },
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_keeps_shortcuts_distinct_from_typed_text() {
        let control = Mods::CTRL | Mods::CMD;
        let ev = |key, mods| KeyEvent { key, mods };
        let v = Key::Command('v');
        assert!(pastes(&ev(v.clone(), control)));
        assert!(pastes(&ev(Key::Insert, Mods::SHIFT)));
        for m in [
            Mods::NONE,
            control | Mods::SHIFT,
            control | Mods::ALT,
            control | Mods::LOGO,
        ] {
            assert!(!pastes(&ev(v.clone(), m)));
        }
        assert!(!pastes(&ev(Key::Insert, Mods::NONE)));
        assert!(!pastes(&ev(Key::Command('c'), control)));
        assert_eq!(
            state(control | Mods::SHIFT),
            ffi::CONTROL_MASK | ffi::SHIFT_MASK
        );
        let value = |k, m| keyval(&ev(k, m), |c| c);
        assert_eq!(value(Key::Text("é".into()), Mods::NONE), u32::from('é'));
        assert_eq!(value(v, control | Mods::SHIFT), u32::from('V'));
        assert_eq!(value(Key::Tab, Mods::SHIFT), 0xfe20);
        assert_eq!(value(Key::Function(12), Mods::NONE), 0xffc9);
    }

    #[test]
    fn clipboard_text_cannot_terminate_the_script_literal() {
        assert_eq!(
            quoted("a\"b\\c\n\r\t\u{2028}\u{1}é"),
            "\"a\\\"b\\\\c\\n\\r\\t\\u2028\\u0001é\""
        );
    }

    #[test]
    fn translucent_theme_surfaces_stay_opaque_but_clear_pages_do_not() {
        let alpha = |a| {
            super::super::engine::background(rune::Color {
                a,
                ..Default::default()
            })
            .alpha
        };
        assert!((alpha(0.85) - 1.).abs() < f64::EPSILON);
        assert!(alpha(0.).abs() < f64::EPSILON);
    }
}
