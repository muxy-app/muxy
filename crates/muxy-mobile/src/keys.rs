use std::path::PathBuf;

use muxy_client::input;
use muxy_protocol::Modes;

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum Key {
    #[doc = " Typed text; with Control, only its first character counts."]
    Character {
        text: String,
    },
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
    #[doc = " F1 to F12."]
    Function {
        number: u8,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
}

pub(crate) fn encode(key: &Key, modifiers: Modifiers, modes: Modes) -> Option<Vec<u8>> {
    let key = match key {
        Key::Character { text } => input::Key::Text(text),
        Key::Enter => input::Key::Enter,
        Key::Tab => input::Key::Tab,
        Key::BackTab => input::Key::BackTab,
        Key::Escape => input::Key::Escape,
        Key::Backspace => input::Key::Backspace,
        Key::Insert => input::Key::Insert,
        Key::Delete => input::Key::Delete,
        Key::Up => input::Key::Up,
        Key::Down => input::Key::Down,
        Key::Left => input::Key::Left,
        Key::Right => input::Key::Right,
        Key::Home => input::Key::Home,
        Key::End => input::Key::End,
        Key::PageUp => input::Key::PageUp,
        Key::PageDown => input::Key::PageDown,
        Key::Function {
            number: number @ 1..=12,
        } => input::Key::Function(*number),
        Key::Function { .. } => return None,
    };
    let modifiers = input::Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        control: modifiers.control,
    };
    input::encode_key(key, modifiers, modes)
}

pub(crate) fn paths(
    paths: &[String],
    quoting: input::PathQuoting,
    modes: Modes,
) -> Option<Vec<u8>> {
    if paths.is_empty() {
        return None;
    }
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    input::quoted_paths(&paths, quoting, modes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxy_client::input::PathQuoting;

    fn modes(application_cursor_keys: bool) -> Modes {
        Modes {
            application_cursor_keys,
            bracketed_paste: false,
        }
    }

    #[test]
    fn keys_encode_like_the_terminal_client() {
        let none = Modifiers::default();
        let control = Modifiers {
            control: true,
            ..none
        };
        let alt = Modifiers { alt: true, ..none };
        assert_eq!(
            encode(&Key::Up, none, modes(false)),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode(&Key::Up, none, modes(true)),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            encode(&Key::Left, control, modes(true)),
            Some(b"\x1b[1;5D".to_vec())
        );
        assert_eq!(
            encode(&Key::Character { text: "c".into() }, control, modes(false)),
            Some(vec![3])
        );
        assert_eq!(
            encode(&Key::Character { text: "x".into() }, alt, modes(false)),
            Some(b"\x1bx".to_vec())
        );
        assert_eq!(
            encode(&Key::Function { number: 5 }, none, modes(false)),
            Some(b"\x1b[15~".to_vec())
        );
        assert_eq!(
            encode(&Key::Function { number: 13 }, none, modes(false)),
            None
        );
        assert_eq!(encode(&Key::Escape, none, modes(false)), Some(vec![0x1b]));
    }

    #[cfg(not(windows))]
    #[test]
    fn pasted_paths_are_quoted_for_a_shell_and_bracketed_when_asked() {
        let uploads = vec![
            "/tmp/muxy-uploads-501/7/pasted-image.png".to_owned(),
            "/tmp/muxy-uploads-501/7/it's here.jpg".to_owned(),
        ];
        assert_eq!(
            paths(&uploads, PathQuoting::Bash, modes(false)),
            Some(
                b"'/tmp/muxy-uploads-501/7/pasted-image.png' '/tmp/muxy-uploads-501/7/it'\\''s here.jpg'"
                    .to_vec()
            )
        );
        assert_eq!(
            paths(&uploads[1..], PathQuoting::Unknown, modes(false)),
            None
        );
        let bracketed = Modes {
            bracketed_paste: true,
            ..modes(false)
        };
        assert_eq!(
            paths(&uploads[..1], PathQuoting::Unknown, bracketed),
            Some(b"\x1b[200~'/tmp/muxy-uploads-501/7/pasted-image.png'\x1b[201~".to_vec())
        );
    }

    #[test]
    fn pasted_paths_must_be_absolute() {
        for quoting in [PathQuoting::Bash, PathQuoting::Unknown] {
            assert_eq!(paths(&[], quoting, modes(false)), None);
            assert_eq!(
                paths(&["relative.png".to_owned()], quoting, modes(false)),
                None
            );
            assert_eq!(
                paths(&["/tmp/a\0b.png".to_owned()], quoting, modes(false)),
                None
            );
        }
    }
}
