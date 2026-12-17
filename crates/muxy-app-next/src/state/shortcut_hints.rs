use super::{Effect, Effects, Msg, S, TimerKey};
use crate::desktop::{Desktop, dispatch};
use muxy_core::shortcuts::ShortcutId;
use rune::{Mods, Tx};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Hints {
    held: Mods,
    pub visible: bool,
}

pub(crate) fn modifiers(d: &mut Desktop, held: Mods, tx: &mut Tx) {
    let was_visible = d.model.hints.visible;
    dispatch(d, Msg::Modifiers(held), tx);
    if !was_visible {
        tx.live_only();
    }
}

impl S {
    pub(super) fn modifiers(&mut self, held: Mods, out: &mut Effects) {
        let old = std::mem::replace(&mut self.hints.held, held);
        if old == held {
            return;
        }
        if held == Mods::NONE {
            self.hints.visible = false;
            out.push(Effect::Timer(TimerKey::Hints, None));
        } else if old == Mods::NONE {
            out.push(Effect::Timer(
                TimerKey::Hints,
                Some(Duration::from_millis(500)),
            ));
        }
    }

    pub(super) fn reveal_hints(&mut self, out: &mut Effects) {
        let before = self.hints.visible.then_some(self.hints.held);
        #[cfg(all(target_os = "macos", not(test)))]
        if !rune::is_headless() {
            self.modifiers(muxy_ui_next::held_modifiers(), out);
            if self.hints.held != Mods::NONE {
                out.push(Effect::Timer(
                    TimerKey::Hints,
                    Some(Duration::from_millis(100)),
                ));
            }
        }
        self.hints.visible = self.hints.held != Mods::NONE;
        if before != self.hints.visible.then_some(self.hints.held) {
            out.push(Effect::RedrawShared);
        }
    }

    pub(crate) fn numbered_hint<T: Eq + Copy>(
        &self,
        ids: Option<&[T]>,
        id: T,
        keys: &[ShortcutId],
    ) -> Option<String> {
        let i = ids?.iter().take(keys.len()).position(|v| *v == id)?;
        self.hint(keys[i])
    }

    pub(crate) fn hint(&self, id: ShortcutId) -> Option<String> {
        let key = self.settings.keymap.chord(id)?;
        let chord = crate::commands::keymap::menu_shortcut(key.as_str())?;
        if !self.hints.visible || chord.modifiers() != self.hints.held {
            return None;
        }
        chord.menu_keycaps().pop()
    }
}
