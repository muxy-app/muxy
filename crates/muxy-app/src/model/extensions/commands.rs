use std::sync::LazyLock;

use muxy_app_core::extensions::Action;
use muxy_app_core::settings::KeyChord;
use muxy_core::capability::Feature;
use muxy_core::shortcuts::ShortcutSettings;
use muxy_ui::command_palette::{Command, Registry};
use muxy_ui::runtime::{self, Context};
use muxy_ui::shortcuts::{self, Binding};

use super::AppModel;
use crate::l10n::{tr, tr_key};
use crate::views::command_palette::Handler;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExtensionShortcut {
    pub(crate) id: String,
    pub(crate) extension: String,
    pub(crate) title: String,
    pub(crate) chord: Option<KeyChord>,
}

#[doc = " Runs an extension command, or fires `command.<id>` for a runtime shortcut."]
#[derive(Clone, PartialEq, muxy_ui::Action)]
#[action(namespace = muxy, no_json)]
pub(crate) struct RunCommand {
    pub owner: String,
    pub command: String,
}

impl RunCommand {
    pub(crate) fn key(
        owner: &str,
        command: &str,
        cx: &runtime::App,
    ) -> Option<runtime::SharedString> {
        shortcuts::key_for(
            &Self {
                owner: owner.into(),
                command: command.into(),
            },
            cx,
        )
    }
}

impl AppModel {
    pub(super) fn extension_bindings(&self) -> Vec<(RunCommand, KeyChord)> {
        let mut used: std::collections::HashSet<String> = muxy_core::shortcuts::ALL
            .iter()
            .flat_map(|shortcut| {
                shortcut
                    .contexts
                    .iter()
                    .flat_map(|context| self.settings.keymap.keys(shortcut.id, *context))
            })
            .collect();
        used.extend(
            self.custom_bindings()
                .map(|(_, chord)| chord.as_str().to_owned()),
        );
        let mut bindings = Vec::new();
        for extension in self.extensions.registry.active() {
            for command in &extension.manifest.commands {
                let id = format!("extension.{}.{}", extension.name, command.id);
                if self.settings.keymap.unassigned(&id) {
                    continue;
                }
                let key = self.settings.keymap.binding(&id).cloned().or_else(|| {
                    command
                        .default_shortcut
                        .as_deref()
                        .and_then(super::surfaces::parse_combo)
                        .map(|(chord, _)| chord)
                });
                if let Some(key) = key
                    && used.insert(key.as_str().to_owned())
                {
                    bindings.push((
                        RunCommand {
                            owner: extension.name.clone(),
                            command: command.id.clone(),
                        },
                        key,
                    ));
                }
            }
        }
        for (owner, id, chord) in self.runtime_bindings() {
            if used.insert(chord.as_str().to_owned()) {
                bindings.push((
                    RunCommand {
                        owner: owner.into(),
                        command: id.into(),
                    },
                    chord.clone(),
                ));
            }
        }
        bindings
    }

    pub(crate) fn extension_shortcuts(&self) -> Vec<ExtensionShortcut> {
        let bindings = self.extension_bindings();
        self.extensions
            .registry
            .active()
            .flat_map(|extension| {
                extension
                    .manifest
                    .commands
                    .iter()
                    .filter(|command| command.default_shortcut.is_some())
                    .map(|command| ExtensionShortcut {
                        id: format!("extension.{}.{}", extension.name, command.id),
                        extension: extension.name.clone(),
                        title: command.title.clone(),
                        chord: bindings
                            .iter()
                            .find(|(binding, _)| {
                                binding.owner == extension.name && binding.command == command.id
                            })
                            .map(|(_, chord)| chord.clone()),
                    })
            })
            .collect()
    }

