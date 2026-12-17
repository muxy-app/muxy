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
                let key = event
                    .charactersByApplyingModifiers(flags & (Flags::Command | Flags::Shift))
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
    equivalent: impl FnOnce() -> bool,
    edit: impl FnOnce() -> bool,
) -> bool {
    if escape && key.key == Key::Escape {
        send(None);
        true
    } else if action.is_some() {
        send(action);
        true
    } else {
        key.mods.cmd && (equivalent() || edit())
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
            if owns_key
                && let Some(key) = key_event(ev)
                && route(
                    &key,
                    shortcut(&map, browser, &key),
                    escape.get(),
                    |action| handle.update(move |d, tx| deliver(d, tx, id, win, action.as_deref())),
                    || {
                        let handled: Bool = unsafe {
                            msg_send![super(&*page, WKWebView::class()), performKeyEquivalent: ev]
                        };
                        handled.as_bool()
                    },
                    || edit(&page, &key),
                )
            {
                return ptr::null_mut();
            }
            event.as_ptr()
        });
        let token = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)?
        };
        Some(Self { win, token })
    }
}
