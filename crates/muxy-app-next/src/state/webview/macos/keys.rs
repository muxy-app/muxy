use std::ptr::{self, NonNull};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{ClassType, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventMask, NSEventModifierFlags as Flags, NSEventType, NSView,
};
use objc2_web_kit::WKWebView;
use rune::{AppHandle, Key, KeyContext, KeyEvent, Keymap, Mods, StrokeRef};

use super::{Desktop, PaneId, Win};
use crate::commands;
use crate::desktop::dispatch;
use crate::state::messages::Msg;

fn key_event(event: &NSEvent) -> Option<KeyEvent> {
    if !matches!(event.r#type(), NSEventType::KeyDown | NSEventType::KeyUp) {
        return None;
    }
    let flags = event.modifierFlags();
    let command = flags.contains(Flags::Command);
    let mods = Mods {
        cmd: command,
        logo: command,
        alt: flags.contains(Flags::Option),
        shift: flags.contains(Flags::Shift),
        ctrl: flags.contains(Flags::Control),
    };
    let chars = event.charactersIgnoringModifiers()?.to_string();
    let key = match chars.as_str() {
        "\r" | "\u{3}" | "\n" => Key::Enter,
        "\u{7f}" | "\u{8}" => Key::Backspace,
        "\u{1b}" => Key::Escape,
        "\t" | "\u{19}" => Key::Tab,
        "\u{f700}" => Key::Up,
        "\u{f701}" => Key::Down,
        "\u{f702}" => Key::Left,
        "\u{f703}" => Key::Right,
        "\u{f727}" | "\u{f746}" => Key::Insert,
        "\u{f728}" => Key::Delete,
        "\u{f729}" => Key::Home,
        "\u{f72b}" => Key::End,
        "\u{f72c}" => Key::PageUp,
        "\u{f72d}" => Key::PageDown,
        " " => Key::Text(chars),
        _ => {
            let first = chars.chars().next()?;
            if ('\u{f704}'..='\u{f71b}').contains(&first) {
                Key::Function(u8::try_from(u32::from(first) - 0xf703).ok()?)
            } else if command {
                let key = objc2::MainThreadMarker::new()
                    .and_then(|_| {
                        event.charactersByApplyingModifiers(flags & (Flags::Command | Flags::Shift))
                    })
                    .and_then(|s| s.to_string().chars().next())
                    .unwrap_or(first);
                Key::Command(key.to_ascii_lowercase())
            } else {
                Key::Text(chars)
            }
        }
    };
    Some(KeyEvent { key, mods })
}

fn shortcut(map: &Keymap, browser: bool, key: &KeyEvent) -> Option<String> {
    let mut context = KeyContext::new().with_tag("WorkspaceTabs");
    if browser {
        context = context.with_tag("Browser");
    }
    let found = map.match_strokes(&[StrokeRef::from_event(key)], &context, &[&context]);
    found.exact.into_iter().next().flatten().filter(|id| {
        !matches!(id.as_str(), "copy" | "paste")
            && (browser || !matches!(id.as_str(), "find" | "find_next" | "find_previous"))
    })
}

fn route(
    key: &KeyEvent,
    action: Option<String>,
    escape: bool,
    send: impl FnOnce(Option<String>),
    page_edit: impl FnOnce() -> bool,
    equivalent: impl FnOnce() -> bool,
) -> bool {
    if escape && key.key == Key::Escape {
        send(None);
        true
    } else if action.is_some() {
        send(action);
        true
    } else {
        key.mods.cmd && (page_edit() || equivalent())
    }
}

fn edit(page: &WKWebView, key: &KeyEvent) -> bool {
    if key.mods.ctrl || key.mods.alt {
        return false;
    }
    let action = match (&key.key, key.mods.shift) {
        (Key::Command('a'), false) => sel!(selectAll:),
        (Key::Command('x'), false) => sel!(cut:),
        (Key::Command('c'), false) => sel!(copy:),
        (Key::Command('v'), false) => sel!(paste:),
        (Key::Command('z'), false) => sel!(undo:),
        (Key::Command('z'), true) => sel!(redo:),
        _ => return false,
    };
    unsafe {
        NSApplication::sharedApplication(page.mtm()).sendAction_to_from(action, Some(page), None)
    }
}

