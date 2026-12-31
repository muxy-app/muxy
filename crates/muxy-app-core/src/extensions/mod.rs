mod audit;
mod manifest;
pub mod panels;
mod permissions;
mod secrets;
mod sources;
mod storage;

pub mod api;
pub mod workspace;
pub use audit::{AUDIT_LOG, AuditEntry, AuditLog, timestamp};
pub(crate) use manifest::identifier;
pub use manifest::{
    Action, BarItem, Command, Extension, FileOpener, HomeView, Icon, Listing, Localization,
    Manifest, PERMISSIONS, Panel, PanelControl, PanelMode, PanelPosition, Popover, RemoteMethod,
    Setting, SettingKind, Side, Sidebar, StatusBarItem, TabType, local_event,
};
pub use permissions::{
    Choice, Consent, Gate, Grants, Request, Rule, TRUSTED, event_permission, required_permission,
};
pub use secrets::{MAX_SECRET_BYTES, Scope, Secrets, Vault, VaultError};
pub use sources::{Marketplace, OFFICIAL_MARKETPLACE};
pub use storage::{Settings, Storage};

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use muxy_core::files::{canonicalize, without_verbatim_prefix};

const SOURCES: &str = "extension-sources.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    pub name: String,
    pub new_source: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub extensions: BTreeMap<String, Extension>,
    pub errors: Vec<String>,
    preference_errors: Vec<String>,
    enabled: BTreeSet<String>,
    unpacked: BTreeMap<String, PathBuf>,
    sources: sources::Sources,
    profile: PathBuf,
}

impl Registry {
    pub fn empty(profile: &Path) -> Self {
        Self {
            profile: profile.into(),
            ..Self::default()
        }
    }
    pub fn load(profile: &Path) -> Self {
        let mut registry = Self {
            profile: profile.into(),
            ..Self::default()
        };
        registry.enabled = registry.read_preference("extension-enabled.json");
        registry.unpacked = registry
            .read_preference::<BTreeMap<String, PathBuf>>("extension-folders.json")
            .into_iter()
            .map(|(name, folder)| (name, without_verbatim_prefix(folder)))
            .collect();
        registry.sources = registry.read_preference(SOURCES);
        registry.preference_errors = std::mem::take(&mut registry.errors);
        registry.reload();
        registry
    }

