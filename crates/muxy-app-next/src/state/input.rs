use muxy_app_core::{PaneId, settings::OptionAsAlt};
use muxy_client::input::{self, PathQuoting};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{KeyAction, KeyEvent, KeyModifiers as M, MAX_INPUT, Modes, TerminalInput};
use rune::{Ime, Key, KeyEvent as Event, Mods, PhysicalKeyCode, StrokeRef, Tx};

use super::{Effects, Epoch, Msg, Quitting, S, Win, effects, messages::SessionCmd};
use crate::desktop::Desktop;

#[derive(Default)]
pub(super) enum Composition {
    #[default]
    Idle,
    Marked {
        channel: (Epoch, muxy_protocol::ChannelId),
        text: String,
        anchor: usize,
    },
    Cancelled,
}

impl Composition {
    pub(super) fn cancel(&mut self) {
        if matches!(self, Self::Marked { .. }) {
            *self = Self::Cancelled;
        }
    }
}

impl S {
    pub(crate) fn preedit(&self, win: Win, pane: PaneId) -> Option<(&str, &str)> {
        let ui = self.windows.get(&win)?;
        let Composition::Marked {
            channel,
            text,
            anchor,
        } = &ui.composition
        else {
            return None;
        };
        (ui.focused_pane() == Some(pane) && self.pane_runtime.get(&pane)?.live()? == *channel)
            .then(|| text.split_at(*anchor))
    }
}

pub(crate) fn hold_for_echo(tx: &mut Tx) {
    tx.hold_frame(std::time::Duration::from_millis(1));
}

pub(crate) fn ime(d: &mut Desktop, event: &Ime, tx: &mut Tx) -> bool {
    let win = Win::key(tx.window_key());
    let Some(ui) = d.model.windows.get_mut(&win) else {
        return false;
    };
    let target = ui.focused_pane().and_then(|id| {
        let channel = d.model.pane_runtime.get(&id)?.live()?;
        (tx.focused() == Some(&format!("pane-{id}"))).then_some((id, channel))
    });
    let composition = &mut ui.composition;
    match event {
        Ime::Disabled => return matches!(std::mem::take(composition), Composition::Marked { .. }),
        Ime::Enabled | Ime::Select(_) => return false,
        Ime::Preedit(text, ..) if text.is_empty() => {
            let Composition::Marked { channel, .. } = composition else {
                return false;
            };
            *composition = if target.is_some_and(|(_, current)| current == *channel) {
                Composition::Idle
            } else {
                Composition::Cancelled
            };
        }
        Ime::Preedit(text, cursor, clauses) => {
            let Some((_, channel)) = target else {
                return false;
            };
            let caret = cursor.map_or(text.len(), |(a, b)| a.min(b));
            let anchor = clauses
                .iter()
                .find(|c| c.is_target() && text.get(c.range()).is_some())
                .map_or(caret, |c| c.range().start);
            *composition = Composition::Marked {
                channel,
                text: text.clone(),
                anchor: text.floor_char_boundary(anchor),
            };
        }
        Ime::Commit(text) => {
            let previous = std::mem::take(composition);
            let Some((id, channel)) = target else {
                return false;
            };
            let redraw = match previous {
                Composition::Idle => false,
                Composition::Marked { channel: owner, .. } if owner == channel => true,
                _ => return false,
            };
            if text.is_empty() {
                return redraw;
            }
            let msg = Msg::Session(win, SessionCmd::Bytes(id, text.as_bytes().to_vec()));
            if !effects::dispatch(d, msg, tx) && !redraw {
                tx.live_only();
                hold_for_echo(tx);
            }
        }
    }
    true
}

pub(crate) fn focus(d: &mut Desktop, id: PaneId, tx: &mut Tx) -> bool {
    let win = Win::key(tx.window_key());
    if d.model.active(win) != Some(id) {
        effects::dispatch(d, Msg::Tab(win, super::tabs::TabCmd::Focus(id)), tx);
    }
    if d.model.active(win) != Some(id) {
        return false;
    }
    tx.focus(format!("pane-{id}"), false);
    true
}

pub(crate) fn drop_content(
    d: &mut Desktop,
    id: PaneId,
    content: rune::ClipboardContent,
    tx: &mut Tx,
) {
    if focus(d, id, tx) {
        effects::dispatch(d, Msg::Paste(id, content), tx);
    }
}

