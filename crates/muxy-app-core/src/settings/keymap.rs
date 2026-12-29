use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::settings::{Error, KeyChord, Result};
use muxy_core::shortcuts::{self, Shortcut, ShortcutId, ShortcutSettings};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(into = "BTreeMap<String, KeyChord>")]
pub struct Keymap(BTreeMap<String, KeyChord>, BTreeMap<String, String>);

impl Default for Keymap {
    fn default() -> Self {
        Self(
            shortcuts::ALL
                .iter()
                .filter_map(|shortcut| {
                    shortcut
                        .keys
                        .first()
                        .map(|key| (shortcut.id.to_owned(), KeyChord::default_binding(key)))
                })
                .collect(),
            BTreeMap::new(),
        )
    }
}

impl Keymap {
    pub const ACTIONS: [ShortcutId; 84] = [
        ShortcutId::OpenSettings,
        ShortcutId::NewHomeTab,
        ShortcutId::NewTabInProject,
        ShortcutId::NewWorktree,
        ShortcutId::SwitchWorktree,
        ShortcutId::ToggleSidebar,
        ShortcutId::FilterSidebar,
        ShortcutId::ToggleAgentsPanel,
        ShortcutId::ToggleAgentSessions,
        ShortcutId::ToggleFloatingTerminals,
        ShortcutId::ToggleFullScreen,
        ShortcutId::ToggleThemePicker,
        ShortcutId::ToggleCommandPalette,
        ShortcutId::NavigateBack,
        ShortcutId::NavigateForward,
        ShortcutId::Quit,
        ShortcutId::HideApp,
        ShortcutId::HideOthers,
        ShortcutId::Minimize,
        ShortcutId::NewTab,
        ShortcutId::ExistingTerminals,
        ShortcutId::DetachTerminal,
        ShortcutId::CloseTab,
        ShortcutId::SplitRight,
        ShortcutId::SplitDown,
        ShortcutId::FocusPaneLeft,
        ShortcutId::FocusPaneRight,
        ShortcutId::FocusPaneUp,
        ShortcutId::FocusPaneDown,
        ShortcutId::ToggleZoomPane,
        ShortcutId::EqualizeSplits,
        ShortcutId::ClosePane,
        ShortcutId::NextTab,
        ShortcutId::PreviousTab,
        ShortcutId::PreviousProject,
        ShortcutId::NextProject,
        ShortcutId::AddProject,
        ShortcutId::SelectTab1,
        ShortcutId::SelectTab2,
        ShortcutId::SelectTab3,
        ShortcutId::SelectTab4,
        ShortcutId::SelectTab5,
        ShortcutId::SelectTab6,
        ShortcutId::SelectTab7,
        ShortcutId::SelectTab8,
        ShortcutId::SelectTab9,
        ShortcutId::SelectProject1,
        ShortcutId::SelectProject2,
        ShortcutId::SelectProject3,
        ShortcutId::SelectProject4,
        ShortcutId::SelectProject5,
        ShortcutId::SelectProject6,
        ShortcutId::SelectProject7,
        ShortcutId::SelectProject8,
        ShortcutId::SelectProject9,
        ShortcutId::Copy,
        ShortcutId::Paste,
        ShortcutId::Find,
        ShortcutId::FindNext,
        ShortcutId::FindPrevious,
        ShortcutId::InsertPath,
        ShortcutId::ScrollToBottom,
        ShortcutId::PreviousPrompt,
        ShortcutId::NextPrompt,
        ShortcutId::SelectCommandOutput,
        ShortcutId::IncreaseFontSize,
        ShortcutId::DecreaseFontSize,
        ShortcutId::NewBrowserTab,
        ShortcutId::SwitchProject,
        ShortcutId::RenameTab,
        ShortcutId::MoveTabLeft,
        ShortcutId::MoveTabRight,
        ShortcutId::ResizePaneLeft,
        ShortcutId::ResizePaneRight,
        ShortcutId::ResizePaneUp,
        ShortcutId::ResizePaneDown,
        ShortcutId::FloatPane,
        ShortcutId::DockFloatingTerminal,
        ShortcutId::ShowFloatingTerminalInAllProjects,
        ShortcutId::ShowFloatingTerminalInItsProject,
        ShortcutId::MoveTabToMainWindow,
        ShortcutId::ApplyLayout,
        ShortcutId::OpenProjectInDefaultApp,
        ShortcutId::DismissNotice,
    ];

