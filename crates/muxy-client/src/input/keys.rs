use muxy_protocol::Modes;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key<'a> {
    Text(&'a str),
    Enter,
    Tab,
    BackTab,
    Escape,
    Backspace,
    Insert,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
}

const FUNCTION_CODES: [u8; 16] = [
    15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34,
];

pub fn encode_key(key: Key<'_>, modifiers: Modifiers, modes: Modes) -> Option<Vec<u8>> {
    let modifier = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.control);
    let cursor = |suffix: char| {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{suffix}")
        } else if modes.application_cursor_keys {
            format!("\x1bO{suffix}")
        } else {
            format!("\x1b[{suffix}")
        }
    };
    let numbered = |number: u8| {
        if modifier > 1 {
            format!("\x1b[{number};{modifier}~")
        } else {
            format!("\x1b[{number}~")
        }
    };
    let sequence = match key {
        Key::Up => Some(cursor('A')),
        Key::Down => Some(cursor('B')),
        Key::Right => Some(cursor('C')),
        Key::Left => Some(cursor('D')),
        Key::Home => Some(cursor('H')),
        Key::End => Some(cursor('F')),
        Key::Insert => Some(numbered(2)),
        Key::Delete => Some(numbered(3)),
        Key::PageUp => Some(numbered(5)),
        Key::PageDown => Some(numbered(6)),
        Key::Function(number @ 1..=4) => {
            let suffix = char::from(b'P' + number - 1);
            Some(if modifier > 1 {
                format!("\x1b[1;{modifier}{suffix}")
            } else {
                format!("\x1bO{suffix}")
            })
        }
        Key::Function(number @ 5..=20) => Some(numbered(FUNCTION_CODES[usize::from(number - 5)])),
        Key::Function(_) => return None,
        _ => None,
    };
    if let Some(sequence) = sequence {
        return Some(sequence.into_bytes());
    }
    let bytes = match key {
        Key::Enter => vec![b'\r'],
        Key::Tab => vec![b'\t'],
        Key::BackTab => b"\x1b[Z".to_vec(),
        Key::Escape => vec![0x1b],
        Key::Backspace => vec![0x7f],
        Key::Text(text) if modifiers.control => vec![control_byte(text.chars().next()?)?],
        Key::Text(text) => text.as_bytes().to_vec(),
        _ => return None,
    };
    Some(if modifiers.alt {
        [&[0x1b][..], &bytes].concat()
    } else {
        bytes
    })
}

fn control_byte(character: char) -> Option<u8> {
    match character {
        ' ' | '@' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' | '/' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        value if value.is_ascii_alphabetic() => Some(value.to_ascii_uppercase() as u8 - b'@'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes(application_cursor_keys: bool) -> Modes {
        Modes {
            application_cursor_keys,
            bracketed_paste: false,
        }
    }

    #[test]
    fn keys_encode_as_xterm_sequences() {
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let alt = Modifiers { alt: true, ..none };
        let control = Modifiers {
            control: true,
            ..none
        };
        for (key, modifiers, application, expected) in [
            (Key::Up, none, false, &b"\x1b[A"[..]),
            (Key::Up, none, true, b"\x1bOA"),
            (Key::Left, control, true, b"\x1b[1;5D"),
            (Key::End, shift, false, b"\x1b[1;2F"),
            (Key::Delete, alt, false, b"\x1b[3;3~"),
            (Key::Function(1), none, false, b"\x1bOP"),
            (Key::Function(4), control, false, b"\x1b[1;5S"),
            (Key::Function(5), none, false, b"\x1b[15~"),
            (Key::Function(12), none, false, b"\x1b[24~"),
            (Key::Function(13), none, false, b"\x1b[25~"),
            (Key::Function(20), shift, false, b"\x1b[34;2~"),
            (Key::Text("c"), control, false, b"\x03"),
            (Key::Text(" "), control, false, b"\0"),
            (Key::Text("x"), alt, false, b"\x1bx"),
            (Key::Text("é"), none, false, "é".as_bytes()),
            (Key::Backspace, alt, false, b"\x1b\x7f"),
            (Key::BackTab, alt, false, b"\x1b\x1b[Z"),
            (Key::Enter, control, false, b"\r"),
            (Key::Escape, none, false, b"\x1b"),
        ] {
            assert_eq!(
                encode_key(key, modifiers, modes(application)).as_deref(),
                Some(expected),
                "{key:?} {modifiers:?}"
            );
        }
        for key in [
            Key::Function(0),
            Key::Function(21),
            Key::Text("é"),
            Key::Text(""),
        ] {
            assert_eq!(encode_key(key, control, modes(false)), None, "{key:?}");
        }
    }
}
