use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use muxy_core::files::{private_dir, sync_directory};

use super::replace;
use crate::{AppError, AppState};

const FOLDER: &str = "project-logos";

pub(super) fn folder(state: &Path) -> PathBuf {
    state.with_file_name(FOLDER)
}

pub(super) fn read(folder: &Path, state: &mut AppState) {
    for (logo, hash) in state.logos_mut() {
        if logo.is_none() {
            *logo = hash.as_deref().and_then(|hash| open(folder, hash));
        }
        if logo.is_some() || hash.as_deref().is_some_and(|hash| !is_hash(hash)) {
            *hash = None;
        }
    }
}

fn open(folder: &Path, hash: &str) -> Option<Arc<[u8]>> {
    let path = file(folder, hash);
    if !is_hash(hash) || !fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    muxy_core::sha256::matches(&muxy_core::sha256::digest(&bytes), hash).then(|| bytes.into())
}

fn is_hash(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn file(folder: &Path, hash: &str) -> PathBuf {
    folder.join(format!("{hash}.png"))
}

#[derive(Debug, Default)]
pub(super) struct Logos {
    folder: PathBuf,
    stored: Vec<(Arc<[u8]>, String)>,
    kept: Option<BTreeSet<String>>,
}

impl Logos {
    pub(super) fn write(
        &mut self,
        folder: &Path,
        state: &mut AppState,
    ) -> Result<BTreeSet<String>, AppError> {
        if self.folder != folder {
            *self = Self {
                folder: folder.into(),
                ..Self::default()
            };
        }
        let mut used = BTreeSet::new();
        let mut stored: Vec<(Arc<[u8]>, String)> = Vec::new();
        let mut unsynced = false;
        for (slot, hash) in state.logos_mut() {
            if let Some(logo) = slot.take() {
                let known = named(&stored, &logo).or_else(|| {
                    let name = named(&self.stored, &logo)?;
                    file(folder, &name).is_file().then_some(name)
                });
                *hash = known.or_else(|| {
                    let written = self.store(&logo).ok();
                    unsynced |= written.is_some();
                    written
                });
                if let Some(name) = hash {
                    if named(&stored, &logo).is_none() {
                        stored.push((logo, name.clone()));
                    }
                } else {
                    *slot = Some(logo);
                }
            }
            used.extend(hash.clone());
        }
        if unsynced {
            for directory in [Some(folder), folder.parent()].into_iter().flatten() {
                sync_directory(directory).map_err(|source| AppError::Io {
                    path: directory.into(),
                    source,
                })?;
            }
        }
        self.stored = stored;
        Ok(used)
    }

    fn store(&mut self, logo: &[u8]) -> Result<String, AppError> {
        let hash = muxy_core::hex::encode(&muxy_core::sha256::digest(logo));
        let path = file(&self.folder, &hash);
        if fs::read(&path).is_ok_and(|saved| saved == logo) {
            return Ok(hash);
        }
        self.kept = None;
        private_dir(&self.folder).map_err(|source| AppError::Io {
            path: self.folder.clone(),
            source,
        })?;
        replace(&path, logo)?;
        Ok(hash)
    }

    pub(super) fn remove_unused(&mut self, used: BTreeSet<String>) {
        if self.kept.as_ref() == Some(&used) {
            return;
        }
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let unused = name
                .to_str()
                .and_then(|name| {
                    name.strip_suffix(".tmp")
                        .unwrap_or(name)
                        .strip_suffix(".png")
                })
                .is_some_and(|hash| is_hash(hash) && !used.contains(hash));
            if unused {
                let _ = fs::remove_file(entry.path());
            }
        }
        self.kept = Some(used);
    }
}

fn named(logos: &[(Arc<[u8]>, String)], logo: &Arc<[u8]>) -> Option<String> {
    logos
        .iter()
        .find(|(known, _)| Arc::ptr_eq(known, logo) || known == logo)
        .map(|(_, name)| name.clone())
}