    pub fn chord(&self, action: ShortcutId) -> Option<&KeyChord> {
        self.0.get(action.name())
    }

    pub fn action(&self, chord: &KeyChord) -> Option<ShortcutId> {
        Self::ACTIONS
            .into_iter()
            .find(|action| self.chord(*action) == Some(chord))
    }

    pub fn binding(&self, id: &str) -> Option<&KeyChord> {
        self.0.get(id)
    }

    pub fn unassigned(&self, id: &str) -> bool {
        self.1.get(id).is_some_and(String::is_empty)
    }

    pub fn changed(&self, id: &str) -> bool {
        self.1.contains_key(id)
            || self.binding(id)
                != shortcuts::find(id)
                    .and_then(|shortcut| shortcut.keys.first())
                    .map(|key| KeyChord::default_binding(key))
                    .as_ref()
    }

    pub fn holders(&self, id: &str, chord: &KeyChord) -> Vec<String> {
        let shared = |context| {
            shortcuts::find(id).is_none_or(|own| {
                own.contexts
                    .iter()
                    .any(|own| context_overlap(*own, context))
            })
        };
        let builtins = shortcuts::ALL
            .iter()
            .filter(|other| {
                other.contexts.iter().any(|context| {
                    shared(*context)
                        && self
                            .keys(other.id, *context)
                            .iter()
                            .any(|key| key == chord.as_str())
                })
            })
            .map(|other| other.id);
        let named = self
            .0
            .iter()
            .filter(|(other, bound)| {
                *bound == chord && (command_action(other) || extension_action(other))
            })
            .map(|(other, _)| other.as_str());
        builtins
            .chain(named)
            .filter(|other| *other != id)
            .map(str::to_owned)
            .collect()
    }

    pub fn with_replaced(&self, id: &str, chord: &KeyChord, others: &[String]) -> Result<Self> {
        let holders = self.holders(id, chord);
        let needed_elsewhere = |holder: &String| {
            shortcuts::find(holder).is_some_and(|shortcut| {
                !shortcut
                    .contexts
                    .iter()
                    .any(|context| context_overlap(Some("WorkspaceTabs"), *context))
            })
        };
        if shortcuts::find(id).is_none() && holders.iter().any(needed_elsewhere) {
            return Err(Error::new(
                "keymap",
                "the keys are needed outside the workspace",
            ));
        }
        let mut overrides = self.1.clone();
        for other in holders.iter().chain(others) {
            let spare = shortcuts::find(other).and_then(|shortcut| {
                shortcut
                    .contexts
                    .iter()
                    .flat_map(|context| self.keys(other, *context))
                    .find(|key| key != chord.as_str())
            });
            let yields = !overrides.contains_key(other)
                && YIELDING.iter().any(|action| action.name() == other);
            if command_action(other) {
                overrides.remove(other);
            } else if extension_action(other)
                || self.binding(other) == Some(chord) && (spare.is_some() || !yields)
            {
                overrides.insert(other.clone(), spare.unwrap_or_default());
            }
        }
        overrides.insert(id.into(), chord.to_string());
        Self::from_overrides(overrides)
    }

    pub fn with_unassigned(&self, id: &str) -> Result<Self> {
        if shortcuts::find(id).is_none() && !extension_action(id) {
            return Err(Error::new("keymap", "unknown action"));
        }
        let mut overrides = self.1.clone();
        overrides.insert(id.into(), String::new());
        Self::from_overrides(overrides)
    }

    pub fn with_binding(&self, id: &str, chord: Option<KeyChord>) -> Result<Self> {
        if shortcuts::find(id).is_none() && !extension_action(id) && !command_action(id) {
            return Err(Error::new("keymap", "unknown action"));
        }
        if command_action(id)
            && let Some(chord) = &chord
            && let Some(other) = self.builtin_keys().get(chord.as_str())
        {
            return Err(Error::new(
                format!("keymap.{id}"),
                format!("{chord} is also bound to keymap.{other}"),
            ));
        }
        let reset = chord.is_none();
        let mut overrides = self.1.clone();
        if let Some(chord) = chord {
            overrides.insert(id.into(), chord.to_string());
        } else {
            overrides.remove(id);
            if let Some(other) = self.swapped_with(id) {
                overrides.remove(&other);
            }
        }
        let resolved = Self::from_overrides(overrides)?;
        if reset && !extension_action(id) && resolved.binding(id) != Self::default().binding(id) {
            return Err(Error::new(
                format!("keymap.{id}"),
                "the default shortcut is assigned to another action; reset that action first",
            ));
        }
        Ok(resolved)
    }

