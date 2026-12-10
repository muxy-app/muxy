use std::collections::BTreeSet;

use gpui::{Action, App, KeyBinding, SharedString};
use muxy_core::shortcuts::{ShortcutId, ShortcutSettings};

gpui::actions!(shortcuts, [CancelSequence]);

pub fn install(cx: &mut App) {
    cx.on_action(|_: &CancelSequence, _| {});
}

pub struct Registry<'a> {
    settings: &'a dyn ShortcutSettings,
    bindings: Vec<KeyBinding>,
    prefixes: BTreeSet<(String, Option<String>)>,
}

impl std::fmt::Debug for Registry<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("bindings", &self.bindings)
            .finish_non_exhaustive()
    }
}

impl<'a> Registry<'a> {
    pub fn new(settings: &'a dyn ShortcutSettings) -> Self {
        Self {
            settings,
            bindings: Vec::new(),
            prefixes: BTreeSet::new(),
        }
    }

    pub fn register(&mut self, id: ShortcutId, action: &(impl Action + Clone)) {
        let shortcut = id.definition();
        for context in shortcut.contexts {
            for key in self.settings.keys(shortcut.id, *context) {
                self.note_prefixes(&key, *context);
                self.bindings
                    .push(KeyBinding::new(&key, action.clone(), *context));
            }
        }
    }

    pub fn register_dynamic(&mut self, key: &str, action: impl Action, context: Option<&str>) {
        self.note_prefixes(key, context);
        self.bindings.push(KeyBinding::new(key, action, context));
    }

    fn note_prefixes(&mut self, key: &str, context: Option<&str>) {
        let steps: Vec<&str> = key.split(' ').collect();
        for end in 1..steps.len() {
            self.prefixes
                .insert((steps[..end].join(" "), context.map(str::to_owned)));
        }
    }

    pub fn into_bindings(self) -> Vec<KeyBinding> {
        let mut bindings: Vec<KeyBinding> = self
            .prefixes
            .iter()
            .map(|(prefix, context)| {
                KeyBinding::new(
                    &format!("{prefix} escape"),
                    CancelSequence,
                    context.as_deref(),
                )
            })
            .collect();
        bindings.extend(self.bindings);
        bindings
    }
}

pub fn with_key(name: &str, key: &str) -> SharedString {
    format!("{name} ({key})").into()
}

pub fn key_for(action: &dyn Action, cx: &App) -> Option<SharedString> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let binding = keymap.bindings_for_action(action).next()?;
    let keys: Vec<_> = binding
        .keystrokes()
        .iter()
        .map(ToString::to_string)
        .collect();
    Some(keys.join(" ").into())
}

pub fn tooltip_text(name: impl Into<SharedString>, action: &dyn Action, cx: &App) -> SharedString {
    let name = name.into();
    match key_for(action, cx) {
        Some(key) => with_key(&name, &key),
        None => name,
    }
}
