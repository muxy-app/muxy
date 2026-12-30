use muxy_app_core::settings::{KeyChord, Keymap};
use muxy_ui::runtime::{AnyWindowHandle, Context};

use super::AppModel;
use super::preferences::Change;
use crate::l10n::tr;
use crate::views::command_palette::chord_label;
use crate::views::workspace::commands::shortcut_title;

impl AppModel {
    pub(super) fn validate_shortcut(&self, id: &str, chord: &KeyChord) -> Result<(), String> {
        self.validate_reserved_shortcut(id, chord)?;
        let holders = self.shortcut_holders(id, chord);
        if holders.is_empty() {
            return Ok(());
        }
        Err(tr!(
            "%@ is already used by %@.",
            chord_label(chord.as_str()),
            self.shortcut_names(&holders)
        )
        .to_string())
    }

    pub(crate) fn ask_to_replace_shortcut(
        &mut self,
        change: &Change,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((id, chord, name)) = self.requested_shortcut(change) else {
            return false;
        };
        let holders = self.shortcut_holders(&id, &chord);
        if holders.is_empty() || self.replaced_keymap(&id, &chord).is_err() {
            return false;
        }
        let message = tr!(
            "%@ is used by %@. Replace it to use it for “%@” instead?",
            chord_label(chord.as_str()),
            self.shortcut_names(&holders),
            name
        )
        .to_string();
        let window = self.shortcut_window(change);
        let command = matches!(change, Change::Command(..));
        let replacement = Change::Replace(Box::new(match change {
            Change::Binding(..) => Change::Binding(id, Some(chord)),
            change => change.clone(),
        }));
        self.ask_dialog(
            window,
            async move |parent, cx| {
                crate::views::confirm::prompt_replace_shortcut(parent, &message, cx).await
            },
            move |model, answer, cx| match answer {
                Ok(true) if command => model.save_command_form(replacement, cx),
                Ok(true) => model.change_preference(replacement, cx),
                Ok(false) => {}
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
        true
    }

    pub(super) fn keymap_replacing(&self, change: &Change) -> Result<Keymap, String> {
        match change {
            Change::Binding(id, Some(chord)) => self.replaced_keymap(id, chord),
            Change::Command(command, Some(chord)) => {
                self.replaced_keymap(&command.shortcut_id(), chord)
            }
            _ => Ok(self.settings.keymap.clone()),
        }
    }

    pub(crate) fn validate_reserved_shortcut(
        &self,
        id: &str,
        chord: &KeyChord,
    ) -> Result<(), String> {
        self.validate_quick_conflict(chord)?;
        if id.starts_with("command.") && self.terminal.keybindings.bindings.contains_key(chord) {
            return Err(tr!(
                "%@ is a terminal key binding. Remove it in Settings → Terminal or choose another shortcut.",
                chord_label(chord.as_str())
            )
            .to_string());
        }
        Ok(())
    }

    fn replaced_keymap(&self, id: &str, chord: &KeyChord) -> Result<Keymap, String> {
        self.validate_reserved_shortcut(id, chord)?;
        let extensions: Vec<_> = self
            .shortcut_holders(id, chord)
            .into_iter()
            .filter(|holder| self.extension_command_title(holder).is_some())
            .collect();
        self.settings
            .keymap
            .with_replaced(id, chord, &extensions)
            .map_err(|error| error.to_string())
    }

    fn requested_shortcut(&self, change: &Change) -> Option<(String, KeyChord, String)> {
        let (id, chord, name) = match change {
            Change::Binding(id, Some(chord)) => (id.clone(), chord.clone(), self.shortcut_name(id)),
            Change::Binding(id, None) => {
                let default = match Keymap::default().binding(id) {
                    Some(default) => {
                        let free = self.settings.keymap.with_binding(id, None).is_ok()
                            && self
                                .extension_bindings()
                                .iter()
                                .all(|(_, key)| key != default);
                        if free {
                            return None;
                        }
                        default.clone()
                    }
                    None => self.extension_default_shortcut(id)?,
                };
                (id.clone(), default, self.shortcut_name(id))
            }
            Change::Command(command, Some(chord)) => {
                command.validate().ok()?;
                (command.shortcut_id(), chord.clone(), command.name.clone())
            }
            _ => return None,
        };
        (self.settings.keymap.binding(&id) != Some(&chord)).then_some((id, chord, name))
    }

    fn shortcut_holders(&self, id: &str, chord: &KeyChord) -> Vec<String> {
        let mut holders = self.settings.keymap.holders(id, chord);
        for (command, key) in self.extension_bindings() {
            let holder = format!("extension.{}.{}", command.owner, command.command);
            if key == *chord && holder != id && !holders.contains(&holder) {
                holders.push(holder);
            }
        }
        holders
    }

    fn shortcut_names(&self, ids: &[String]) -> String {
        let mut names: Vec<String> = Vec::new();
        for id in ids {
            let name = format!("“{}”", self.shortcut_name(id));
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.join(", ")
    }

    pub(super) fn shortcut_name(&self, id: &str) -> String {
        if let Some(title) = shortcut_title(id) {
            return title.to_string();
        }
        self.settings
            .commands
            .iter()
            .find(|command| command.shortcut_id() == id)
            .map(|command| command.name.clone())
            .or_else(|| self.extension_command_title(id))
            .unwrap_or_else(|| id.trim_start_matches("extension.").to_owned())
    }

    fn extension_command_title(&self, id: &str) -> Option<String> {
        self.extensions.registry.active().find_map(|extension| {
            extension
                .manifest
                .commands
                .iter()
                .find(|command| format!("extension.{}.{}", extension.name, command.id) == id)
                .map(|command| command.title.clone())
        })
    }

    fn shortcut_window(&self, change: &Change) -> AnyWindowHandle {
        match (change, self.state.settings_tab()) {
            (Change::Binding(..), Some((_, tab))) => self.window_for_tab(tab),
            _ => self.window,
        }
    }
}