    fn swapped_with(&self, id: &str) -> Option<String> {
        let defaults = Self::default();
        let default = defaults.binding(id)?;
        let current = self.binding(id)?;
        self.1
            .keys()
            .find(|other| {
                other.as_str() != id
                    && self.binding(other) == Some(default)
                    && defaults.binding(other) == Some(current)
                    && same_scope(id, other)
            })
            .cloned()
    }

    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        crate::settings::document::replace_section(path, "keymap", &self.1)
            .map_err(|error| Error::new("keymap", error))
    }

    pub(crate) fn overrides(&self) -> &BTreeMap<String, String> {
        &self.1
    }

    pub fn reset_swapped_close_shortcuts(path: &std::path::Path) -> Result<bool> {
        let error = |error| Error::new("keymap", error);
        let document = crate::settings::document::read_document(path).map_err(error)?;
        if close_shortcuts_reset(&document).is_none() {
            return Ok(false);
        }
        crate::settings::document::edit_document(path, |document| {
            let Some(keymap) = close_shortcuts_reset(document) else {
                return Ok(false);
            };
            document.insert("keymap".into(), toml::Value::Table(keymap));
            Ok(true)
        })
        .map_err(error)
    }

    fn from_overrides(mut overrides: BTreeMap<String, String>) -> Result<Self> {
        overrides.retain(|name, _| !RETIRED.contains(&name.as_str()));
        let mut keymap = Self(Self::default().0, overrides.clone());
        let mut explicit = BTreeMap::new();
        for (name, value) in overrides {
            let key = format!("keymap.{name}");
            if shortcuts::find(&name).is_none()
                && !extension_action(&name)
                && !command_action(&name)
            {
                return Err(Error::new(&key, "unknown action"));
            }
            if value.is_empty() && !command_action(&name) {
                keymap.0.remove(&name);
                continue;
            }
            let chord: KeyChord = value
                .parse()
                .map_err(|error: Error| Error::new(&key, error))?;
            if command_action(&name)
                && !["cmd-", "ctrl-", "alt-"]
                    .iter()
                    .any(|prefix| chord.as_str().starts_with(prefix))
            {
                return Err(Error::new(
                    &key,
                    "command shortcuts must include Command, Control, or Option",
                ));
            }
            explicit.insert(name, chord);
        }
        for action in YIELDING {
            if !explicit.contains_key(action.name())
                && explicit.iter().any(|(id, chord)| {
                    Some(chord) == keymap.chord(action) && same_scope(id, action.name())
                })
            {
                keymap.0.remove(action.name());
            }
        }
        keymap.0.extend(explicit);
        let bindings: Vec<_> = keymap.0.iter().collect();
        for (index, (id, chord)) in bindings.iter().enumerate() {
            for (other, other_chord) in &bindings[..index] {
                if chord == other_chord && same_scope(id, other) {
                    return Err(Error::new(
                        format!("keymap.{id}"),
                        format!("{chord} is also bound to keymap.{other}"),
                    ));
                }
            }
        }
        keymap.validate_command_aliases()?;
        let defaults = Self::default();
        keymap.1.retain(|id, chord| {
            if chord.is_empty() {
                extension_action(id) || defaults.0.contains_key(id)
            } else {
                chord.parse::<KeyChord>().ok().as_ref() != defaults.0.get(id)
            }
        });
        Ok(keymap)
    }

    fn validate_command_aliases(&self) -> Result<()> {
        if !self.0.keys().any(|id| command_action(id)) {
            return Ok(());
        }
        let builtins = self.builtin_keys();
        for (id, chord) in &self.0 {
            if command_action(id)
                && let Some(other) = builtins.get(chord.as_str())
            {
                return Err(Error::new(
                    format!("keymap.{id}"),
                    format!("{chord} is also bound to keymap.{other}"),
                ));
            }
        }
        Ok(())
    }

    fn builtin_keys(&self) -> BTreeMap<String, &'static str> {
        let mut builtins = BTreeMap::new();
        for shortcut in shortcuts::ALL {
            for context in shortcut.contexts {
                for key in self.keys(shortcut.id, *context) {
                    builtins.insert(key, shortcut.id);
                }
            }
        }
        builtins
    }
}