fn deliver(d: &mut Desktop, tx: &mut rune::Tx, id: PaneId, win: Win, action: Option<&str>) {
    if d.model.active(win) != Some(id)
        || d.model
            .windows
            .get(&win)
            .is_none_or(super::WindowUi::hides_webviews)
    {
        return;
    }
    let Some(action) = action else {
        d.model.gesture = None;
        if let Some(ghost) = &d.ghost {
            ghost.hide();
        }
        return;
    };
    if let Some(cmd) = commands::all().find(|c| c.id() == action) {
        dispatch(d, cmd.message(win), tx);
    } else if let Some(custom) = d
        .model
        .settings
        .commands
        .iter()
        .find(|c| c.shortcut_id() == action)
    {
        dispatch(d, Msg::CustomCommand(win, custom.id.clone()), tx);
    }
}

pub(super) struct Monitor {
    pub(super) win: Win,
    token: Retained<AnyObject>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe { NSEvent::removeMonitor(&self.token) }
    }
}

impl Monitor {
    pub(super) fn new(
        win: Win,
        id: PaneId,
        page: Retained<WKWebView>,
        browser: bool,
        map: Keymap,
        handle: AppHandle<Desktop>,
        escape: std::rc::Rc<std::cell::Cell<bool>>,
    ) -> Option<Self> {
        let block = RcBlock::new(move |event: NonNull<NSEvent>| {
            let ev = unsafe { event.as_ref() };
            let owns_key = page.window().is_some_and(|window| {
                window.isKeyWindow()
                    && ev.window(page.mtm()).as_ref() == Some(&window)
                    && !page.isHiddenOrHasHiddenAncestor()
                    && window.firstResponder().is_some_and(|r| {
                        r.downcast_ref::<NSView>()
                            .is_some_and(|v| v.isDescendantOf(&page))
                    })
            });
            if browser
                && ev.r#type() == NSEventType::LeftMouseDown
                && ev.window(page.mtm()) == page.window()
                && !page.isHiddenOrHasHiddenAncestor()
                && page.mouse_inRect(
                    page.convertPoint_fromView(ev.locationInWindow(), None),
                    page.bounds(),
                )
            {
                handle.update(move |d, tx| {
                    crate::state::input::focus(d, id, tx);
                    if let Some(c) = d.pages.controls.get_mut(&id) {
                        c.clicked = Some(std::time::Instant::now());
                    }
                });
            }
            if owns_key
                && let Some(key) = key_event(ev)
                && route(
                    &key,
                    shortcut(&map, browser, &key),
                    escape.get(),
                    |action| handle.update(move |d, tx| deliver(d, tx, id, win, action.as_deref())),
                    || edit(&page, &key),
                    || {
                        let handled: Bool = unsafe {
                            msg_send![super(&*page, WKWebView::class()), performKeyEquivalent: ev]
                        };
                        handled.as_bool()
                    },
                )
            {
                return ptr::null_mut();
            }
            event.as_ptr()
        });
        let token = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown | NSEventMask::LeftMouseDown,
                &block,
            )?
        };
        Some(Self { win, token })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "Native key fixtures")]

    use super::*;
    use muxy_app_core::settings::{Settings, TerminalBindings};
    use muxy_core::shortcuts::ShortcutId as Id;
    use objc2_foundation::{NSPoint, NSString};
    use std::cell::Cell;

    fn native(kind: NSEventType, flags: Flags, code: u16, chars: &str) -> KeyEvent {
        let text = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, NSPoint::ZERO, flags, 0.0, 0, None, &text, &text, false, code,
        ).expect("key event");
        key_event(&event).expect("mapped key")
    }

    fn bindings(settings: &Settings) -> Keymap {
        commands::keymap::build(settings, &TerminalBindings::default())
    }

    #[test]
    fn native_keys_match_the_workspace_and_browser_catalog() {
        let map = bindings(&Settings::default());
        let down = NSEventType::KeyDown;
        for kind in [down, NSEventType::KeyUp] {
            let enter = native(kind, Flags::Shift | Flags::Command, 36, "\r");
            assert_eq!(enter.key, Key::Enter);
            assert_eq!(enter.mods, Mods::CMD | Mods::LOGO | Mods::SHIFT);
            assert_eq!(
                shortcut(&map, true, &enter).as_deref(),
                Some(Id::ToggleZoomPane.name())
            );
        }
        for (flags, code, text, id) in [
            (Flags::Control, 33, "[", Id::PreviousProject),
            (
                Flags::Command | Flags::Option,
                123,
                "\u{f702}",
                Id::FocusPaneLeft,
            ),
            (Flags::Command, 17, "t", Id::NewTab),
            (Flags::Command, 13, "w", Id::ClosePane),
            (Flags::Command, 30, "]", Id::BrowserForward),
        ] {
            let key = native(down, flags, code, text);
            assert_eq!(
                shortcut(&map, true, &key).as_deref(),
                Some(id.name()),
                "{key:?}"
            );
        }
        assert_eq!(
            native(down, Flags::Function, 111, "\u{f70f}").key,
            Key::Function(12)
        );
        assert_eq!(native(down, Flags::Shift, 48, "\u{19}").key, Key::Tab);
    }

    #[test]
    fn unbound_commands_try_webkit_editing_before_menu_equivalents_and_plain_input_passes_through()
    {
        let map = bindings(&Settings::default());
        let plain = Key::Text("x".into()).into();
        let calls = Cell::new(0);
        let record = || calls.set(calls.get() + 1);
        assert!(!route(
            &plain,
            shortcut(&map, true, &plain),
            false,
            |_| record(),
            || {
                record();
                true
            },
            || {
                record();
                true
            }
        ));
        assert_eq!(calls.get(), 0);
        for c in ['a', 'v', 'x', 'c', 'z', 'f', 'g'] {
            let key = KeyEvent {
                key: Key::Command(c),
                mods: Mods::CMD | Mods::LOGO,
            };
            for (page, menu) in [(true, false), (false, true), (false, false)] {
                calls.set(0);
                let handled = route(
                    &key,
                    shortcut(&map, false, &key),
                    false,
                    |_| calls.set(100),
                    || {
                        record();
                        page
                    },
                    || {
                        calls.set(calls.get() + 2);
                        menu
                    },
                );
                assert_eq!(calls.get(), if page { 1 } else { 3 }, "{key:?}");
                assert_eq!(handled, page || menu);
            }
        }
    }

    #[test]
    fn escape_and_kept_keys_can_replace_bindings_during_dispatch() {
        let mut settings = Settings::default();
        let mut map = bindings(&settings);
        let key = KeyEvent {
            key: Key::Command('t'),
            mods: Mods::CMD | Mods::LOGO,
        };
        let mut sent = Vec::new();
        for (event, escape) in [(&key, false), (&Key::Escape.into(), true)] {
            let action = shortcut(&map, true, event);
            assert!(route(
                event,
                action,
                escape,
                |action| {
                    sent.push(action);
                    settings.keymap = settings
                        .keymap
                        .with_binding(
                            Id::NewTab.name(),
                            Some("ctrl-alt-y".parse().expect("chord")),
                        )
                        .expect("rebind");
                    map = bindings(&settings);
                },
                || false,
                || false
            ));
        }
        assert_eq!(sent, [Some(Id::NewTab.name().to_owned()), None]);
        assert!(shortcut(&map, true, &key).is_none());
        let rebound = native(
            NSEventType::KeyDown,
            Flags::Control | Flags::Option,
            16,
            "y",
        );
        assert_eq!(
            shortcut(&map, true, &rebound).as_deref(),
            Some(Id::NewTab.name())
        );
    }
}
