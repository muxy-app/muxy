mod legacy;
mod projects;

pub use legacy::{import_projects, import_settings, import_shell, merge_legacy_files};
pub use projects::{remap_project_settings, remap_settings};

use std::path::Path;

use muxy_protocol::ServerSettingsFile;

use crate::settings::{Settings, TerminalSettings};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Debug, Default)]
pub struct ImportReport {
    pub imported: usize,
    pub skipped: Vec<String>,
    pub attention: Vec<String>,
}

pub fn settings_source(settings: &Settings) -> Result<String> {
    settings.validate()?;
    let mut value = toml::Value::try_from(settings)?;
    value["keymap"] = toml::Value::try_from(settings.muxy_keymap().overrides())?;
    Ok(toml::to_string_pretty(&value)?)
}

pub fn validate_configuration(directory: &Path) -> Result<()> {
    let settings = Settings::load(&directory.join("settings.toml"))?;
    let terminal = TerminalSettings::load_native(&directory.join("terminal.toml"))?;
    settings.validate_command_shortcuts(&terminal)?;
    let server = directory.join("server.toml");
    if server.exists() {
        let server: ServerSettingsFile = toml::from_str(&std::fs::read_to_string(server)?)?;
        server
            .document()
            .validate()
            .map_err(|error| format!("Invalid server settings: {error:?}"))?;
    }
    Ok(())
}
