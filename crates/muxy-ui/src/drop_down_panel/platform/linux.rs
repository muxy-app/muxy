mod panel;
mod shortcut;
pub(super) use panel::PanelAdapter;
pub(super) use shortcut::LinuxShortcutBackendFactory;

use async_channel::Sender;
use gpui::{Keystroke, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::PanelFailure;
use crate::drop_down_panel::keys::{CONTROL, KeyCombo, OPTION, SHIFT};
use crate::drop_down_panel::{DropDownPanelShortcut, ShortcutRecordingEvent};
use crate::{ServiceError, Support, tr};

pub const CAPABILITY: Support<PanelFailure> = Ok(());

pub(super) fn wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|value| value == "wayland")
}

pub(super) fn capability(window: &Window) -> Support<PanelFailure> {
    let x11 = HasWindowHandle::window_handle(window).is_ok_and(|handle| {
        matches!(
            handle.as_raw(),
            RawWindowHandle::Xcb(_) | RawWindowHandle::Xlib(_)
        )
    });
    availability(x11, wayland_session())
}

fn availability(x11: bool, wayland: bool) -> Support<PanelFailure> {
    if wayland {
        Err(PanelFailure::Wayland.into())
    } else if !x11 {
        Err(PanelFailure::NoX11Display.into())
    } else {
        Ok(())
    }
}

#[derive(Debug)]
pub struct SystemObservers;

#[derive(Debug)]
pub struct ShortcutRecorder(Sender<ShortcutRecordingEvent>);

impl ShortcutRecorder {
    #[allow(
        clippy::unnecessary_wraps,
        reason = "Shared recorder backend interface"
    )]
    pub fn start(sender: Sender<ShortcutRecordingEvent>) -> Result<Self, ServiceError> {
        Ok(Self(sender))
    }

    pub(super) fn record(&self, keystroke: &Keystroke) {
        let _ = self.0.try_send(recording_event(keystroke));
    }
}

fn recording_event(keystroke: &Keystroke) -> ShortcutRecordingEvent {
    if keystroke.key == "escape" {
        return ShortcutRecordingEvent::Cancelled;
    }
    if keystroke.modifiers.platform || keystroke.modifiers.function {
        return ShortcutRecordingEvent::Rejected(
            tr!("Use Control or Alt with a supported key.").to_string(),
        );
    }
    let modifiers = (u64::from(keystroke.modifiers.control) * CONTROL)
        | (u64::from(keystroke.modifiers.alt) * OPTION)
        | (u64::from(keystroke.modifiers.shift) * SHIFT);
    let combo = KeyCombo::new(&keystroke.key, modifiers).canonicalized();
    let Some(virtual_key_code) =
        virtual_key_code(&combo.key).filter(|_| combo.is_supported_shortcut())
    else {
        return ShortcutRecordingEvent::Rejected(
            tr!("Use Control or Alt with a supported key.").to_string(),
        );
    };
    ShortcutRecordingEvent::Captured(DropDownPanelShortcut::KeyCombo {
        key_combo: combo,
        virtual_key_code,
    })
}

fn virtual_key_code(key: &str) -> Option<u16> {
    Some(match key {
        "a" => 0,
        "s" => 1,
        "d" => 2,
        "f" => 3,
        "h" => 4,
        "g" => 5,
        "z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        "b" => 11,
        "q" => 12,
        "w" => 13,
        "e" => 14,
        "r" => 15,
        "y" => 16,
        "t" => 17,
        "1" => 18,
        "2" => 19,
        "3" => 20,
        "4" => 21,
        "6" => 22,
        "5" => 23,
        "=" => 24,
        "9" => 25,
        "7" => 26,
        "-" => 27,
        "8" => 28,
        "0" => 29,
        "]" => 30,
        "o" => 31,
        "u" => 32,
        "[" => 33,
        "i" => 34,
        "p" => 35,
        "return" => 36,
        "l" => 37,
        "j" => 38,
        "'" => 39,
        "k" => 40,
        ";" => 41,
        "\\" => 42,
        "," => 43,
        "/" => 44,
        "n" => 45,
        "m" => 46,
        "." => 47,
        "tab" => 48,
        "space" => 49,
        "`" => 50,
        "*" => 67,
        "+" => 69,
        "leftarrow" => 123,
        "rightarrow" => 124,
        "downarrow" => 125,
        "uparrow" => 126,
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn imported_shortcuts_keep_their_key_name_and_macos_key_code() {
        let saved = DropDownPanelShortcut::KeyCombo {
            key_combo: KeyCombo::new("q", CONTROL | OPTION),
            virtual_key_code: 0,
        };
        assert_eq!(super::super::canonicalize(&saved), Some(saved));
    }

    #[test]
    fn xwayland_never_claims_a_system_wide_shortcut() {
        assert_eq!(availability(true, true), Err(PanelFailure::Wayland.into()));
        assert_eq!(availability(false, true), Err(PanelFailure::Wayland.into()));
        assert_eq!(
            availability(false, false),
            Err(PanelFailure::NoX11Display.into())
        );
        assert!(availability(true, false).is_ok());
    }

    #[test]
    fn recording_rejects_typing_and_super_without_reinterpreting_them() {
        for key in ["a", "shift-a", "cmd-a"] {
            assert!(matches!(
                recording_event(&Keystroke::parse(key).unwrap()),
                ShortcutRecordingEvent::Rejected(_)
            ));
        }
        let ShortcutRecordingEvent::Captured(DropDownPanelShortcut::KeyCombo {
            key_combo,
            virtual_key_code,
        }) = recording_event(&Keystroke::parse("ctrl-alt-space").unwrap())
        else {
            panic!("capture");
        };
        assert_eq!(virtual_key_code, 49);
        assert_eq!(key_combo.modifiers, CONTROL | OPTION);
        assert_eq!(
            recording_event(&Keystroke::parse("escape").unwrap()),
            ShortcutRecordingEvent::Cancelled
        );
    }
}
