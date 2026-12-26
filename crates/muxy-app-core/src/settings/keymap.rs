use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::settings::profile;
use crate::settings::{Error, KeyChord, Result};
use muxy_core::shortcuts::{self, Shortcut, ShortcutId, ShortcutSettings};

pub const SEND_KEY: &str = "terminal.send_key";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(into = "BTreeMap<String, KeyChord>")]
pub struct Keymap {
    bindings: BTreeMap<String, KeyChord>,
    custom: BTreeMap<String, String>,
    extras: BTreeMap<String, Vec<KeyChord>>,
    profile: String,
}

impl Default for Keymap {
    fn default() -> Self {
        Self {
            bindings: Self::default_bindings(),
            custom: BTreeMap::new(),
            extras: BTreeMap::new(),
            profile: profile::MUXY.into(),
        }
    }
}

impl Keymap {
    fn default_bindings() -> BTreeMap<String, KeyChord> {
        shortcuts::ALL
            .iter()
            .filter_map(|shortcut| {
                shortcut
                    .keys
                    .first()
                    .map(|key| (shortcut.id.to_owned(), KeyChord::default_binding(key)))
            })
            .collect()
    }

    pub fn allows_sequence(id: &str) -> bool {
        sequence_action(id)
    }

    pub fn profile(&self) -> &str {
        &self.profile
    }

    pub fn read_only(&self) -> bool {
        profile::is_preset(&self.profile)
    }

    pub fn chords(&self, id: &str) -> Vec<&KeyChord> {
        self.bindings
            .get(id)
            .into_iter()
            .chain(self.extras.get(id).into_iter().flatten())
            .collect()
    }

    pub fn sequences(&self) -> Vec<(&str, &KeyChord)> {
        self.all_bindings()
            .into_iter()
            .filter(|(_, chord)| chord.is_sequence())
            .collect()
    }

    fn all_bindings(&self) -> Vec<(&str, &KeyChord)> {
        self.bindings
            .iter()
            .map(|(id, chord)| (id.as_str(), chord))
            .chain(
                self.extras
                    .iter()
                    .flat_map(|(id, chords)| chords.iter().map(move |chord| (id.as_str(), chord))),
            )
            .collect()
    }

    pub(crate) fn table(&self) -> BTreeMap<String, profile::Bindings> {
        let mut table: BTreeMap<String, profile::Bindings> = self
            .custom
            .iter()
            .map(|(id, value)| (id.clone(), profile::Bindings::One(value.clone())))
            .collect();
        for (id, extras) in &self.extras {
            let mut values = Vec::new();
            if let Some(primary) = self.bindings.get(id) {
                values.push(primary.to_string());
            }
            values.extend(extras.iter().map(ToString::to_string));
            table.insert(id.clone(), profile::Bindings::Many(values));
        }
        table
    }

    pub(crate) fn from_table(
        profile: &str,
        table: BTreeMap<String, profile::Bindings>,
    ) -> Result<Self> {
        let mut custom = BTreeMap::new();
        let mut extras: BTreeMap<String, Vec<KeyChord>> = BTreeMap::new();
        for (id, bindings) in table {
            let key = format!("keymap.{id}");
            let mut values = bindings.into_values().into_iter();
            if let Some(first) = values.next() {
                custom.insert(id.clone(), first);
            }
            let rest = values
                .map(|value| {
                    value
                        .parse::<KeyChord>()
                        .map_err(|error| Error::new(&key, error))
                })
                .collect::<Result<Vec<_>>>()?;
            if !rest.is_empty() {
                extras.insert(id, rest);
            }
        }
        Self::from_parts(profile, custom, extras)
    }

    pub const ACTIONS: [ShortcutId; 83] = [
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
    ];

    pub fn chord(&self, action: ShortcutId) -> Option<&KeyChord> {
        self.bindings.get(action.name())
    }

    pub fn action(&self, chord: &KeyChord) -> Option<ShortcutId> {
        Self::ACTIONS
            .into_iter()
            .find(|action| self.chord(*action) == Some(chord))
    }

    pub fn binding(&self, id: &str) -> Option<&KeyChord> {
        self.bindings.get(id)
    }

    pub fn unassigned(&self, id: &str) -> bool {
        self.custom.get(id).is_some_and(String::is_empty)
    }

    pub fn with_unassigned(&self, id: &str) -> Result<Self> {
        if !extension_action(id) {
            return Err(Error::new(
                "keymap",
                "only extension shortcuts can be unassigned",
            ));
        }
        self.ensure_editable()?;
        let mut overrides = self.custom.clone();
        overrides.insert(id.into(), String::new());
        Self::from_parts(&self.profile, overrides, self.extras.clone())
    }

