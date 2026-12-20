use gpui::{Action, App, KeyBinding, SharedString};
use muxy_core::shortcuts::{ShortcutId, ShortcutSettings};

pub struct Registry<'a> {
    cx: &'a App,
    settings: &'a dyn ShortcutSettings,
    bindings: Vec<KeyBinding>,
}

impl std::fmt::Debug for Registry<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("bindings", &self.bindings)
            .finish_non_exhaustive()
    }
}

impl<'a> Registry<'a> {
    pub fn new(settings: &'a dyn ShortcutSettings, cx: &'a App) -> Self {
        Self {
            cx,
            settings,
            bindings: Vec::new(),
        }
    }

    pub fn register(&mut self, id: ShortcutId, action: &(impl Action + Clone)) {
        let shortcut = id.definition();
        for context in shortcut.contexts {
            for key in self.settings.keys(shortcut.id, *context) {
                self.register_dynamic(&key, action.clone(), *context);
            }
        }
    }

    pub fn register_dynamic(&mut self, key: &str, action: impl Action, context: Option<&str>) {
        use std::io::Write;

        let binding = context
            .map(gpui::KeyBindingContextPredicate::parse)
            .transpose()
            .and_then(|predicate| {
                KeyBinding::load(
                    key,
                    Box::new(action),
                    predicate.map(Into::into),
                    false,
                    None,
                    self.cx,
                )
                .map_err(Into::into)
            });
        match binding {
            Ok(binding) => self.bindings.push(binding),
            Err(error) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "{}: could not bind {key:?} in {context:?}: {error}",
                    crate::identity::current().log_prefix
                );
            }
        }
    }

    pub fn into_bindings(self) -> Vec<KeyBinding> {
        self.bindings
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
        .map(|key| key.display(cx.platform_info().os).to_string())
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

#[cfg(test)]
#[gpui::test]
fn built_in_shortcuts_load(cx: &mut gpui::TestAppContext) {
    use muxy_core::shortcuts::{ALL, Defaults};

    cx.update(|cx| {
        for shortcut in ALL {
            assert!(
                shortcut.keys.len() <= shortcut.key_contexts.len(),
                "{}",
                shortcut.id
            );
            let mut registry = Registry::new(&Defaults, cx);
            for &context in shortcut.contexts {
                for key in Defaults.keys(shortcut.id, context) {
                    registry.register_dynamic(&key, gpui::NoAction, context);
                }
            }
            let mut loaded = registry.into_bindings();
            for (&key, &contexts) in shortcut.keys.iter().zip(shortcut.key_contexts) {
                assert!(!contexts.is_empty(), "{} {key}", shortcut.id);
                for &context in contexts {
                    let expected = KeyBinding::new(key, gpui::NoAction, context);
                    let Some(index) = loaded.iter().position(|actual| {
                        actual.keystrokes() == expected.keystrokes()
                            && actual.predicate() == expected.predicate()
                    }) else {
                        panic!("missing binding for {} {key} {context:?}", shortcut.id);
                    };
                    loaded.swap_remove(index);
                }
            }
            assert!(loaded.is_empty(), "{}", shortcut.id);
        }
    });
}
