use muxy_client::input;
use muxy_protocol::{KeyAction, KeyEvent, KeyModifiers, Modes};
use muxy_ui::runtime::{Keystroke, Modifiers};

#[derive(Default)]
pub(super) struct Keyboard {
    pub(super) pending: Option<KeyEvent>,
    pressed: std::collections::BTreeMap<String, KeyEvent>,
}

impl Keyboard {
    pub(super) fn is_pressed(&self, key: &str) -> bool {
        self.pressed.contains_key(&identity(key))
    }

    pub(super) fn press(&mut self, event: &KeyEvent) {
        if self.pressed.len() < 64 || self.is_pressed(&event.key) {
            self.pressed.insert(identity(&event.key), event.clone());
        }
    }

    pub(super) fn release(&mut self, key: &Keystroke) -> Option<KeyEvent> {
        self.pending = None;
        let mut event = self.pressed.remove(&identity(&key.key))?;
        event.action = KeyAction::Release;
        event.modifiers = modifiers(key.modifiers);
        Some(event)
    }

    pub(super) fn release_all(&mut self) -> Vec<KeyEvent> {
        self.pending = None;
        std::mem::take(&mut self.pressed)
            .into_values()
            .map(|mut event| {
                event.action = KeyAction::Release;
                event
            })
            .collect()
    }
}

fn identity(key: &str) -> String {
    if let Some(index) = [
        "!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "_", "+", "{", "}", "|", ":", "\"", "<",
        ">", "?", "~",
    ]
    .iter()
    .position(|shifted| *shifted == key)
    {
        return [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", "[", "]", "\\", ";", "'",
            ",", ".", "/", "`",
        ][index]
            .into();
    }
    key.to_lowercase()
}

fn modifiers(mods: Modifiers) -> KeyModifiers {
    let mut result = KeyModifiers::default();
    result.set(KeyModifiers::SHIFT, mods.shift);
    result.set(KeyModifiers::ALT, mods.alt);
    result.set(KeyModifiers::CTRL, mods.control);
    result.set(KeyModifiers::SUPER, mods.platform);
    result
}

pub(super) fn key_event(key: &Keystroke, held: bool, option_as_alt: bool) -> KeyEvent {
    let logical = if key.key == "space" { " " } else { &key.key };
    let character = (logical.chars().count() == 1).then(|| logical.to_owned());
    let text = if key.modifiers.control || (key.modifiers.alt && option_as_alt) {
        character.map(|text| {
            if key.modifiers.shift {
                text.to_uppercase()
            } else {
                text
            }
        })
    } else {
        key.key_char.clone().or(character)
    }
    .filter(|text| {
        !text
            .chars()
            .any(|ch| ch.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&ch))
    })
    .unwrap_or_default();
    let mut consumed = KeyModifiers::default();
    if !text.is_empty() {
        consumed.set(KeyModifiers::SHIFT, key.modifiers.shift);
        consumed.set(KeyModifiers::ALT, key.modifiers.alt && !option_as_alt);
    }
    KeyEvent {
        key: key.key.clone(),
        action: if held {
            KeyAction::Repeat
        } else {
            KeyAction::Press
        },
        modifiers: modifiers(key.modifiers),
        consumed_modifiers: consumed,
        unshifted_codepoint: if logical.chars().count() == 1 {
            logical.chars().next().map_or(0, u32::from)
        } else {
            0
        },
        text,
        option_as_alt,
    }
}

pub(super) fn paste_chunks(mut bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        let mut end = bytes.len().min(muxy_protocol::MAX_INPUT);
        if end < bytes.len() {
            while end > 0 && bytes[end] & 0xc0 == 0x80 {
                end -= 1;
            }
            if end > 0 && bytes[end - 1] == b'\r' && bytes[end] == b'\n' {
                end -= 1;
            }
            if end == 0 {
                end = muxy_protocol::MAX_INPUT;
            }
        }
        let (chunk, rest) = bytes.split_at(end);
        bytes = rest;
        Some(chunk)
    })
}

pub(crate) fn uses_text_input(key: &Keystroke, option_as_alt: bool) -> bool {
    !key.modifiers.platform
        && !key.modifiers.control
        && (!key.modifiers.alt || !option_as_alt)
        && key
            .key_char
            .as_deref()
            .is_some_and(|text| !text.is_empty() && !text.chars().any(char::is_control))
}

#[cfg(test)]
pub(crate) fn encode(key: &Keystroke, modes: Modes, option_as_alt: bool) -> Option<Vec<u8>> {
    encode_with_bindings(key, modes, option_as_alt, true)
}

pub(crate) fn encode_with_bindings(
    key: &Keystroke,
    modes: Modes,
    option_as_alt: bool,
    defaults: bool,
) -> Option<Vec<u8>> {
    let modifiers = key.modifiers;
    if modifiers.platform {
        return None;
    }
    if modifiers.alt && !option_as_alt && uses_text_input(key, option_as_alt) {
        return Some(key.key_char.as_deref()?.as_bytes().to_vec());
    }
    let word_jump = cfg!(target_os = "macos")
        && defaults
        && modifiers.alt
        && !modifiers.shift
        && !modifiers.control;
    let name = key.key.as_str();
    let shifted;
    let terminal_key = match name {
        "left" if word_jump => return Some(b"\x1bb".to_vec()),
        "right" if word_jump => return Some(b"\x1bf".to_vec()),
        "up" => input::Key::Up,
        "down" => input::Key::Down,
        "right" => input::Key::Right,
        "left" => input::Key::Left,
        "home" => input::Key::Home,
        "end" => input::Key::End,
        "pageup" => input::Key::PageUp,
        "pagedown" => input::Key::PageDown,
        "insert" => input::Key::Insert,
        "delete" => input::Key::Delete,
        "enter" | "return" => input::Key::Enter,
        "backspace" if modifiers.control => input::Key::Text("h"),
        "backspace" => input::Key::Backspace,
        "escape" => input::Key::Escape,
        "tab" if modifiers.shift => input::Key::BackTab,
        "tab" => input::Key::Tab,
        "space" => input::Key::Text(" "),
        _ => match function_number(name) {
            Some(number) => input::Key::Function(number),
            None if modifiers.control => {
                if name.chars().count() != 1 {
                    return None;
                }
                input::Key::Text(name)
            }
            None if modifiers.alt && name.chars().count() == 1 => {
                shifted = if modifiers.shift {
                    name.to_uppercase()
                } else {
                    name.to_owned()
                };
                input::Key::Text(&shifted)
            }
            None => typed_text(key)?,
        },
    };
    input::encode_key(
        terminal_key,
        input::Modifiers {
            shift: modifiers.shift,
            alt: modifiers.alt,
            control: modifiers.control,
        },
        modes,
    )
}

