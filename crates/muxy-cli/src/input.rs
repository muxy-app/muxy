use muxy_client::input::{Key, Modifiers, encode_key};
use muxy_protocol::Modes;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

#[derive(Clone, Debug)]
pub(crate) enum Input {
    Key(KeyEvent),
    Paste(String),
    Bytes(Vec<u8>),
}

impl Input {
    pub(crate) fn length(&self) -> usize {
        match self {
            Self::Key(_) => 16,
            Self::Paste(text) => text.len() + 12,
            Self::Bytes(bytes) => bytes.len(),
        }
    }

    pub(crate) fn encode(self, modes: Modes) -> Vec<u8> {
        match self {
            Self::Key(key) => encode(key, modes).unwrap_or_default(),
            Self::Paste(text) => muxy_client::input::paste(&text, modes),
            Self::Bytes(bytes) => bytes,
        }
    }
}

pub(crate) fn encode(key: KeyEvent, modes: Modes) -> Option<Vec<u8>> {
    if key.kind == KeyEventKind::Release
        || key
            .modifiers
            .intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META)
    {
        return None;
    }
    let modifiers = Modifiers {
        shift: key.modifiers.contains(KeyModifiers::SHIFT),
        alt: key.modifiers.contains(KeyModifiers::ALT),
        control: key.modifiers.contains(KeyModifiers::CONTROL),
    };
    let mut character = [0; 4];
    let key = match key.code {
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Right => Key::Right,
        KeyCode::Left => Key::Left,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Insert => Key::Insert,
        KeyCode::Delete => Key::Delete,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::F(number @ 1..=12) => Key::Function(number),
        KeyCode::Enter => Key::Enter,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Esc => Key::Escape,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Char(value) => Key::Text(value.encode_utf8(&mut character)),
        _ => return None,
    };
    encode_key(key, modifiers, modes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_cannot_end_the_bracketed_paste_early() {
        let modes = Modes {
            bracketed_paste: true,
            ..Modes::default()
        };
        let bytes = Input::Paste("one\n\x1b[201~two\u{009b}201~".to_owned()).encode(modes);
        assert_eq!(bytes, b"\x1b[200~one\r[201~two201~\x1b[201~");
    }
}