pub(crate) fn paste(d: &mut Desktop, content: &rune::ClipboardContent, tx: &mut Tx) {
    let ui = d.model.windows.get(&Win::key(tx.window_key()));
    if let Some(id) = ui.and_then(super::WindowUi::focused_pane)
        && tx.focused() == Some(&format!("pane-{id}"))
    {
        effects::dispatch(d, Msg::Paste(id, content.clone()), tx);
    }
}

impl S {
    pub(super) fn paste(&self, id: PaneId, content: rune::ClipboardContent, out: &mut Effects) {
        let Some(pane) = self.pane_runtime.get(&id) else {
            return;
        };
        let Some(owner) = pane.live() else { return };
        let image = content.text().is_empty() && content.image().is_some();
        if !owner.0.server.is_local() && (image || !content.files().is_empty()) {
            out.extend(self.transfer(id, owner, content));
        } else if !content.files().is_empty() {
            pane.paste_paths(id, content.files(), out);
        } else if image {
            out.push(Msg::Session(Win::Main, SessionCmd::Bytes(id, vec![0x16])).dispatch());
        } else if pane.server_input {
            send_paste(id, content.text().as_bytes(), true, out);
        } else {
            let bytes = input::paste(content.text(), pane.paste_modes());
            send_paste(id, &bytes, false, out);
        }
    }
}

impl super::PaneRuntime {
    pub(super) fn paste_paths(&self, id: PaneId, paths: &[std::path::PathBuf], out: &mut Effects) {
        if let Some(quoting) = PathQuoting::for_process(self.process.as_ref())
            && let Some(bytes) = input::quoted_paths(paths, quoting, self.paste_modes())
        {
            send_paste(id, &bytes, self.server_input, out);
        }
    }

    pub(super) fn paste_modes(&self) -> Modes {
        self.grid()
            .filter(|_| !self.server_input)
            .map_or_else(Modes::default, |g| g.modes)
    }
}

pub(super) fn send_paste(id: PaneId, mut rest: &[u8], server: bool, out: &mut Effects) {
    while !rest.is_empty() {
        let mut end = rest.len().min(MAX_INPUT);
        while end > 0 && rest.get(end).is_some_and(|b| b & 0xc0 == 0x80) {
            end -= 1;
        }
        if end > 0 && rest[end - 1..].starts_with(b"\r\n") {
            end -= 1;
        }
        let (chunk, tail) = rest.split_at(if end == 0 { MAX_INPUT } else { end });
        rest = tail;
        let cmd = if server {
            SessionCmd::Input(id, TerminalInput::Paste(chunk.to_vec()))
        } else {
            SessionCmd::Bytes(id, chunk.to_vec())
        };
        out.push(Msg::Session(Win::Main, cmd).dispatch());
    }
}

