use muxy_app_core::{PaneId, settings::OptionAsAlt};
use muxy_protocol::{KeyAction, KeyEvent, KeyModifiers as M, Modes, TerminalInput};
use rune::{Key, KeyEvent as Event, Mods, PhysicalKeyCode, Tx};

use super::{Effects, Quitting, S, Win, messages::SessionCmd};

pub(crate) fn option_mode(setting: OptionAsAlt) -> rune::OptionAsAlt {
    match setting {
        OptionAsAlt::True => rune::OptionAsAlt::Both,
        OptionAsAlt::False => rune::OptionAsAlt::None,
        OptionAsAlt::Left => rune::OptionAsAlt::Left,
        OptionAsAlt::Right => rune::OptionAsAlt::Right,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn modifier(d: &mut crate::desktop::Desktop, ev: &Event, tx: &mut Tx) -> bool {
    let Key::Modifier { modifier, pressed } = ev.key else {
        return false;
    };
    let side = match modifier {
        rune::Modifier::AltLeft => 0,
        rune::Modifier::AltRight => 1,
        _ => return false,
    };
    d.model.windows.entry(Win::Main).or_default().option[side] = pressed;
    tx.live_only();
    true
}

fn modifiers(m: Mods, tx: &Tx) -> M {
    let mac = cfg!(target_os = "macos");
    let mut mods = M::default();
    mods.set(M::SHIFT, m.shift);
    mods.set(M::ALT, m.alt);
    mods.set(M::CTRL, m.ctrl || !mac && m.cmd);
    mods.set(M::SUPER, m.logo || mac && m.cmd);
    mods.set(M::CAPS_LOCK, tx.key_modifier_state().caps_lock());
    mods.set(M::NUM_LOCK, tx.key_modifier_state().num_lock());
    mods
}

fn key_event(ev: &Event, tx: &Tx, option_as_alt: bool) -> Option<KeyEvent> {
    let mods = modifiers(ev.mods, tx);

    let mut text = String::new();
    let mut base = None;
    let mut key = match &ev.key {
        Key::Text(_) | Key::Command(_) => {
            text = rune::dom_key(&ev.key)?.into_owned();
            let mut chars = text.chars();
            base = tx.key_base().or_else(|| {
                chars
                    .next()
                    .filter(|_| chars.next().is_none())
                    .map(|c| c.to_ascii_lowercase())
            });
            if let Some(ch) = base
                && (mods.contains(M::CTRL) || ev.mods.alt && option_as_alt)
            {
                text = if ev.mods.shift {
                    ch.to_uppercase().collect()
                } else {
                    ch.to_string()
                };
            }
            base.map_or_else(String::new, |c| c.to_string())
        }
        Key::Enter
        | Key::Tab
        | Key::Backspace
        | Key::Escape
        | Key::Delete
        | Key::Insert
        | Key::Home
        | Key::End
        | Key::PageUp
        | Key::PageDown
        | Key::Left
        | Key::Right
        | Key::Up
        | Key::Down
        | Key::Function(_) => rune::dom_key(&ev.key)?
            .trim_start_matches("Arrow")
            .to_ascii_lowercase(),
        _ => return None,
    };
    let mut consumed = M::default();
    if !text.is_empty() {
        consumed.set(M::SHIFT, ev.mods.shift);
        consumed.set(
            M::ALT,
            ev.mods.alt && !option_as_alt && !mods.contains(M::CTRL),
        );
    }
    if let Some(code) = tx.physical_key() {
        if let Some(name) = rune::dom_code(code).filter(|s| s.starts_with("Numpad")) {
            key = name.to_ascii_lowercase();
        } else if !text.is_empty()
            && let Ok(shortcut) = rune::Shortcut::from_physical_key(code, Mods::NONE)
            && let rune::ChordKey::Char(c) = shortcut.to_chord().key()
        {
            key = c.to_string();
        }
    }
    Some(KeyEvent {
        key,
        modifiers: mods,
        consumed_modifiers: consumed,
        text,
        unshifted_codepoint: base.map_or(0, u32::from),
        option_as_alt,
        action: if tx.key_repeat() {
            KeyAction::Repeat
        } else {
            KeyAction::Press
        },
    })
}

#[derive(Default)]
pub(super) struct Keyboard(Vec<(Option<PhysicalKeyCode>, KeyEvent)>);

impl Keyboard {
    fn update(
        &mut self,
        event: KeyEvent,
        code: Option<PhysicalKeyCode>,
        up: bool,
    ) -> Option<KeyEvent> {
        let held = self.0.iter().position(|(id, key)| match (code, id) {
            (Some(code), Some(id)) => code == *id,
            _ => key.key == event.key,
        });
        if up {
            let mut key = self.0.swap_remove(held?).1;
            key.action = KeyAction::Release;
            key.modifiers = event.modifiers;
            return Some(key);
        }
        let input = TerminalInput::Key(event);
        input.validate().ok()?;
        let TerminalInput::Key(mut event) = input else {
            return None;
        };
        if let Some(index) = held {
            event.action = KeyAction::Repeat;
            self.0[index].1 = event.clone();
        } else if self.0.len() < 64 {
            self.0.push((code, event.clone()));
        }
        Some(event)
    }
}

impl S {
    pub(crate) fn key_input(
        &mut self,
        win: Win,
        id: PaneId,
        ev: &Event,
        tx: &Tx,
        up: bool,
    ) -> Option<SessionCmd> {
        let [left, right] = self.windows.get(&win)?.option;
        let alt =
            !cfg!(target_os = "macos") || self.terminal.macos_option_as_alt.enabled(left, right);
        let pane = self.pane_runtime.get_mut(&id)?;
        if self.quitting != Quitting::Idle || pane.retained || pane.window != Some(win) {
            return None;
        }
        pane.live()?;
        let key = key_event(ev, tx, alt)?;
        if pane.server_input {
            let input = TerminalInput::Key(pane.keyboard.update(key, tx.physical_key(), up)?);
            Some(SessionCmd::Input(id, input))
        } else if !up {
            Some(SessionCmd::Bytes(
                id,
                encode(&ev.key, key, pane.grid()?.modes)?,
            ))
        } else {
            None
        }
    }

    pub(super) fn release_keys(&mut self, win: Win, id: PaneId, out: &mut Effects) {
        if let Some(pane) = self.pane_runtime.get_mut(&id) {
            for (_, mut key) in std::mem::take(&mut pane.keyboard.0) {
                key.action = KeyAction::Release;
                self.session_command(win, SessionCmd::Input(id, TerminalInput::Key(key)), out);
            }
        }
    }
}

fn encode(logical: &Key, key: KeyEvent, modes: Modes) -> Option<Vec<u8>> {
    let flags = key.modifiers;
    if flags.contains(M::SUPER) {
        return None;
    }
    let shift = flags.contains(M::SHIFT);
    let ctrl = flags.contains(M::CTRL);
    let alt = flags.contains(M::ALT) && !key.consumed_modifiers.contains(M::ALT);
    let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let cursor = |suffix, application| match (modifier, application) {
        (1, true) => format!("\x1bO{suffix}"),
        (1, false) => format!("\x1b[{suffix}"),
        _ => format!("\x1b[1;{modifier}{suffix}"),
    };
    let function = |number| {
        if modifier == 1 {
            format!("\x1b[{number}~")
        } else {
            format!("\x1b[{number};{modifier}~")
        }
    };
    let sequence = match logical {
        Key::Up => cursor('A', modes.application_cursor_keys),
        Key::Down => cursor('B', modes.application_cursor_keys),
        Key::Right => cursor('C', modes.application_cursor_keys),
        Key::Left => cursor('D', modes.application_cursor_keys),
        Key::Home => cursor('H', modes.application_cursor_keys),
        Key::End => cursor('F', modes.application_cursor_keys),
        Key::PageUp => function(5),
        Key::PageDown => function(6),
        Key::Insert => function(2),
        Key::Delete => function(3),
        Key::Function(n @ 1..=4) => cursor(char::from(b'P' + n - 1), true),
        Key::Function(n @ 5..=20) => function(
            [
                15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34,
            ][usize::from(n - 5)],
        ),
        _ => {
            let mut bytes = match logical {
                Key::Enter => vec![b'\r'],
                Key::Backspace if ctrl => vec![8],
                Key::Backspace => vec![127],
                Key::Escape => vec![27],
                Key::Tab if shift => b"\x1b[Z".to_vec(),
                Key::Tab => vec![b'\t'],
                _ if ctrl => vec![control(&key.text)?],
                _ if !key.text.is_empty() && !key.text.chars().any(char::is_control) => {
                    key.text.into_bytes()
                }
                _ => return None,
            };
            if alt {
                bytes.insert(0, 27);
            }
            return Some(bytes);
        }
    };
    Some(sequence.into_bytes())
}

fn control(key: &str) -> Option<u8> {
    match key {
        "space" | " " | "@" | "2" => Some(0),
        "[" | "3" => Some(0x1b),
        "\\" | "4" => Some(0x1c),
        "]" | "5" => Some(0x1d),
        "^" | "6" => Some(0x1e),
        "_" | "-" | "7" | "/" => Some(0x1f),
        "?" | "8" => Some(0x7f),
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
            Some(key.as_bytes()[0].to_ascii_uppercase() - b'@')
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_option_and_control_keys_follow_cursor_mode_and_modifiers() {
        for (key, mods, bytes) in [
            (Key::Command('a'), Mods::CTRL, "\x01"),
            (Key::Command(' '), Mods::CTRL, "\0"),
            (Key::Backspace, Mods::CTRL, "\x08"),
            (Key::Backspace, Mods::ALT, "\x1b\x7f"),
            (Key::Command('a'), Mods::CTRL | Mods::ALT, "\x1b\x01"),
            (Key::Tab, Mods::SHIFT, "\x1b[Z"),
            (Key::Up, Mods::NONE, "\x1bOA"),
            (Key::Left, Mods::SHIFT | Mods::CTRL, "\x1b[1;6D"),
            (Key::Home, Mods::ALT, "\x1b[1;3H"),
            (Key::End, Mods::NONE, "\x1bOF"),
            (Key::Function(2), Mods::CTRL, "\x1b[1;5Q"),
            (Key::Function(12), Mods::SHIFT, "\x1b[24;2~"),
        ] {
            let ev = Event { key, mods };
            for alt in [true, false] {
                let modes = Modes {
                    application_cursor_keys: true,
                    ..Modes::default()
                };
                let result =
                    key_event(&ev, &Tx::default(), alt).and_then(|k| encode(&ev.key, k, modes));
                assert_eq!(result.as_deref(), Some(bytes.as_bytes()), "{ev:?}");
            }
        }
        let ev = Event {
            key: Key::Command('c'),
            mods: Mods::LOGO,
        };
        assert!(
            key_event(&ev, &Tx::default(), true)
                .and_then(|k| encode(&ev.key, k, Modes::default()))
                .is_none()
        );
    }
}
