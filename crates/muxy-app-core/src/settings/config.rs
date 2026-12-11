use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::{Appearance, Error, Keymap, Result};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub ai: AiSettings,
    pub composer: super::ComposerSettings,
    pub commands: Vec<super::CustomCommand>,
    pub panel_pins: BTreeMap<String, BTreeMap<String, bool>>,
    pub panel_layouts: BTreeMap<String, BTreeMap<String, PanelLayout>>,
    pub quick_terminal: crate::settings::QuickTerminalSettings,
    pub appearance: Appearance,
    pub window: WindowSettings,
    pub keymap: Keymap,
    pub projects: ProjectSettings,
    pub worktrees: super::WorktreeSettings,
    pub panes: PaneSettings,
    pub clipboard: ClipboardSettings,
    pub openers: OpenerSettings,
    pub browser: super::BrowserSettings,
    #[serde(skip_serializing, rename = "privacy")]
    pub retired_privacy: serde::de::IgnoredAny,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<super::ServerEntry>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelLayout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detached: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<[f32; 4]>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    #[serde(deserialize_with = "text_entries")]
    pub providers: BTreeMap<String, String>,
    #[serde(deserialize_with = "text_entries")]
    pub prompts: BTreeMap<String, String>,
    #[serde(deserialize_with = "text_entries")]
    pub project_pr_prompts: BTreeMap<String, String>,
    #[serde(deserialize_with = "commit_choices")]
    pub commit: CommitChoices,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CommitChoices {
    pub include_unstaged: bool,
    pub push: bool,
}

impl Default for CommitChoices {
    fn default() -> Self {
        Self {
            include_unstaged: true,
            push: true,
        }
    }
}

fn text_entries<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, String>, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    Ok(value
        .as_table()
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect())
}

fn commit_choices<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<CommitChoices, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    let flag = |key| value.get(key).and_then(toml::Value::as_bool);
    let defaults = CommitChoices::default();
    Ok(CommitChoices {
        include_unstaged: flag("include_unstaged").unwrap_or(defaults.include_unstaged),
        push: flag("push").unwrap_or(defaults.push),
    })
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaneSettings {
    pub new_pane_directory: NewPaneDirectory,
    pub insert_path_recents: bool,
}