    pub(crate) fn without(&self, id: &str) -> Result<Self> {
        let mut overrides = self.custom.clone();
        overrides.remove(id);
        let mut extras = self.extras.clone();
        extras.remove(id);
        Self::from_parts(&self.profile, overrides, extras)
    }

    fn ensure_editable(&self) -> Result<()> {
        if self.read_only() {
            return Err(Error::new(
                "keymap",
                "built-in profiles cannot be edited; duplicate the profile first",
            ));
        }
        Ok(())
    }

    pub fn with_binding(&self, id: &str, chord: Option<KeyChord>) -> Result<Self> {
        self.ensure_editable()?;
        if !known_action(id) {
            return Err(Error::new("keymap", "unknown action"));
        }
        if let Some(chord) = &chord
            && chord.is_sequence()
            && !sequence_action(id)
        {
            return Err(Error::new(
                format!("keymap.{id}"),
                "multi-step shortcuts are not available for this action",
            ));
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
        let mut overrides = self.custom.clone();
        let mut extras = self.extras.clone();
        extras.remove(id);
        if let Some(chord) = chord {
            overrides.insert(id.into(), chord.to_string());
        } else {
            overrides.remove(id);
            if let Some(other) = self.swapped_with(id) {
                overrides.remove(&other);
            }
        }
        let resolved = Self::from_parts(&self.profile, overrides, extras)?;
        if reset
            && !extension_action(id)
            && resolved.profile == profile::MUXY
            && resolved.binding(id) != Self::default().binding(id)
        {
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
        self.custom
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
        self.ensure_editable()?;
        if self.profile == profile::MUXY {
            crate::settings::document::replace_section(path, "keymap", &self.table())
                .map_err(|error| Error::new("keymap", error))
        } else {
            profile::save_profile(path, &self.profile, &self.table())
        }
    }

    pub(crate) fn overrides(&self) -> BTreeMap<String, profile::Bindings> {
        self.table()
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

    fn from_parts(
        profile: &str,
        mut overrides: BTreeMap<String, String>,
        mut extras: BTreeMap<String, Vec<KeyChord>>,
    ) -> Result<Self> {
        overrides.retain(|name, _| !RETIRED.contains(&name.as_str()));
        extras.retain(|name, chords| !RETIRED.contains(&name.as_str()) && !chords.is_empty());
        let mut keymap = Self {
            bindings: Self::default_bindings(),
            custom: overrides.clone(),
            extras: BTreeMap::new(),
            profile: profile.into(),
        };
        let mut explicit = BTreeMap::new();
        for (name, value) in overrides {
            let key = format!("keymap.{name}");
            if !known_action(&name) {
                return Err(Error::new(&key, "unknown action"));
            }
            if value.is_empty() && extension_action(&name) {
                continue;
            }
            let chord: KeyChord = value
                .parse()
                .map_err(|error: Error| Error::new(&key, error))?;
            check_chord(&name, &chord)?;
            explicit.insert(name, chord);
        }
        for (name, chords) in &extras {
            let key = format!("keymap.{name}");
            if !known_action(name) {
                return Err(Error::new(&key, "unknown action"));
            }
            for chord in chords {
                check_chord(name, chord)?;
            }
        }
        for action in YIELDING {
            let name = action.name();
            if !explicit.contains_key(name)
                && !extras.contains_key(name)
                && explicit
                    .iter()
                    .chain(
                        extras
                            .iter()
                            .flat_map(|(id, chords)| chords.iter().map(move |chord| (id, chord))),
                    )
                    .any(|(id, chord)| Some(chord) == keymap.chord(action) && same_scope(id, name))
            {
                keymap.bindings.remove(name);
            }
        }
        keymap.bindings.extend(explicit);
        keymap.extras = extras;
        let all = keymap.all_bindings();
        for (index, (id, chord)) in all.iter().enumerate() {
            for (other, other_chord) in &all[..index] {
                let related = chord == other_chord
                    || chord.is_prefix_of(other_chord)
                    || other_chord.is_prefix_of(chord);
                if !related || !same_scope(id, other) {
                    continue;
                }
                if chord == other_chord {
                    return Err(Error::new(
                        format!("keymap.{id}"),
                        format!("{chord} is also bound to keymap.{other}"),
                    ));
                }
                let (short, long, short_id, long_id) = if chord.is_prefix_of(other_chord) {
                    (chord, other_chord, id, other)
                } else if other_chord.is_prefix_of(chord) {
                    (other_chord, chord, other, id)
                } else {
                    continue;
                };
                return Err(Error::new(
                    format!("keymap.{short_id}"),
                    format!("{short} starts the sequence {long} of keymap.{long_id}"),
                ));
            }
        }
        keymap.validate_command_aliases()?;
        let defaults = Self::default();
        let has_extras = keymap.extras.keys().cloned().collect::<Vec<_>>();
        keymap.custom.retain(|id, chord| {
            chord.is_empty()
                || has_extras.contains(id)
                || chord.parse::<KeyChord>().ok().as_ref() != defaults.bindings.get(id)
        });
        Ok(keymap)
    }

    fn validate_command_aliases(&self) -> Result<()> {
        if !self.bindings.keys().any(|id| command_action(id)) {
            return Ok(());
        }
        let builtins = self.builtin_keys();
        for (id, chord) in &self.bindings {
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
        let mut table: BTreeMap<String, profile::Bindings> = BTreeMap::deserialize(deserializer)?;
        table.retain(|name, value| !former_linux_default(name, value));
        Self::from_legacy_table(profile::MUXY, table).map_err(de::Error::custom)
    }
}

impl Keymap {
    pub(crate) fn from_legacy_table(
        profile: &str,
        mut table: BTreeMap<String, profile::Bindings>,
    ) -> Result<Self> {
        let action = ShortcutId::NewTabInProject.name();
        let Some(legacy) = table.remove(action) else {
            return Self::from_table(profile, table);
        };
        let mut restored = table.clone();
        restored.insert(action.to_owned(), legacy);
        Self::from_table(profile, restored).or_else(|_| Self::from_table(profile, table))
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

fn former_linux_default(name: &str, value: &profile::Bindings) -> bool {
    !cfg!(target_os = "macos")
        && matches!(value, profile::Bindings::One(value) if FORMER_LINUX_DEFAULTS.contains(&(name, value.as_str())))
}

fn known_action(id: &str) -> bool {
    shortcuts::find(id).is_some() || extension_action(id) || command_action(id) || id == SEND_KEY
}

const OUTSIDE_TERMINAL: [&str; 8] = [
    "text_input.",
    "popover.",
    "menu.",
    "button.",
    "settings.",
    "composer.",
    "form.",
    "browser.",
];

fn outside_terminal(id: &str) -> bool {
    OUTSIDE_TERMINAL.iter().any(|prefix| id.starts_with(prefix))
}

fn sequence_action(id: &str) -> bool {
    id == SEND_KEY
        || extension_action(id)
        || command_action(id)
        || (shortcuts::find(id).is_some() && !outside_terminal(id) && !id.starts_with("terminal."))
}

fn check_chord(id: &str, chord: &KeyChord) -> Result<()> {
    let key = format!("keymap.{id}");
    if chord.is_sequence() && !sequence_action(id) {
        return Err(Error::new(
            &key,
            "multi-step shortcuts are not available for this action",
        ));
    }
    if id == SEND_KEY && !chord.is_sequence() {
        return Err(Error::new(&key, "must be a multi-step shortcut"));
    }
    if command_action(id)
        && !["cmd-", "ctrl-", "alt-"]
            .iter()
            .any(|prefix| chord.as_str().starts_with(prefix))
    {
        return Err(Error::new(
            &key,
            "command shortcuts must include Command, Control, or Option",
        ));
    }
    Ok(())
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

const YIELDING: [ShortcutId; 76] = [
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
    if left == SEND_KEY || right == SEND_KEY {
        return !outside_terminal(left) && !outside_terminal(right);
    }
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
        let Some(primary) = self.bindings.get(id) else {
            return Vec::new();
        };
        let extras = self
            .extras
            .get(id)
            .into_iter()
            .flatten()
            .map(|chord| chord.as_str().to_owned());
        let Some(shortcut) = shortcuts::find(id) else {
            return if extension_action(id) || command_action(id) || id == SEND_KEY {
                std::iter::once(primary.as_str().to_owned())
                    .chain(extras)
                    .collect()
            } else {
                Vec::new()
            };
        };
        let is_default = shortcut.keys.first().is_some_and(|key| {
            key.parse::<KeyChord>()
                .is_ok_and(|default| default == *primary)
        });
        if !is_default {
            return std::iter::once(primary.as_str().to_owned())
                .chain(extras)
                .collect();
        }
        shortcut
            .keys
            .iter()
            .zip(shortcut.key_contexts)
            .filter(|(_, scopes)| scopes.contains(&context))
            .filter_map(|(key, _)| key.parse::<KeyChord>().ok())
            .filter(|key| {
                !self.bindings.iter().any(|(other, chord)| {
                    other != id && chord == key && primary_applies(other, chord, context)
                })
            })
            .map(|key| key.as_str().to_owned())
            .chain(extras)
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
        return false;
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
        keymap.bindings
    }
}
