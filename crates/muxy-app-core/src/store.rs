mod logos;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use muxy_core::files::{FileId, private_file, replace_file, sync_directory};
use muxy_core::sync::Unpoison;

use crate::{AppError, AppState};

pub fn default_path() -> Result<PathBuf, AppError> {
    muxy_core::dirs::muxy_dir()
        .map(|directory| directory.join("desktop-state.json"))
        .map_err(|source| AppError::Io {
            path: PathBuf::from("Muxy state directory"),
            source,
        })
}

pub fn load(path: impl AsRef<Path>) -> Result<AppState, AppError> {
    let path = path.as_ref();
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if path
                .file_name()
                .is_some_and(|name| name == "desktop-state.json")
                && path
                    .with_file_name("state.json")
                    .try_exists()
                    .map_err(|source| AppError::Io {
                        path: path.into(),
                        source,
                    })?
            {
                return load(path.with_file_name("state.json"));
            }
            return AppState::bootstrap();
        }
        Err(source) => {
            return Err(AppError::Io {
                path: path.into(),
                source,
            });
        }
    };
    let mut state: AppState = serde_json::from_slice(&bytes).map_err(|source| AppError::Json {
        path: path.into(),
        source,
    })?;
    logos::read(&logos::folder(path), &mut state);
    Ok(state)
}

static UNSYNCED: AtomicBool = AtomicBool::new(false);

pub fn save(path: impl AsRef<Path>, state: &AppState) -> Result<(), AppError> {
    Writer::default().write(path.as_ref(), 0, state).map(|_| ())
}

#[derive(Debug, Default)]
pub struct Writer(Mutex<Written>);

#[derive(Debug, Default)]
struct Written {
    revision: u64,
    logos: logos::Logos,
}

impl Writer {
    pub fn write(&self, path: &Path, revision: u64, state: &AppState) -> Result<bool, AppError> {
        let mut written = self.0.lock().unpoison();
        if revision < written.revision {
            return Ok(false);
        }
        written.revision = revision;
        let mut state = state.clone();
        let used = written.logos.write(&logos::folder(path), &mut state)?;
        let bytes = encode(path, &state)?;
        if UNSYNCED.load(Ordering::Acquire) || fs::read(path).ok().as_ref() != Some(&bytes) {
            write(path, &bytes)?;
        }
        written.logos.remove_unused(used);
        Ok(true)
    }
}

fn encode(path: &Path, state: &AppState) -> Result<Vec<u8>, AppError> {
    let mut bytes = serde_json::to_vec_pretty(state).map_err(|source| AppError::Json {
        path: path.into(),
        source,
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    replace(path, bytes)?;
    sync_directory(path.parent().unwrap_or_else(|| Path::new("."))).map_err(|source| {
        UNSYNCED.store(true, Ordering::Release);
        AppError::Io {
            path: path.into(),
            source,
        }
    })?;
    UNSYNCED.store(false, Ordering::Release);
    Ok(())
}

fn replace(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let mut file = open_temporary(&temporary).map_err(|source| AppError::Io {
        path: temporary.clone(),
        source,
    })?;
    file.set_len(0)
        .and_then(|()| file.write_all(bytes))
        .and_then(|()| file.sync_all())
        .and_then(|()| replace_file(&temporary, path))
        .map_err(|source| {
            let _ = fs::remove_file(&temporary);
            AppError::Io {
                path: path.into(),
                source,
            }
        })
}

fn open_temporary(path: &Path) -> io::Result<File> {
    let file = private_file()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock()?;
    if FileId::of(&file)? != FileId::of_path(path)? {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "temporary state file was replaced by another writer",
        ));
    }
    Ok(file)
}