impl Default for PaneSettings {
    fn default() -> Self {
        Self {
            new_pane_directory: NewPaneDirectory::default(),
            insert_path_recents: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewPaneDirectory {
    #[default]
    Project,
    Current,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectSettings {
    pub remove_on_last_tab: bool,
    pub confirm_empty_project_removal: bool,
    pub search_root: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_skip: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindowSettings {
    pub default_size: [f32; 2],
    pub confirm_running_process: bool,
    pub close_behavior: CloseBehavior,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    CloseSession,
    Detach,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            default_size: [1200.0, 800.0],
            confirm_running_process: true,
            close_behavior: CloseBehavior::CloseSession,
        }
    }
}

impl Settings {
    pub fn save_ai_entry(
        path: &Path,
        table: &str,
        key: &str,
        value: Option<&str>,
    ) -> Result<AiSettings> {
        Self::save_ai_entries(path, table, vec![(key, value.map(Into::into))])
    }

    pub fn save_commit_choices(path: &Path, choices: CommitChoices) -> Result<AiSettings> {
        Self::save_ai_entries(
            path,
            "commit",
            vec![
                ("include_unstaged", Some(choices.include_unstaged.into())),
                ("push", Some(choices.push.into())),
            ],
        )
    }

    fn save_ai_entries(
        path: &Path,
        table: &str,
        entries: Vec<(&str, Option<toml::Value>)>,
    ) -> Result<AiSettings> {
        crate::settings::document::save_entries(path, "ai", table, entries)
            .and_then(|saved| saved.try_into().map_err(Into::into))
            .map_err(|error| Error::new("ai", error))
    }

    pub fn panel_layout(&self, owner: &str, panel: &str) -> PanelLayout {
        self.panel_layouts
            .get(owner)
            .and_then(|panels| panels.get(panel))
            .copied()
            .map(|layout| PanelLayout {
                frame: layout
                    .frame
                    .filter(|frame| frame.iter().all(|value| value.is_finite())),
                ..layout
            })
            .unwrap_or_default()
    }

    pub fn set_panel_layout(
        &mut self,
        owner: &str,
        panel: &str,
        layout: PanelLayout,
        path: &Path,
    ) -> Result<()> {
        if self.panel_layout(owner, panel) == layout {
            return Ok(());
        }
        let mut layouts = self.panel_layouts.clone();
        layouts
            .entry(owner.into())
            .or_default()
            .insert(panel.into(), layout);
        crate::settings::document::save_section(path, "panel_layouts", &layouts)
            .map_err(|error| Error::new("panel_layouts", error))?;
        self.panel_layouts = layouts;
        Ok(())
    }

    pub fn panel_pinned(&self, owner: &str, panel: &str, default: bool) -> bool {
        self.panel_pins
            .get(owner)
            .and_then(|panels| panels.get(panel))
            .copied()
            .unwrap_or(default)
    }

    pub fn set_panel_pinned(
        &mut self,
        owner: &str,
        panel: &str,
        pinned: bool,
        path: &Path,
    ) -> Result<()> {
        let mut pins = self.panel_pins.clone();
        pins.entry(owner.into())
            .or_default()
            .insert(panel.into(), pinned);
        crate::settings::document::save_section(path, "panel_pins", &pins)
            .map_err(|error| Error::new("panel_pins", error))?;
        self.panel_pins = pins;
        Ok(())
    }

    pub fn set_confirm_running_process(&mut self, enabled: bool, path: &Path) -> Result<()> {
        let values = toml::Table::from_iter([(
            "confirm_running_process".into(),
            toml::Value::Boolean(enabled),
        )]);
        crate::settings::document::save_section(path, "window", &values)
            .map_err(|error| Error::new("window.confirm_running_process", error))?;
        self.window.confirm_running_process = enabled;
        Ok(())
    }

    pub fn set_remove_on_last_tab(&mut self, enabled: bool, path: &Path) -> Result<()> {
        let values = BTreeMap::from([("remove_on_last_tab", enabled)]);
        let saved = super::document::save_section(path, "projects", &values);
        super::document::apply_saved_value(&mut self.projects.remove_on_last_tab, enabled, saved)
            .map_err(|error| Error::new("projects.remove_on_last_tab", error))
    }

    pub fn set_confirm_empty_project_removal(&mut self, enabled: bool, path: &Path) -> Result<()> {
        let values = BTreeMap::from([("confirm_empty_project_removal", enabled)]);
        let saved = super::document::save_section(path, "projects", &values);
        super::document::apply_saved_value(
            &mut self.projects.confirm_empty_project_removal,
            enabled,
            saved,
        )
        .map_err(|error| Error::new("projects.confirm_empty_project_removal", error))
    }

    pub fn set_project_search_root(&mut self, root: PathBuf, path: &Path) -> Result<()> {
        let values = toml::Table::from_iter([(
            "search_root".into(),
            toml::Value::String(root.to_string_lossy().into_owned()),
        )]);
        crate::settings::document::save_section(path, "projects", &values)
            .map_err(|error| Error::new("projects.search_root", error))?;
        self.projects.search_root = Some(root);
        Ok(())
    }

    pub fn default_path() -> Result<PathBuf> {
        muxy_core::dirs::muxy_dir()
            .map(|directory| directory.join("settings.toml"))
            .map_err(|error| Error::new("settings path", error))
    }

    pub fn load(path: &Path) -> Result<Self> {
        let mut initial = Self::default();
        initial.projects.remove_on_last_tab = true;
        let source = read_or_create(
            path,
            &toml::to_string_pretty(&initial)
                .map_err(|error| Error::new("settings defaults", error))?,
        )?;
        let settings: Self = toml::from_str(&source)
            .map_err(|error| Error::new(path.display().to_string(), error))?;
        settings.validate()?;
        Ok(settings)
    }

    pub fn validate(&self) -> Result<()> {
        self.quick_terminal.validate()?;
        self.composer.validate()?;
        self.browser.validate()?;
        self.validate_commands()?;
        self.validate_servers()?;
        for (name, value, minimum) in [
            ("width", self.window.default_size[0], 640.0),
            ("height", self.window.default_size[1], 400.0),
        ] {
            if !value.is_finite() || !(minimum..=16384.0).contains(&value) {
                return Err(Error::new(
                    format!("window.default_size.{name}"),
                    format!("must be between {minimum} and 16384"),
                ));
            }
        }
        Ok(())
    }

    pub fn save_window(&self, path: &Path) -> Result<()> {
        self.validate()?;
        crate::settings::document::save_section(path, "window", &self.window)
            .map_err(|error| Error::new("window", error))
    }

    pub fn save_clipboard(&self, path: &Path) -> Result<()> {
        crate::settings::document::save_section(path, "clipboard", &self.clipboard)
            .map_err(|error| Error::new("clipboard", error))
    }

    pub fn save_openers(&self, path: &Path) -> Result<()> {
        crate::settings::document::save_section(path, "openers", &self.openers)
            .map_err(|error| Error::new("openers", error))
    }

    pub fn save_composer(&self, path: &Path) -> Result<()> {
        self.composer.validate()?;
        crate::settings::document::save_section(path, "composer", &self.composer)
            .map_err(|error| Error::new("composer", error))
    }

    pub fn save_browser(&self, path: &Path) -> Result<()> {
        self.browser.validate()?;
        crate::settings::document::save_section(path, "browser", &self.browser)
            .map_err(|error| Error::new("browser", error))
    }

    pub fn save_panes(&self, path: &Path) -> Result<()> {
        crate::settings::document::save_section(path, "panes", &self.panes)
            .map_err(|error| Error::new("panes", error))
    }
}

pub(crate) fn read_or_create(path: &Path, defaults: &str) -> Result<String> {
    let context = || path.display().to_string();
    match fs::read_to_string(path) {
        Ok(source) => return Ok(source),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::new(context(), error)),
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| Error::new(context(), error))?;
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(defaults.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|error| Error::new(context(), error))?;
            Ok(defaults.into())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            fs::read_to_string(path).map_err(|error| Error::new(context(), error))
        }
        Err(error) => Err(Error::new(context(), error)),
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipboardSettings {
    pub copy_on_select: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OpenerSettings {
    pub url: String,
    #[serde(skip_serializing)]
    pub file: String,
    pub project_target: Option<String>,
    pub always_ask: bool,
    pub file_rules: Vec<crate::opener::FileRule>,
}

impl Default for OpenerSettings {
    fn default() -> Self {
        Self {
            url: "system.browser".into(),
            file: String::new(),
            project_target: None,
            always_ask: false,
            file_rules: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_settings_ignore_hand_edit_mistakes_and_saves_keep_hand_edits() -> Result<()> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        fs::write(
            &path,
            "[ai]\nprompt = \"typo\"\n[ai.prompts]\ncommit = \"Use Conventional Commits\"\ncreate_pr = 5\n",
        )
        .map_err(|error| Error::new("test", error))?;
        let loaded = Settings::load(&path)?;
        assert_eq!(
            loaded.ai.prompts,
            BTreeMap::from([("commit".into(), "Use Conventional Commits".into())])
        );

        let saved = Settings::save_ai_entry(&path, "providers", "commit", Some("claude"))?;
        assert_eq!(saved.providers["commit"], "claude");
        assert_eq!(saved.prompts["commit"], "Use Conventional Commits");
        let saved = Settings::save_ai_entry(
            &path,
            "project_pr_prompts",
            "project-id",
            Some("Project instructions"),
        )?;
        assert_eq!(
            saved.project_pr_prompts["project-id"],
            "Project instructions"
        );
        let saved = Settings::save_ai_entry(&path, "prompts", "commit", None)?;
        assert!(saved.prompts.is_empty());
        assert_eq!(
            saved.project_pr_prompts["project-id"],
            "Project instructions"
        );
        assert_eq!(Settings::load(&path)?.ai, saved);
        Ok(())
    }

    #[test]
    fn settings_from_before_voice_input_was_removed_still_load() -> Result<()> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let path = directory.path().join("settings.toml");
        fs::write(
            &path,
            "[composer]\nlanguage = \"fr-FR\"\nvoice_model = \"/models/ggml-base.bin\"\nvoice_auto_send = true\nclear_on_close = true\n[keymap]\ntoggle_voice_recording = \"cmd-shift-i\"\n\"voice.pause\" = \"space\"\n",
        )
        .map_err(|error| Error::new("test", error))?;
        let mut loaded = Settings::load(&path)?;
        assert!(loaded.composer.clear_on_close);
        assert!(loaded.keymap.binding("toggle_voice_recording").is_none());

        loaded.composer.clear_after_sending = true;
        loaded.save_composer(&path)?;
        assert!(Settings::load(&path)?.composer.clear_after_sending);
        Ok(())
    }

    #[test]
    fn last_tab_removal_persists_edits_without_opting_existing_configs_in() -> Result<()> {
        let directory = tempfile::tempdir().map_err(|error| Error::new("test", error))?;
        let fresh = directory.path().join("fresh.toml");
        let mut created = Settings::load(&fresh)?;
        created.set_confirm_empty_project_removal(true, &fresh)?;
        assert!(Settings::load(&fresh)?.projects.remove_on_last_tab);
        created.set_remove_on_last_tab(false, &fresh)?;
        let reloaded = Settings::load(&fresh)?;
        assert!(!reloaded.projects.remove_on_last_tab);
        assert!(reloaded.projects.confirm_empty_project_removal);

        let existing = directory.path().join("existing.toml");
        fs::write(&existing, "[window]\nconfirm_running_process = true\n")
            .map_err(|error| Error::new("test", error))?;
        let loaded = Settings::load(&existing)?;
        assert!(!loaded.projects.remove_on_last_tab);
        loaded.save_window(&existing)?;
        assert!(!Settings::load(&existing)?.projects.remove_on_last_tab);
        Ok(())
    }
}
