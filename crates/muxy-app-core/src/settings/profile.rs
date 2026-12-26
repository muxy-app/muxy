use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::settings::import::{self, Source};
use crate::settings::{Error, Keymap, Result, Settings};

pub const MUXY: &str = "muxy";
pub const MAX_NAME: usize = 40;
pub(super) const MAX_PROFILES: usize = 50;

const PRESETS: [(&str, &str, Source); 3] = [
    ("tmux", "tmux", Source::Tmux),
    ("zellij", "Zellij", Source::Zellij),
    ("herdr", "Herdr", Source::Herdr),
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Bindings {
    One(String),
    Many(Vec<String>),
}

impl Bindings {
    pub fn into_values(self) -> Vec<String> {
        match self {
            Self::One(value) => vec![value],
            Self::Many(values) => values,
        }
    }
}

pub(super) fn is_preset(name: &str) -> bool {
    PRESETS.iter().any(|(id, _, _)| *id == name)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileKind {
    Muxy,
    Preset,
    Custom,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileInfo {
    pub id: String,
    pub title: String,
    pub kind: ProfileKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeymapProfiles {
    pub active: String,
    pub profiles: BTreeMap<String, BTreeMap<String, Bindings>>,
    #[serde(skip)]
    muxy: Option<Keymap>,
}

impl Default for KeymapProfiles {
    fn default() -> Self {
        Self {
            active: MUXY.into(),
            profiles: BTreeMap::new(),
            muxy: None,
        }
    }
}

impl KeymapProfiles {
    pub fn is_default(&self) -> bool {
        self.active == MUXY && self.profiles.is_empty()
    }
}

pub(super) fn valid_name(name: &str) -> Result<String> {
    let name = name.trim();
    let invalid = |reason: &str| Err(Error::new("keymap_profiles", reason));
    if name.is_empty() {
        return invalid("a profile needs a name");
    }
    if name.chars().count() > MAX_NAME {
        return invalid("a profile name is at most 40 characters");
    }
    if name.chars().any(char::is_control) {
        return invalid("a profile name cannot contain control characters");
    }
    Ok(name.to_owned())
}

fn reserved(name: &str) -> bool {
    name.eq_ignore_ascii_case(MUXY)
        || PRESETS
            .iter()
            .any(|(id, title, _)| name.eq_ignore_ascii_case(id) || name.eq_ignore_ascii_case(title))
}

pub(super) fn preset_table(name: &str) -> Option<BTreeMap<String, Bindings>> {
    let (_, _, source) = PRESETS.iter().find(|(id, _, _)| *id == name)?;
    Some(import::preset(*source))
}

pub(super) fn save_profile(
    path: &Path,
    name: &str,
    table: &BTreeMap<String, Bindings>,
) -> Result<()> {
    let error = |error| Error::new("keymap_profiles", error);
    let value = toml::Value::try_from(table).map_err(|source| error(source.into()))?;
    crate::settings::document::edit_document(path, |document| {
        let section = document
            .entry("keymap_profiles")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let profiles = section
            .as_table_mut()
            .ok_or_else(|| std::io::Error::other("keymap_profiles must be a table"))?
            .entry("profiles")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        profiles
            .as_table_mut()
            .ok_or_else(|| std::io::Error::other("keymap_profiles.profiles must be a table"))?
            .insert(name.into(), value);
        Ok(())
    })
    .map_err(error)
}

fn remove_binding(table: Option<&mut toml::Value>, id: &str) {
    if let Some(table) = table.and_then(toml::Value::as_table_mut) {
        table.remove(id);
    }
}

fn save_state(path: &Path, profiles: &KeymapProfiles) -> Result<()> {
    let error = |error| Error::new("keymap_profiles", error);
    let value = toml::Value::try_from(profiles).map_err(|source| error(source.into()))?;
    crate::settings::document::replace_sections(path, [("keymap_profiles", value)]).map_err(error)
}

impl Settings {
    pub fn profile_list(&self) -> Vec<ProfileInfo> {
        let mut list = vec![ProfileInfo {
            id: MUXY.into(),
            title: "Muxy".into(),
            kind: ProfileKind::Muxy,
        }];
        list.extend(PRESETS.iter().map(|(id, title, _)| ProfileInfo {
            id: (*id).into(),
            title: (*title).into(),
            kind: ProfileKind::Preset,
        }));
        list.extend(
            self.keymap_profiles
                .profiles
                .keys()
                .map(|name| ProfileInfo {
                    id: name.clone(),
                    title: name.clone(),
                    kind: ProfileKind::Custom,
                }),
        );
        list
    }

    pub fn active_profile(&self) -> &str {
        self.keymap.profile()
    }

    pub fn muxy_keymap(&self) -> &Keymap {
        self.keymap_profiles.muxy.as_ref().unwrap_or(&self.keymap)
    }

    pub fn select_profile(&mut self) {
        let name = self.keymap_profiles.active.clone();
        if name == MUXY || self.keymap.profile() != MUXY {
            return;
        }
        match self.resolve_profile(&name) {
            Ok(keymap) => {
                let muxy = std::mem::replace(&mut self.keymap, keymap);
                self.keymap_profiles.muxy = Some(muxy);
            }
            Err(_) => self.keymap_profiles.active = MUXY.into(),
        }
    }

    pub fn profile_keymap(&self, name: &str) -> Result<Keymap> {
        self.resolve_profile(name)
    }

    fn resolve_profile(&self, name: &str) -> Result<Keymap> {
        if name == MUXY {
            return Ok(self.muxy_keymap().clone());
        }
        if let Some(table) = preset_table(name) {
            return Keymap::from_table(name, table);
        }
        let table =
            self.keymap_profiles.profiles.get(name).ok_or_else(|| {
                Error::new("keymap_profiles", format!("no profile named {name:?}"))
            })?;
        Keymap::from_legacy_table(name, table.clone())
    }

    pub fn switch_profile(&mut self, name: &str, path: &Path) -> Result<()> {
        let target = self.resolve_profile(name)?;
        let mut profiles = self.keymap_profiles.clone();
        profiles.active = name.into();
        let mut muxy = self.keymap_profiles.muxy.clone();
        if self.keymap.profile() == MUXY {
            muxy = Some(self.keymap.clone());
        }
        if name == MUXY {
            profiles.muxy = None;
        } else {
            profiles.muxy.clone_from(&muxy);
        }
        save_state(path, &profiles)?;
        self.keymap = target;
        self.keymap_profiles = profiles;
        Ok(())
    }

    pub fn set_active_keymap(&mut self, keymap: Keymap, path: &Path) -> Result<()> {
        keymap.save(path)?;
        if keymap.profile() != MUXY {
            self.keymap_profiles
                .profiles
                .insert(keymap.profile().to_owned(), keymap.table());
        }
        self.keymap = keymap;
        Ok(())
    }

    fn new_profile_name(&self, name: &str) -> Result<String> {
        let name = valid_name(name)?;
        if reserved(&name)
            || self
                .keymap_profiles
                .profiles
                .keys()
                .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            return Err(Error::new(
                "keymap_profiles",
                format!("a profile named {name:?} already exists"),
            ));
        }
        if self.keymap_profiles.profiles.len() >= MAX_PROFILES {
            return Err(Error::new(
                "keymap_profiles",
                format!("at most {MAX_PROFILES} custom profiles"),
            ));
        }
        Ok(name)
    }

    pub fn create_profile(
        &mut self,
        name: &str,
        table: BTreeMap<String, Bindings>,
        path: &Path,
    ) -> Result<()> {
        let name = self.new_profile_name(name)?;
        Keymap::from_table(&name, table.clone())?;
        save_profile(path, &name, &table)?;
        self.keymap_profiles.profiles.insert(name, table);
        Ok(())
    }

    pub fn duplicate_profile(&mut self, source: &str, name: &str, path: &Path) -> Result<()> {
        let table = self.resolve_profile(source)?.table();
        self.create_profile(name, table, path)
    }

    pub fn rename_profile(&mut self, old: &str, name: &str, path: &Path) -> Result<()> {
        if !self.keymap_profiles.profiles.contains_key(old) {
            return Err(Error::new(
                "keymap_profiles",
                "only custom profiles can be renamed",
            ));
        }
        let name = self.new_profile_name(name)?;
        let mut profiles = self.keymap_profiles.clone();
        let table = profiles.profiles.remove(old).unwrap_or_default();
        profiles.profiles.insert(name.clone(), table.clone());
        let renamed_active = profiles.active == old;
        if renamed_active {
            profiles.active.clone_from(&name);
        }
        save_state(path, &profiles)?;
        self.keymap_profiles = profiles;
        if renamed_active {
            self.keymap = Keymap::from_legacy_table(&name, table)?;
        }
        Ok(())
    }

    pub fn remove_command(&mut self, id: &str, path: &Path) -> Result<()> {
        let mut next = self.clone();
        next.commands.retain(|command| command.id != id);
        let shortcut = format!("command.{id}");
        next.keymap = next.keymap.without(&shortcut)?;
        if let Some(muxy) = &mut next.keymap_profiles.muxy {
            *muxy = muxy.without(&shortcut)?;
        }
        for table in next.keymap_profiles.profiles.values_mut() {
            table.remove(&shortcut);
        }
        next.validate_commands()?;
        let commands =
            toml::Value::try_from(&next.commands).map_err(|error| Error::new("commands", error))?;
        crate::settings::document::edit_document(path, |document| {
            document.insert("commands".into(), commands);
            remove_binding(document.get_mut("keymap"), &shortcut);
            let profiles = document
                .get_mut("keymap_profiles")
                .and_then(|section| section.get_mut("profiles"))
                .and_then(toml::Value::as_table_mut);
            for (_, table) in profiles
                .into_iter()
                .flat_map(|profiles| profiles.iter_mut())
            {
                remove_binding(Some(table), &shortcut);
            }
            Ok(())
        })
        .map_err(|error| Error::new("commands", error))?;
        *self = next;
        Ok(())
    }

    pub fn delete_profile(&mut self, name: &str, path: &Path) -> Result<()> {
        if !self.keymap_profiles.profiles.contains_key(name) {
            return Err(Error::new(
                "keymap_profiles",
                "only custom profiles can be deleted",
            ));
        }
        if self.keymap.profile() == name {
            self.switch_profile(MUXY, path)?;
        }
        let mut profiles = self.keymap_profiles.clone();
        profiles.profiles.remove(name);
        save_state(path, &profiles)?;
        self.keymap_profiles = profiles;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bindings(values: &[&str]) -> Bindings {
        Bindings::Many(values.iter().map(|value| (*value).to_owned()).collect())
    }

    #[test]
    fn presets_resolve_to_valid_read_only_keymaps() -> std::result::Result<(), Error> {
        for (id, _, _) in PRESETS {
            let table = preset_table(id).ok_or_else(|| Error::new("test", "missing preset"))?;
            assert!(!table.is_empty(), "{id}");
            let keymap = Keymap::from_table(id, table)?;
            assert!(keymap.read_only());
            assert!(keymap.with_binding("new_tab", None).is_err());
        }
        Ok(())
    }

    #[test]
    fn switching_profiles_keeps_existing_custom_bindings() -> std::result::Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        std::fs::write(&path, "[keymap]\nsplit_right = \"cmd-alt-d\"\n")
            .map_err(|error| Error::new("test", error))?;
        let mut settings = Settings::load(&path)?;
        assert_eq!(settings.active_profile(), MUXY);

        settings.switch_profile("tmux", &path)?;
        assert_eq!(settings.active_profile(), "tmux");
        assert_eq!(
            settings.keymap.binding("new_tab").map(ToString::to_string),
            Some("ctrl-b c".into())
        );

        let reloaded = Settings::load(&path)?;
        assert_eq!(reloaded.active_profile(), "tmux");
        assert_eq!(
            reloaded
                .muxy_keymap()
                .binding("split_right")
                .map(ToString::to_string),
            Some("cmd-alt-d".into())
        );

        settings.switch_profile(MUXY, &path)?;
        assert_eq!(
            settings
                .keymap
                .binding("split_right")
                .map(ToString::to_string),
            Some("cmd-alt-d".into())
        );
        Ok(())
    }

    #[test]
    fn custom_profile_edits_are_saved_to_the_profile_and_not_to_the_muxy_keymap()
    -> std::result::Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        let mut settings = Settings::load(&path)?;
        settings.duplicate_profile("tmux", "Mine", &path)?;
        settings.switch_profile("Mine", &path)?;
        let edited = settings.keymap.with_binding(
            "new_tab",
            Some("ctrl-a n".parse::<crate::settings::KeyChord>()?),
        )?;
        settings.set_active_keymap(edited, &path)?;

        let reloaded = Settings::load(&path)?;
        assert_eq!(reloaded.active_profile(), "Mine");
        assert_eq!(
            reloaded.keymap.binding("new_tab").map(ToString::to_string),
            Some("ctrl-a n".into())
        );
        assert!(
            reloaded
                .muxy_keymap()
                .binding("new_tab")
                .is_some_and(|chord| !chord.is_sequence())
        );
        Ok(())
    }

    #[test]
    fn deleting_the_active_profile_returns_to_muxy() -> std::result::Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        let mut settings = Settings::load(&path)?;
        settings.duplicate_profile(MUXY, "Mine", &path)?;
        settings.switch_profile("Mine", &path)?;
        settings.delete_profile("Mine", &path)?;
        assert_eq!(settings.active_profile(), MUXY);
        assert_eq!(Settings::load(&path)?.active_profile(), MUXY);
        assert!(settings.delete_profile("tmux", &path).is_err());
        Ok(())
    }

    #[test]
    fn profile_names_cannot_shadow_built_in_ones_or_each_other() -> std::result::Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        let mut settings = Settings::load(&path)?;
        for name in ["", "  ", "TMUX", "muxy", "Zellij", "a\nb"] {
            assert!(
                settings.duplicate_profile(MUXY, name, &path).is_err(),
                "{name:?}"
            );
        }
        settings.duplicate_profile(MUXY, "Mine", &path)?;
        assert!(settings.duplicate_profile(MUXY, "mine", &path).is_err());
        assert!(settings.rename_profile("Mine", "tmux", &path).is_err());
        settings.rename_profile("Mine", "Other", &path)?;
        assert!(
            Settings::load(&path)?
                .profile_list()
                .iter()
                .any(|profile| profile.id == "Other")
        );
        Ok(())
    }

    #[test]
    fn a_profile_with_a_prefix_conflict_is_rejected() {
        let table = BTreeMap::from([
            ("new_tab".to_owned(), bindings(&["ctrl-b"])),
            ("close_tab".to_owned(), bindings(&["ctrl-b c"])),
        ]);
        assert!(Keymap::from_table("Mine", table).is_err());
    }

    #[test]
    fn several_bindings_per_action_round_trip() -> std::result::Result<(), Error> {
        let table = BTreeMap::from([(
            "new_tab".to_owned(),
            bindings(&["ctrl-a c", "ctrl-a ctrl-c"]),
        )]);
        let keymap = Keymap::from_table("Mine", table.clone())?;
        assert_eq!(keymap.chords("new_tab").len(), 2);
        assert_eq!(keymap.table(), table);
        Ok(())
    }

    #[test]
    fn multi_step_shortcuts_load_from_the_keymap_section_and_reach_the_registry()
    -> std::result::Result<(), Error> {
        use muxy_core::shortcuts::ShortcutSettings;
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        std::fs::write(
            &path,
            "[keymap]\nnew_tab = [\"ctrl-a c\", \"ctrl-a ctrl-c\"]\n\"terminal.send_key\" = \"ctrl-a ctrl-a\"\n",
        )
        .map_err(|error| Error::new("test", error))?;
        let settings = Settings::load(&path)?;
        assert_eq!(
            settings.keymap.keys("new_tab", Some("WorkspaceTabs")),
            ["ctrl-a c", "ctrl-a ctrl-c"]
        );
        assert_eq!(
            settings.keymap.keys(crate::settings::SEND_KEY, None),
            ["ctrl-a ctrl-a"]
        );
        assert_eq!(settings.keymap.sequences().len(), 3);
        Ok(())
    }

    #[test]
    fn sequences_are_refused_where_they_would_swallow_typing() {
        let table = |id: &str, value: &str| {
            BTreeMap::from([(id.to_owned(), Bindings::One(value.to_owned()))])
        };
        assert!(Keymap::from_table("Mine", table("text_input.left", "ctrl-a c")).is_err());
        assert!(Keymap::from_table("Mine", table("new_tab", "ctrl-a c d e f")).is_err());
        assert!(Keymap::from_table("Mine", table(crate::settings::SEND_KEY, "ctrl-a")).is_err());
        assert!(Keymap::from_table("Mine", table("new_tab", "ctrl-a c")).is_ok());
    }

    #[test]
    fn two_actions_cannot_share_a_sequence_and_one_cannot_extend_another() {
        let pair = |first: &str, second: &str| {
            BTreeMap::from([
                ("new_tab".to_owned(), Bindings::One(first.to_owned())),
                ("close_tab".to_owned(), Bindings::One(second.to_owned())),
            ])
        };
        assert!(Keymap::from_table("Mine", pair("ctrl-a c", "ctrl-a c")).is_err());
        assert!(Keymap::from_table("Mine", pair("ctrl-a", "ctrl-a c")).is_err());
        assert!(Keymap::from_table("Mine", pair("ctrl-a c", "ctrl-a x")).is_ok());
    }
}