pub(crate) fn option_mode(setting: OptionAsAlt) -> rune::OptionAsAlt {
    match setting {
        OptionAsAlt::True => rune::OptionAsAlt::Both,
        OptionAsAlt::False => rune::OptionAsAlt::None,
        OptionAsAlt::Left => rune::OptionAsAlt::Left,
        OptionAsAlt::Right => rune::OptionAsAlt::Right,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn modifier(d: &mut Desktop, ev: &Event, tx: &mut Tx) -> bool {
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

fn modifiers(m: Mods, locks: rune::KeyModifierState) -> M {
    let mac = cfg!(target_os = "macos");
    let mut mods = M::default();
    mods.set(M::SHIFT, m.shift);
    mods.set(M::ALT, m.alt);
    mods.set(M::CTRL, m.ctrl || !mac && m.cmd);
    mods.set(M::SUPER, m.logo || mac && m.cmd);
    mods.set(M::CAPS_LOCK, locks.caps_lock());
    mods.set(M::NUM_LOCK, locks.num_lock());
    mods
}

fn key_event(stroke: StrokeRef<'_>, repeat: bool, option_as_alt: bool) -> Option<KeyEvent> {
    let ev = stroke.ev;
    let mods = modifiers(ev.mods, stroke.key_modifier_state);
    let mut text = String::new();
    let mut base = None;
    let mut key = match &ev.key {
        Key::Text(_) | Key::Command(_) => {
            text = rune::dom_key(&ev.key)?.into_owned();
            let mut chars = text.chars();
            base = stroke.key_base.or_else(|| {
                chars
                    .next()
                    .filter(|_| chars.next().is_none())
                    .map(|c| c.to_ascii_lowercase())
            });
            if let Some(ch) = base
                && (mods.contains(M::CTRL) || ev.mods.alt && option_as_alt)
            {
                if !ev.mods.shift {
                    text = ch.to_string();
                } else if ch.is_alphabetic() {
                    text = ch.to_uppercase().collect();
                }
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
    if let Some(code) = stroke.physical_key {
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
        action: if repeat {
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
        mut event: KeyEvent,
        code: Option<PhysicalKeyCode>,
        up: bool,
    ) -> Option<TerminalInput> {
        let held = self.0.iter().position(|(id, key)| match (code, id) {
            (Some(code), Some(id)) => code == *id,
            _ => key.key == event.key,
        });
        if up {
            let mut key = self.0.swap_remove(held?).1;
            key.action = KeyAction::Release;
            key.modifiers = event.modifiers;
            return Some(TerminalInput::Key(key));
        }
        if held.is_some() {
            event.action = KeyAction::Repeat;
        }
        let input = TerminalInput::Key(event.clone());
        input.validate().ok()?;
        if let Some(index) = held {
            self.0[index].1 = event;
        } else if self.0.len() < 64 {
            self.0.push((code, event));
        }
        Some(input)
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
        let key = key_event(StrokeRef::from_tx(ev, tx), tx.key_repeat(), alt)?;
        if pane.server_input {
            let input = pane.keyboard.update(key, tx.physical_key(), up)?;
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

    pub(super) fn focus_input(&mut self, win: Win, id: PaneId, active: bool, out: &mut Effects) {
        let Some(pane) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let report = pane.modes.is_some_and(|m| m.focus_events);
        if !active {
            if pane.link.take().is_some() {
                out.push(super::Effect::Rows(
                    id,
                    super::messages::Damage::Rows(vec![]),
                ));
            }
            pane.stop_drag();
            let release = pane.mouse.release();
            for (_, mut key) in std::mem::take(&mut pane.keyboard.0) {
                key.action = KeyAction::Release;
                self.session_command(win, SessionCmd::Input(id, TerminalInput::Key(key)), out);
            }
            if let Some(event) = release {
                self.write(id, |c, _| Some(Work::Mouse(c, event)), out);
            }
        }
        self.write(
            id,
            |c, server| {
                if server {
                    Some(Work::TerminalInput(c, TerminalInput::Focus(active)))
                } else {
                    let bytes = if active { b"\x1b[I" } else { b"\x1b[O" };
                    report.then(|| Work::Input(c, bytes.to_vec()))
                }
            },
            out,
        );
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
    fn option_text_and_meta_use_different_bytes_and_consumed_modifiers() {
        for (base, composed, meta, shift) in [
            ('b', "∫", "\x1bb", false),
            ('b', "ı", "\x1bB", true),
            ('.', "≥", "\x1b.", false),
            ('~', "˘", "\x1b~", false),
        ] {
            let mods = Mods { shift, ..Mods::ALT };
            let ev = Event {
                key: Key::Text(composed.into()),
                mods,
            };
            let mut stroke = StrokeRef::from_event(&ev);
            stroke.key_base = Some(base);
            for (alt, expected) in [(true, meta), (false, composed)] {
                let bytes = key_event(stroke, false, alt).and_then(|k| {
                    assert_eq!(k.consumed_modifiers.contains(M::ALT), !alt);
                    encode(&ev.key, k, Modes::default())
                });
                assert_eq!(bytes.as_deref(), Some(expected.as_bytes()));
            }
        }
    }

    #[test]
    fn legacy_control_and_navigation_keys_follow_cursor_mode_and_modifiers() {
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
                let result = key_event(StrokeRef::from_event(&ev), false, alt)
                    .and_then(|k| encode(&ev.key, k, modes));
                assert_eq!(result.as_deref(), Some(bytes.as_bytes()), "{ev:?}");
            }
        }
        let ev = Event {
            key: Key::Command('c'),
            mods: Mods::LOGO,
        };
        assert!(
            key_event(StrokeRef::from_event(&ev), false, true)
                .and_then(|k| encode(&ev.key, k, Modes::default()))
                .is_none()
        );
    }
}