impl<'de> Deserialize<'de> for Keymap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let mut overrides: BTreeMap<String, String> = BTreeMap::deserialize(deserializer)?;
        overrides.retain(|name, value| !former_linux_default(name, value));
        let action = ShortcutId::NewTabInProject.name();
        let Some(legacy) = overrides.remove(action) else {
            return Self::from_overrides(overrides).map_err(de::Error::custom);
        };
        let mut restored = overrides.clone();
        restored.insert(action.to_owned(), legacy);
        Self::from_overrides(restored)
            .or_else(|_| Self::from_overrides(overrides))
            .map_err(de::Error::custom)
    }
}

const FORMER_LINUX_DEFAULTS: [(&str, &str); 2] = [
    ("new_worktree", "cmd-alt-n"),
    ("switch_worktree", "cmd-alt-w"),
];

fn close_shortcuts_reset(document: &toml::Table) -> Option<toml::Table> {
    let keymap = document.get("keymap")?.as_table()?;
    let defaults = Keymap::default();
    let pairs = [
        (ShortcutId::CloseTab, ShortcutId::ClosePane),
        (ShortcutId::ClosePane, ShortcutId::CloseTab),
    ];
    let swapped = pairs.iter().any(|(action, other)| {
        keymap
            .get(action.name())
            .and_then(toml::Value::as_str)
            .and_then(|value| value.parse::<KeyChord>().ok())
            .is_some_and(|chord| defaults.chord(*other) == Some(&chord))
    });
    if !swapped {
        return None;
    }
    let mut reset = keymap.clone();
    for (action, _) in pairs {
        reset.remove(action.name());
    }
    toml::Value::Table(reset.clone())
        .try_into::<Keymap>()
        .is_ok()
        .then_some(reset)
}

fn former_linux_default(name: &str, value: &str) -> bool {
    !cfg!(target_os = "macos") && FORMER_LINUX_DEFAULTS.contains(&(name, value))
}

const RETIRED: [&str; 9] = [
    "project_colors.previous_color",
    "project_colors.next_color",
    "project_colors.choose_color",
    "project_colors.dismiss_colors",
    "composer.voice",
    "toggle_voice_recording",
    "voice.finish",
    "voice.cancel",
    "voice.pause",
];

const YIELDING: [ShortcutId; 78] = [
    ShortcutId::OpenSettings,
    ShortcutId::NewHomeTab,
    ShortcutId::NewTabInProject,
    ShortcutId::NewWorktree,
    ShortcutId::SwitchWorktree,
    ShortcutId::ToggleSidebar,
    ShortcutId::FilterSidebar,
    ShortcutId::ToggleAgentsPanel,
    ShortcutId::ToggleFloatingTerminals,
    ShortcutId::ToggleFullScreen,
    ShortcutId::ToggleThemePicker,
    ShortcutId::ToggleCommandPalette,
    ShortcutId::NavigateBack,
    ShortcutId::NavigateForward,
    ShortcutId::Quit,
    ShortcutId::HideApp,
    ShortcutId::HideOthers,
    ShortcutId::Minimize,
    ShortcutId::PreviousPrompt,
    ShortcutId::NextPrompt,
    ShortcutId::Find,
    ShortcutId::FindNext,
    ShortcutId::FindPrevious,
    ShortcutId::PreviousProject,
    ShortcutId::NextProject,
    ShortcutId::SelectProject1,
    ShortcutId::SelectProject2,
    ShortcutId::SelectProject3,
    ShortcutId::SelectProject4,
    ShortcutId::SelectProject5,
    ShortcutId::SelectProject6,
    ShortcutId::SelectProject7,
    ShortcutId::SelectProject8,
    ShortcutId::SelectProject9,
    ShortcutId::AddProject,
    ShortcutId::CloseTab,
    ShortcutId::SplitRight,
    ShortcutId::SplitDown,
    ShortcutId::FocusPaneLeft,
    ShortcutId::FocusPaneRight,
    ShortcutId::FocusPaneUp,
    ShortcutId::FocusPaneDown,
    ShortcutId::ToggleZoomPane,
    ShortcutId::EqualizeSplits,
    ShortcutId::ClosePane,
    ShortcutId::MenuOpenSubmenu,
    ShortcutId::MenuCloseSubmenu,
    ShortcutId::NewBrowserTab,
    ShortcutId::BrowserFocusAddress,
    ShortcutId::BrowserReload,
    ShortcutId::BrowserBack,
    ShortcutId::BrowserForward,
    ShortcutId::BrowserZoomIn,
    ShortcutId::BrowserZoomOut,
    ShortcutId::BrowserZoomReset,
    ShortcutId::BrowserCopyUrl,
    ShortcutId::BrowserInspect,
    ShortcutId::FormNextControl,
    ShortcutId::FormPreviousControl,
    ShortcutId::PopoverShiftTabPressed,
    ShortcutId::SwitchProject,
    ShortcutId::RenameTab,
    ShortcutId::MoveTabLeft,
    ShortcutId::MoveTabRight,
    ShortcutId::ResizePaneLeft,
    ShortcutId::ResizePaneRight,
    ShortcutId::ResizePaneUp,
    ShortcutId::ResizePaneDown,
    ShortcutId::FloatPane,
    ShortcutId::DockFloatingTerminal,
    ShortcutId::ShowFloatingTerminalInAllProjects,
    ShortcutId::ShowFloatingTerminalInItsProject,
    ShortcutId::MoveTabToMainWindow,
    ShortcutId::ApplyLayout,
    ShortcutId::OpenProjectInDefaultApp,
    ShortcutId::ToggleAgentSessions,
    ShortcutId::InsertPath,
    ShortcutId::DismissNotice,
];