fn typed_text(key: &Keystroke) -> Option<input::Key<'_>> {
    let text = key.key_char.as_deref().filter(|text| !text.is_empty())?;
    (!text.chars().any(char::is_control)).then_some(input::Key::Text(text))
}

fn function_number(name: &str) -> Option<u8> {
    let number = name.strip_prefix('f')?;
    if number.starts_with(['0', '+']) {
        return None;
    }
    number
        .parse()
        .ok()
        .filter(|number| (1..=20).contains(number))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn structured_keys_preserve_text_modifiers_and_pair_only_delivered_presses() {
        let mut key = Keystroke::parse("alt-b").unwrap();
        key.key_char = Some("∫".into());
        let alt = key_event(&key, false, true);
        assert_eq!(alt.text, "b");
        assert_eq!(alt.modifiers, KeyModifiers::ALT);
        assert_eq!(alt.consumed_modifiers, KeyModifiers::default());
        let option = key_event(&key, true, false);
        assert_eq!(option.text, "∫");
        assert_eq!(option.consumed_modifiers, KeyModifiers::ALT);
        assert_eq!(option.action, KeyAction::Repeat);
        let mut keyboard = Keyboard {
            pending: Some(alt.clone()),
            ..Keyboard::default()
        };
        assert!(keyboard.release(&key).is_none());
        assert!(keyboard.pending.is_none());
        keyboard.press(&alt);
        assert!(keyboard.is_pressed("b"));
        assert_eq!(keyboard.release(&key).unwrap().action, KeyAction::Release);
        assert!(!keyboard.is_pressed("b"));
        let shifted = key_event(&Keystroke::parse("!").unwrap(), false, true);
        keyboard.press(&shifted);
        assert!(keyboard.release(&Keystroke::parse("1").unwrap()).is_some());
        keyboard.press(&alt);
        assert_eq!(keyboard.release_all().len(), 1);
        assert_eq!(keyboard.release_all(), []);
    }

    #[test]
    fn paste_chunks_preserve_utf8_and_crlf_boundaries() {
        for suffix in ["界\u{009b}tail", "\r\ntail"] {
            let text = "a".repeat(muxy_protocol::MAX_INPUT - 1) + suffix;
            let chunks: Vec<_> = paste_chunks(text.as_bytes()).collect();
            assert_eq!(chunks.len(), 2);
            assert!(
                chunks
                    .iter()
                    .all(|chunk| chunk.len() <= muxy_protocol::MAX_INPUT)
            );
            assert!(
                chunks
                    .iter()
                    .all(|chunk| std::str::from_utf8(chunk).is_ok())
            );
            assert!(!chunks[0].ends_with(b"\r"));
            assert_eq!(chunks.concat(), text.as_bytes());
        }
        assert_eq!(paste_chunks(&[]).count(), 0);
        let invalid = vec![0xff; muxy_protocol::MAX_INPUT + 1];
        assert_eq!(paste_chunks(&invalid).collect::<Vec<_>>().concat(), invalid);
    }

    #[test]
    fn option_text_and_control_keys() {
        for (chord, character, expected) in [
            ("alt-b", "∫", "\x1bb"),
            ("alt-shift-b", "ı", "\x1bB"),
            ("alt-.", "≥", "\x1b."),
            ("alt-~", "˘", "\x1b~"),
        ] {
            let mut key = Keystroke::parse(chord).unwrap();
            key.key_char = Some(character.into());
            assert_eq!(
                encode(&key, Modes::default(), true),
                Some(expected.as_bytes().to_vec())
            );
            assert_eq!(
                encode(&key, Modes::default(), false),
                Some(character.as_bytes().to_vec())
            );
            assert!(!uses_text_input(&key, true));
            assert!(uses_text_input(&key, false));
        }
        for (chord, expected) in [
            ("ctrl-a", "\x01"),
            ("ctrl-space", "\0"),
            ("ctrl-backspace", "\x08"),
            ("alt-backspace", "\x1b\x7f"),
            ("ctrl-alt-a", "\x1b\x01"),
            ("alt-space", "\x1b "),
            ("shift-tab", "\x1b[Z"),
        ] {
            for option_as_alt in [false, true] {
                assert_eq!(
                    encode(
                        &Keystroke::parse(chord).unwrap(),
                        Modes::default(),
                        option_as_alt
                    ),
                    Some(expected.as_bytes().to_vec())
                );
            }
        }
        assert_eq!(
            encode(&Keystroke::parse("cmd-c").unwrap(), Modes::default(), true),
            None
        );
        let text = Keystroke {
            key: "a".into(),
            key_char: Some("é".into()),
            modifiers: Modifiers::default(),
        };
        assert!(uses_text_input(&text, true));
    }
}
