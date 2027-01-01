use std::path::Path;

use muxy_core::quick_terminal::{QuickTerminalShortcut, limits};
use serde::{Deserialize, Serialize};

use crate::settings::{Error, Result};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickTerminalSettings {
    pub enabled: bool,
    pub width: u16,
    pub height: u16,
    pub transparency: u8,
    pub blur: u8,
    pub pinned: bool,
    pub detached: bool,
    pub x: i32,
    pub y: i32,
    pub shortcut: QuickTerminalShortcut,
    pub dark_theme: String,
    pub light_theme: String,
}

impl Default for QuickTerminalSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            width: limits::DEFAULT_WIDTH,
            height: limits::DEFAULT_HEIGHT,
            transparency: limits::DEFAULT_TRANSPARENCY,
            blur: limits::DEFAULT_BLUR,
            pinned: false,
            detached: false,
            x: 0,
            y: 0,
            shortcut: QuickTerminalShortcut::Unassigned,
            dark_theme: String::new(),
            light_theme: String::new(),
        }
    }
}

impl QuickTerminalSettings {
    pub fn theme(&self, dark: bool) -> Option<&str> {
        let name = if dark {
            &self.dark_theme
        } else {
            &self.light_theme
        };
        (!name.is_empty()).then_some(name.as_str())
    }

    pub fn set_theme(&mut self, dark: bool, name: Option<String>) {
        let name = name.unwrap_or_default();
        if dark {
            self.dark_theme = name;
        } else {
            self.light_theme = name;
        }
    }

    pub fn origin(&self) -> Option<(i32, i32)> {
        self.detached.then_some((self.x, self.y))
    }

    fn fits(&self, range: &std::ops::RangeInclusive<u16>, value: u16) -> bool {
        if self.detached {
            value >= *range.start()
        } else {
            range.contains(&value)
        }
    }

    pub fn validate(&self) -> Result<()> {
        for (name, valid) in [
            ("width", self.fits(&limits::WIDTH, self.width)),
            ("height", self.fits(&limits::HEIGHT, self.height)),
            (
                "transparency",
                limits::TRANSPARENCY.contains(&self.transparency),
            ),
            ("blur", limits::BLUR.contains(&self.blur)),
            (
                "shortcut",
                !matches!(self.shortcut, QuickTerminalShortcut::KeyCombo { .. })
                    || self.shortcut.registration_identity().is_some(),
            ),
        ] {
            if !valid {
                return Err(Error::new(
                    format!("quick_terminal.{name}"),
                    "invalid value",
                ));
            }
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        crate::settings::document::save_section(path, "quick_terminal", self)
            .map_err(|error| Error::new("quick_terminal", error))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn removed_double_shift_loads_as_unassigned_without_losing_settings() {
        let directory =
            std::env::temp_dir().join(format!("muxy-quick-shortcut-{}", crate::ProjectId::new()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.toml");
        std::fs::write(
            &path,
            "[quick_terminal]\nenabled = true\nwidth = 900\nheight = 600\ntransparency = 25\nblur = 40\n[quick_terminal.shortcut]\ntype = 'doubleShift'\n",
        ).unwrap();
        let settings = crate::settings::Settings::load(&path).unwrap();
        assert_eq!(
            settings.quick_terminal,
            QuickTerminalSettings {
                enabled: true,
                width: 900,
                height: 600,
                transparency: 25,
                blur: 40,
                pinned: false,
                detached: false,
                x: 0,
                y: 0,
                shortcut: QuickTerminalShortcut::Unassigned,
                dark_theme: String::new(),
                light_theme: String::new(),
            }
        );
        settings.quick_terminal.save(&path).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("doubleShift")
        );
        assert_eq!(
            crate::settings::Settings::load(&path)
                .unwrap()
                .quick_terminal,
            settings.quick_terminal
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn themes_default_to_the_app_and_round_trip() {
        let directory =
            std::env::temp_dir().join(format!("muxy-quick-themes-{}", crate::ProjectId::new()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.toml");
        let mut settings = QuickTerminalSettings::default();
        assert_eq!(settings.theme(true), None);
        assert_eq!(settings.theme(false), None);
        settings.set_theme(true, Some("Dracula".into()));
        settings.save(&path).unwrap();
        let loaded = crate::settings::Settings::load(&path)
            .unwrap()
            .quick_terminal;
        assert_eq!(loaded.theme(true), Some("Dracula"));
        assert_eq!(loaded.theme(false), None);
        settings.set_theme(true, None);
        settings.save(&path).unwrap();
        let loaded = crate::settings::Settings::load(&path)
            .unwrap()
            .quick_terminal;
        assert_eq!(loaded.theme(true), None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn pin_round_trips() {
        let directory =
            std::env::temp_dir().join(format!("muxy-quick-pinned-{}", crate::ProjectId::new()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.toml");
        let settings = QuickTerminalSettings {
            pinned: true,
            ..QuickTerminalSettings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(
            crate::settings::Settings::load(&path)
                .unwrap()
                .quick_terminal,
            settings
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn only_a_detached_panel_may_outgrow_the_size_limits() {
        let oversized = QuickTerminalSettings {
            width: limits::WIDTH.end() + 400,
            height: limits::HEIGHT.end() + 400,
            ..QuickTerminalSettings::default()
        };
        assert!(oversized.validate().is_err());
        assert!(
            QuickTerminalSettings {
                detached: true,
                ..oversized.clone()
            }
            .validate()
            .is_ok()
        );
        assert!(
            QuickTerminalSettings {
                detached: true,
                width: limits::WIDTH.start() - 1,
                ..QuickTerminalSettings::default()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn detached_position_and_size_round_trip() {
        let directory =
            std::env::temp_dir().join(format!("muxy-quick-detached-{}", crate::ProjectId::new()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.toml");
        let settings = QuickTerminalSettings {
            detached: true,
            x: -1200,
            y: 340,
            width: 900,
            height: 500,
            ..QuickTerminalSettings::default()
        };
        settings.save(&path).unwrap();
        let loaded = crate::settings::Settings::load(&path)
            .unwrap()
            .quick_terminal;
        assert_eq!(loaded, settings);
        assert_eq!(loaded.origin(), Some((-1200, 340)));
        assert_eq!(QuickTerminalSettings::default().origin(), None);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
