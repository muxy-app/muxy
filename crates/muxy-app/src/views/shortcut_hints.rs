use std::time::Duration;

use muxy_app_core::settings::Keymap;
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::runtime::{self, Context, Modifiers, Task};

use crate::model::AppModel;

const REVEAL_DELAY: Duration = Duration::from_millis(500);
const HELD_CHECK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct ShortcutHints {
    modifiers: Modifiers,
    visible: bool,
    task: Option<Task<()>>,
    #[cfg(test)]
    pub(crate) held: Modifiers,
}

impl ShortcutHints {
    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn show(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
        self.visible = true;
    }

    pub(crate) fn label(&self, id: ShortcutId, keymap: &Keymap) -> Option<String> {
        if !self.visible {
            return None;
        }
        let chord = keymap.chord(id)?;
        let key = runtime::Keystroke::parse_with_os(chord.as_str(), crate::OS).ok()?;
        if self.modifiers == Modifiers::default() || key.modifiers != self.modifiers {
            return None;
        }
        Some(key_glyph(&key.key))
    }
}

pub(crate) fn caps(chord: &str) -> Vec<String> {
    let Ok(key) = runtime::Keystroke::parse_with_os(chord, crate::OS) else {
        return vec![chord.to_owned()];
    };
    let modifiers = key.modifiers;
    let names = if cfg!(target_os = "macos") {
        ["fn", "⌃", "⌥", "⇧", "⌘"]
    } else {
        ["Fn", "Ctrl", "Alt", "Shift", "Super"]
    };
    let held = [
        modifiers.function,
        modifiers.control,
        modifiers.alt,
        modifiers.shift,
        modifiers.platform,
    ];
    names
        .into_iter()
        .zip(held)
        .filter(|(_, held)| *held)
        .map(|(name, _)| name.to_owned())
        .chain([key_glyph(&key.key)])
        .collect()
}

pub(crate) fn key_glyph(key: &str) -> String {
    match key {
        "enter" => "↩".into(),
        "escape" => "⎋".into(),
        "tab" => "⇥".into(),
        "space" => "␣".into(),
        "backspace" => "⌫".into(),
        "delete" => "⌦".into(),
        "insert" => "Ins".into(),
        "home" => "↖".into(),
        "end" => "↘".into(),
        "pageup" => "⇞".into(),
        "pagedown" => "⇟".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        key => key.to_uppercase(),
    }
}

impl AppModel {
    pub(crate) fn tooltip(
        &self,
        name: impl Into<runtime::SharedString>,
        id: ShortcutId,
    ) -> runtime::SharedString {
        let name = name.into();
        match self.shortcut_label(id) {
            Some(key) => muxy_ui::shortcuts::with_key(&name, &key),
            None => name,
        }
    }

    pub(crate) fn shortcut_label(&self, id: ShortcutId) -> Option<runtime::SharedString> {
        let chord = self.settings.keymap.chord(id)?;
        Some(super::command_palette::chord_label(chord.as_str()).into())
    }

    pub(crate) fn update_shortcut_hints(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        let hints = &mut self.shortcut_hints;
        if hints.modifiers == modifiers {
            return;
        }
        hints.modifiers = modifiers;
        if modifiers == Modifiers::default() {
            hints.task = None;
            hints.visible = false;
        } else if hints.task.is_none() {
            hints.task = Some(cx.spawn(async move |this, cx| {
                let mut wait = REVEAL_DELAY;
                loop {
                    cx.background_executor().timer(wait).await;
                    let held = this.update(cx, Self::recheck_shortcut_hints);
                    if !matches!(held, Ok(true)) {
                        break;
                    }
                    wait = HELD_CHECK_INTERVAL;
                }
            }));
        }
        cx.notify();
    }

    fn recheck_shortcut_hints(&mut self, cx: &mut Context<Self>) -> bool {
        #[cfg(test)]
        let held = self.shortcut_hints.held;
        #[cfg(all(target_os = "macos", not(test)))]
        let held = muxy_ui::keyboard::held_modifiers();
        #[cfg(not(any(target_os = "macos", test)))]
        let held = self.shortcut_hints.modifiers;
        self.update_shortcut_hints(held, cx);
        let hints = &mut self.shortcut_hints;
        let tracking = hints.task.is_some();
        if tracking && !hints.visible {
            hints.visible = true;
            cx.notify();
        }
        tracking
    }
}
