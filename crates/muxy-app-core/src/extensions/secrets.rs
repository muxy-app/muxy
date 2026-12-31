use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

const MAX_KEY_CHARACTERS: usize = 256;
const MAX_SECRET_KEYS: usize = 100;
pub const MAX_SECRET_BYTES: usize = 2560;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope<'a> {
    Extension(&'a str),
}

impl Scope<'_> {
    fn service(self, profile: &str) -> String {
        match self {
            Self::Extension(name) => format!("{profile}/extension/{name}"),
        }
    }

    fn index_file(self, root: &Path) -> PathBuf {
        match self {
            Self::Extension(name) => super::storage::data_file(&root.join("extension"), name),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum VaultError {
    Unavailable(String),
    Declined(String),
    Failed(String),
}

impl VaultError {
    fn message(self) -> String {
        match self {
            Self::Unavailable(detail) => format!(
                "No system keyring is available to keep secrets ({detail}). On Linux, start a Secret Service keyring such as GNOME Keyring or KWallet."
            ),
            Self::Declined(detail) | Self::Failed(detail) => detail,
        }
    }
}

pub trait Vault: Send {
    fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError>;
    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError>;
    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError>;
}

pub struct Secrets {
    profile: String,
    root: PathBuf,
    vault: Box<dyn Vault>,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Secrets")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

impl Secrets {
    pub fn new(profile: &Path, vault: Box<dyn Vault>) -> Self {
        let _ = std::fs::create_dir_all(profile);
        Self {
            profile: std::fs::canonicalize(profile)
                .unwrap_or_else(|_| profile.to_owned())
                .to_string_lossy()
                .into_owned(),
            root: profile.join("secrets"),
            vault,
        }
    }

    pub fn call(&self, extension: &str, verb: &str, args: &Value) -> Result<Value, String> {
        let scope = Scope::Extension(extension);
        let key = args["key"].as_str().ok_or("missing argument 'key'")?;
        if key.is_empty() {
            return Err("secret key must not be empty".into());
        }
        if key.chars().count() > MAX_KEY_CHARACTERS {
            return Err(format!(
                "secret key exceeds {MAX_KEY_CHARACTERS} characters"
            ));
        }
        if key.chars().any(char::is_control) {
            return Err("secret key must not contain control characters".into());
        }
        match verb {
            "secrets.get" => self.get(scope, key),
            "secrets.set" => {
                let value = args["value"]
                    .as_str()
                    .ok_or("secrets.set requires a string value")?;
                self.set(scope, key, value).map(|()| Value::Null)
            }
            "secrets.delete" => self.delete(scope, key).map(|()| Value::Null),
            _ => Err("unsupported secrets operation".into()),
        }
    }

    pub fn forget(&self, scope: Scope<'_>) -> Result<(), String> {
        let mut keys = self.keys(scope)?;
        let service = scope.service(&self.profile);
        let mut failure = None;
        keys.retain(|key| match self.vault.delete(&service, key) {
            Ok(()) => false,
            Err(error) => {
                failure.get_or_insert(error);
                true
            }
        });
        self.save_keys(scope, &keys)?;
        failure.map_or(Ok(()), |error| Err(error.message()))
    }

    fn get(&self, scope: Scope<'_>, key: &str) -> Result<Value, String> {
        let secret = self
            .vault
            .get(&scope.service(&self.profile), key)
            .map_err(VaultError::message)?;
        secret.map_or(Ok(Value::Null), |bytes| {
            String::from_utf8(bytes)
                .map(Value::String)
                .map_err(|_| "the saved secret is not valid text".into())
        })
    }

    fn set(&self, scope: Scope<'_>, key: &str, value: &str) -> Result<(), String> {
        if value.len() > MAX_SECRET_BYTES {
            return Err(format!("secret value exceeds {MAX_SECRET_BYTES} bytes"));
        }
        let mut keys = self.keys(scope)?;
        if keys.len() >= MAX_SECRET_KEYS && !keys.contains(key) {
            return Err(format!(
                "an extension can keep at most {MAX_SECRET_KEYS} secrets"
            ));
        }
        let added = keys.insert(key.to_owned());
        if added {
            self.save_keys(scope, &keys)?;
        }
        let saved = self
            .vault
            .set(&scope.service(&self.profile), key, value.as_bytes());
        if added
            && matches!(
                saved,
                Err(VaultError::Unavailable(_) | VaultError::Declined(_))
            )
        {
            keys.remove(key);
            self.save_keys(scope, &keys)?;
        }
        saved.map_err(VaultError::message)
    }

    fn delete(&self, scope: Scope<'_>, key: &str) -> Result<(), String> {
        let mut keys = self.keys(scope)?;
        self.vault
            .delete(&scope.service(&self.profile), key)
            .map_err(VaultError::message)?;
        if keys.remove(key) {
            self.save_keys(scope, &keys)?;
        }
        Ok(())
    }

    fn keys(&self, scope: Scope<'_>) -> Result<BTreeSet<String>, String> {
        let path = scope.index_file(&self.root);
        let damaged = |error: &dyn std::fmt::Display| {
            format!(
                "the list of saved secret names for this extension is damaged ({error}); remove {} to continue, but the secrets it listed will stay in the keyring",
                path.display()
            )
        };
        match super::storage::read(&path) {
            Ok(value) => serde_json::from_value(value).map_err(|error| damaged(&error)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(error) => Err(damaged(&error)),
        }
    }

    fn save_keys(&self, scope: Scope<'_>, keys: &BTreeSet<String>) -> Result<(), String> {
        let path = scope.index_file(&self.root);
        if keys.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(error.to_string())
                }
                _ => Ok(()),
            };
        }
        super::storage::write_private(&path, &serde_json::json!(keys))
    }
}