fn overlaps(left: &Shortcut, right: &Shortcut) -> bool {
    left.contexts.iter().any(|context| {
        right
            .contexts
            .iter()
            .any(|other| context_overlap(*context, *other))
    })
}

fn extension_action(id: &str) -> bool {
    id.starts_with("extension.") && id.len() <= 300 && id.split('.').count() >= 3
}

fn command_action(id: &str) -> bool {
    id.strip_prefix("command.")
        .is_some_and(super::commands::valid_id)
}

fn same_scope(left: &str, right: &str) -> bool {
    if command_action(left) || command_action(right) {
        return true;
    }
    match (extension_action(left), extension_action(right)) {
        (true, true) => false,
        (true, false) | (false, true) => true,
        (false, false) => shortcuts::find(left)
            .zip(shortcuts::find(right))
            .is_some_and(|(left, right)| overlaps(left, right)),
    }
}

impl ShortcutSettings for Keymap {
    fn keys(&self, id: &str, context: Option<&str>) -> Vec<String> {
        let Some(primary) = self.0.get(id) else {
            return Vec::new();
        };
        let Some(shortcut) = shortcuts::find(id) else {
            return if extension_action(id) || command_action(id) {
                vec![primary.as_str().to_owned()]
            } else {
                Vec::new()
            };
        };
        let is_default = shortcut.keys.first().is_some_and(|key| {
            key.parse::<KeyChord>()
                .is_ok_and(|default| default == *primary)
        });
        if !is_default {
            return vec![primary.as_str().to_owned()];
        }
        shortcut
            .keys
            .iter()
            .zip(shortcut.key_contexts)
            .filter(|(_, scopes)| scopes.contains(&context))
            .filter_map(|(key, _)| key.parse::<KeyChord>().ok())
            .filter(|key| {
                !self.0.iter().any(|(other, chord)| {
                    other != id && chord == key && primary_applies(other, chord, context)
                })
            })
            .map(|key| key.as_str().to_owned())
            .collect()
    }
}

fn context_overlap(left: Option<&str>, right: Option<&str>) -> bool {
    fn scope(context: Option<&str>) -> Option<&str> {
        context.map(|context| {
            if context == shortcuts::WORKSPACE_CLIPBOARD_CONTEXT {
                "WorkspaceTabs"
            } else {
                context
            }
        })
    }
    left.is_none() || right.is_none() || scope(left) == scope(right)
}

fn primary_applies(id: &str, chord: &KeyChord, context: Option<&str>) -> bool {
    let Some(shortcut) = shortcuts::find(id) else {
        return context_overlap(context, Some("WorkspaceTabs"));
    };
    let is_default = shortcut.keys.first().is_some_and(|key| {
        key.parse::<KeyChord>()
            .is_ok_and(|default| default == *chord)
    });
    let contexts = if is_default {
        shortcut.key_contexts[0]
    } else {
        shortcut.contexts
    };
    contexts
        .iter()
        .any(|other| context_overlap(context, *other))
}

impl From<Keymap> for BTreeMap<String, KeyChord> {
    fn from(keymap: Keymap) -> Self {
        keymap.0
    }
}