    fn read_preference<T: serde::de::DeserializeOwned + Default>(&mut self, name: &str) -> T {
        match storage::read(&self.profile.join(name)) {
            Ok(value) => match serde_json::from_value(value) {
                Ok(value) => value,
                Err(error) => {
                    self.errors.push(format!("{name}: {error}"));
                    T::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => T::default(),
            Err(error) => {
                self.errors.push(format!("{name}: {error}"));
                T::default()
            }
        }
    }

    fn forget_preference_error(&mut self, name: &str) {
        let prefix = format!("{name}:");
        self.preference_errors
            .retain(|error| !error.starts_with(&prefix));
        self.errors.retain(|error| !error.starts_with(&prefix));
    }

    pub fn directory(&self) -> PathBuf {
        self.profile.join("extensions")
    }

    pub fn reload(&mut self) {
        self.extensions.clear();
        self.errors.clone_from(&self.preference_errors);
        match std::fs::read_dir(self.directory()) {
            Ok(entries) => {
                for entry in entries {
                    let result = entry.map_err(|e| e.to_string()).and_then(|entry| {
                        if entry.file_name().as_encoded_bytes().starts_with(b".")
                            || !entry.path().is_dir()
                        {
                            return Ok(());
                        }
                        let extension = Extension::load(&entry.path())?;
                        if entry.file_name() != std::ffi::OsStr::new(&extension.name) {
                            return Err(
                                "installed extension name does not match its directory".into()
                            );
                        }
                        self.extensions.insert(extension.name.clone(), extension);
                        Ok(())
                    });
                    if let Err(error) = result {
                        self.errors.push(error);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => self.errors.push(error.to_string()),
        }
        for (name, path) in &self.unpacked {
            match Self::unpacked_extension(path) {
                Ok(extension) if extension.name == *name && !self.extensions.contains_key(name) => {
                    self.extensions.insert(name.clone(), extension);
                }
                Ok(_) => self
                    .errors
                    .push(format!("{name}: duplicate or changed package name")),
                Err(error) => self.errors.push(error),
            }
        }
    }

    pub fn unpacked_extension(path: &Path) -> Result<Extension, String> {
        Extension::load(path)
    }

    pub fn reload_one(&mut self, id: &str) -> Result<(), String> {
        let folder = match self.unpacked.get(id) {
            Some(folder) => folder.clone(),
            None if self.extensions.contains_key(id) => self.directory().join(id),
            None => return Err("extension is not installed".into()),
        };
        let extension = Extension::load(&folder)?;
        if extension.name != id {
            return Err(format!(
                "its package name changed to '{}'; unload it and load the folder again",
                extension.name
            ));
        }
        let prefix = format!("{}:", folder.display());
        let duplicate = format!("{id}:");
        self.errors
            .retain(|error| !error.starts_with(&prefix) && !error.starts_with(&duplicate));
        self.extensions.insert(id.to_owned(), extension);
        Ok(())
    }

    pub fn unpacked_target(&self, path: &Path) -> Result<Unpacked, String> {
        let (extension, folder) = self.checked_unpacked(path)?;
        let new_source = self.unpacked.get(&extension.name) != Some(&folder);
        Ok(Unpacked {
            name: extension.name,
            new_source,
        })
    }

    fn checked_unpacked(&self, path: &Path) -> Result<(Extension, PathBuf), String> {
        let folder = canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let extension = Self::unpacked_extension(&folder)?;
        if self.extensions.contains_key(&extension.name) {
            return Err("an extension with this name is already loaded".into());
        }
        if let Some((loaded, _)) = self
            .unpacked
            .iter()
            .find(|(name, known)| **known == folder && **name != extension.name)
        {
            return Err(format!(
                "this folder is already loaded as '{loaded}'; unload it first"
            ));
        }
        Ok((extension, folder))
    }

    pub fn load_unpacked(&mut self, path: &Path) -> Result<Unpacked, String> {
        let (extension, folder) = self.checked_unpacked(path)?;
        self.register_unpacked(extension, folder)
    }

    pub fn load_unpacked_as(
        &mut self,
        path: &Path,
        expected: &Unpacked,
    ) -> Result<Unpacked, String> {
        let (extension, folder) = self.checked_unpacked(path)?;
        let new_source = self.unpacked.get(&extension.name) != Some(&folder);
        if extension.name != expected.name || new_source != expected.new_source {
            return Err("the folder changed while it was loading; load it again".into());
        }
        self.register_unpacked(extension, folder)
    }

    fn register_unpacked(
        &mut self,
        extension: Extension,
        folder: PathBuf,
    ) -> Result<Unpacked, String> {
        let name = extension.name.clone();
        let new_source = self.unpacked.get(&name) != Some(&folder);
        if new_source && self.enabled.contains(&name) {
            let mut active = self.enabled.clone();
            active.remove(&name);
            self.save_enabled(active)?;
        }
        let mut folders = self.unpacked.clone();
        folders.insert(name.clone(), folder);
        storage::write(
            &self.profile.join("extension-folders.json"),
            &serde_json::json!(folders),
        )?;
        self.unpacked = folders;
        self.forget_preference_error("extension-folders.json");
        self.extensions.insert(name.clone(), extension);
        Ok(Unpacked { name, new_source })
    }

    pub fn is_unpacked(&self, id: &str) -> bool {
        self.unpacked.contains_key(id)
    }

    pub fn source_folder(&self, id: &str) -> Option<&Path> {
        self.unpacked.get(id).map(PathBuf::as_path)
    }

    pub fn enabled(&self, id: &str) -> Option<&Extension> {
        self.extensions
            .get(id)
            .filter(|_| self.enabled.contains(id))
    }

    pub fn active(&self) -> impl Iterator<Item = &Extension> {
        self.extensions
            .values()
            .filter(|extension| self.enabled.contains(&extension.name))
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        let unloaded_folder = !enabled && self.unpacked.contains_key(id);
        if !self.extensions.contains_key(id) && !unloaded_folder {
            return Err("extension is not installed".into());
        }
        let mut active = self.enabled.clone();
        if enabled {
            active.insert(id.into());
        } else {
            active.remove(id);
        }
        self.save_enabled(active)
    }

    fn save_enabled(&mut self, active: BTreeSet<String>) -> Result<(), String> {
        storage::write(
            &self.profile.join("extension-enabled.json"),
            &serde_json::json!(active),
        )?;
        self.enabled = active;
        self.forget_preference_error("extension-enabled.json");
        Ok(())
    }

    pub fn marketplaces(&self) -> Vec<Marketplace> {
        std::iter::once(Marketplace::official())
            .chain(self.sources.marketplaces.iter().cloned())
            .collect()
    }

    pub fn has_marketplace(&self, marketplace: &Marketplace) -> bool {
        marketplace.is_official() || self.sources.marketplaces.contains(marketplace)
    }

    pub fn add_marketplace(&mut self, marketplace: Marketplace) -> Result<(), String> {
        if self.has_marketplace(&marketplace) {
            return Err(format!("{marketplace} is already added"));
        }
        let mut sources = self.sources.clone();
        sources.marketplaces.push(marketplace);
        self.save_sources(sources)
    }

    pub fn remove_marketplace(&mut self, marketplace: &Marketplace) -> Result<(), String> {
        if marketplace.is_official() {
            return Err("the official marketplace can't be removed".into());
        }
        if !self.sources.marketplaces.contains(marketplace) {
            return Err(format!("{marketplace} is not added"));
        }
        let mut sources = self.sources.clone();
        sources.marketplaces.retain(|added| added != marketplace);
        self.save_sources(sources)
    }

    pub fn source(&self, id: &str) -> Marketplace {
        self.sources.installed.get(id).cloned().unwrap_or_default()
    }

    pub fn set_source(&mut self, id: &str, marketplace: &Marketplace) -> Result<(), String> {
        if self.sources.installed.get(id) == Some(marketplace)
            || (marketplace.is_official() && !self.sources.installed.contains_key(id))
        {
            return Ok(());
        }
        let mut sources = self.sources.clone();
        if marketplace.is_official() {
            sources.installed.remove(id);
        } else {
            sources.installed.insert(id.to_owned(), marketplace.clone());
        }
        self.save_sources(sources)
    }

    fn save_sources(&mut self, sources: sources::Sources) -> Result<(), String> {
        storage::write(
            &self.profile.join(SOURCES),
            &serde_json::to_value(&sources).map_err(|error| error.to_string())?,
        )?;
        self.sources = sources;
        self.forget_preference_error(SOURCES);
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        self.set_enabled(id, false)?;
        if let Some(folder) = self.unpacked.get(id).cloned() {
            let mut folders = self.unpacked.clone();
            folders.remove(id);
            storage::write(
                &self.profile.join("extension-folders.json"),
                &serde_json::json!(folders),
            )?;
            self.unpacked = folders;
            self.forget_preference_error("extension-folders.json");
            let prefix = format!("{}:", folder.display());
            let duplicate = format!("{id}:");
            self.errors
                .retain(|error| !error.starts_with(&prefix) && !error.starts_with(&duplicate));
        } else {
            match std::fs::remove_dir_all(self.directory().join(id)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            self.extensions.remove(id);
            self.set_source(id, &Marketplace::official())?;
        }
        self.extensions.remove(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