    pub(in crate::model) fn extension_shortcut_conflict(
        &self,
        id: &str,
        chord: &KeyChord,
    ) -> Option<String> {
        if let Some(shortcut) = muxy_core::shortcuts::ALL.iter().find(|shortcut| {
            shortcut.contexts.iter().any(|context| {
                self.settings
                    .keymap
                    .keys(shortcut.id, *context)
                    .iter()
                    .any(|key| key == chord.as_str())
            })
        }) {
            return Some(
                tr!(
                    "%@ is also bound to %@",
                    chord.to_string(),
                    shortcut.id.replace(['_', '.'], " ")
                )
                .into(),
            );
        }
        let (taken, _) = self
            .extension_bindings()
            .into_iter()
            .find(|(command, key)| {
                key == chord && format!("extension.{}.{}", command.owner, command.command) != id
            })?;
        let title = self
            .extensions
            .registry
            .enabled(&taken.owner)
            .and_then(|extension| extension.manifest.command(&taken.command))
            .map_or(taken.command.as_str(), |command| command.title.as_str());
        Some(
            tr!(
                "%@ is also bound to %@: %@",
                chord.to_string(),
                &taken.owner,
                title
            )
            .into(),
        )
    }

    pub(in crate::model) fn bind_extension_keys(&self, cx: &mut Context<Self>) {
        static CUSTOM_COMMAND_CONTEXT: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} && !{} && !{} && !{} && !CommandPalette",
                crate::shortcuts::WORKSPACE,
                muxy_ui::text_input::DEFAULT_CONTEXT,
                muxy_ui::menu::KEY_CONTEXT,
                muxy_ui::picker::KEY_CONTEXT,
            )
        });

        cx.clear_key_bindings();
        crate::views::workspace::bind_keys(&self.settings.keymap, cx);
        let extensions = self.extension_bindings().into_iter().map(|(command, key)| {
            Binding::new(key.as_str(), &command, Some(crate::shortcuts::WORKSPACE))
        });
        let custom = self.custom_bindings().map(|(command, key)| {
            Binding::new(
                key.as_str(),
                &command,
                Some(CUSTOM_COMMAND_CONTEXT.as_str()),
            )
        });
        shortcuts::register(extensions.chain(custom), cx);
    }

    pub(in crate::model) fn extension_keystrokes(&self) -> Vec<runtime::Keystroke> {
        self.extension_bindings()
            .iter()
            .filter_map(|(_, key)| runtime::Keystroke::parse_with_os(key.as_str(), crate::OS).ok())
            .collect()
    }

    pub(crate) fn register_extension_commands(&self, registry: &mut Registry<Handler>) {
        let bindings = self.extension_bindings();
        for extension in self.extensions.registry.active() {
            for command in &extension.manifest.commands {
                if matches!(command.action, Action::OpenPopover { .. })
                    || !action_features(&command.action)
                        .iter()
                        .any(|feature| self.capabilities.has_backend(*feature))
                {
                    continue;
                }
                let owner = extension.name.clone();
                let id = command.id.clone();
                let handler: Handler = std::rc::Rc::new(move |model, window, cx| {
                    model.run_extension_command(&owner, &id, window, cx);
                });
                let mut item = Command::new(
                    format!("extension.{}.{}", extension.name, command.id),
                    command.title.clone(),
                    handler,
                )
                .keywords(format!(
                    "{} {}",
                    extension.name,
                    command.subtitle.as_deref().unwrap_or("")
                ));
                if let Some((_, key)) = bindings.iter().find(|(binding, _)| {
                    binding.owner == extension.name && binding.command == command.id
                }) {
                    item = item.shortcut(key.to_string());
                }
                registry.register(item);
            }
        }
        let manage: Handler = std::rc::Rc::new(|model, window, cx| {
            model.show_extensions_settings(window, cx);
        });
        registry.register(
            Command::new("extensions.manage", tr!("Manage Extensions"), manage)
                .keywords(tr_key!("Manage Extensions")),
        );
    }
}

fn action_features(action: &Action) -> &'static [Feature] {
    match action {
        Action::Event => &[Feature::ExtensionScripts, Feature::ExtensionWebviews],
        Action::RunScript { .. } => &[Feature::ExtensionScripts],
        Action::OpenTab { .. }
        | Action::TogglePanel { .. }
        | Action::OpenPopover { .. }
        | Action::OpenModal { .. } => &[Feature::ExtensionWebviews],
    }
}

impl AppModel {
    pub(super) fn extension_action_reason(
        &self,
        action: &Action,
    ) -> Option<std::borrow::Cow<'static, str>> {
        let features = action_features(action);
        if features.iter().any(|feature| self.supports(*feature)) {
            return None;
        }
        features
            .first()
            .and_then(|feature| self.capabilities.reason(*feature))
    }
}
