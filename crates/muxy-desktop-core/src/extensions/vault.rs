use muxy_app_core::extensions::{Vault, VaultError};

#[derive(Debug, Default)]
pub struct SystemVault;

#[cfg(target_os = "macos")]
impl Vault for SystemVault {
    fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError> {
        match security_framework::passwords::get_generic_password(service, account) {
            Ok(secret) => Ok(Some(secret)),
            Err(error) if missing(error) => Ok(None),
            Err(error) => Err(keychain(error)),
        }
    }

    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
        security_framework::passwords::set_generic_password(service, account, secret)
            .map_err(keychain)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
        match security_framework::passwords::delete_generic_password(service, account) {
            Err(error) if !missing(error) => Err(keychain(error)),
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
fn missing(error: security_framework::base::Error) -> bool {
    const ITEM_NOT_FOUND: i32 = -25300;
    error.code() == ITEM_NOT_FOUND
}

#[cfg(target_os = "macos")]
fn keychain(error: security_framework::base::Error) -> VaultError {
    VaultError::Failed(format!("the Keychain refused the request: {error}"))
}

#[cfg(target_os = "linux")]
impl SystemVault {
    fn collection() -> Result<oo7::dbus::Collection, VaultError> {
        futures_lite::future::block_on(async {
            let service = oo7::dbus::Service::new()
                .await
                .map_err(|error| VaultError::Unavailable(error.to_string()))?;
            let collection = service
                .default_collection()
                .await
                .map_err(|error| declined(&error))?;
            if collection
                .is_locked()
                .await
                .map_err(|error| declined(&error))?
            {
                collection
                    .unlock(None)
                    .await
                    .map_err(|error| declined(&error))?;
            }
            Ok(collection)
        })
    }

    fn items(service: &str, account: &str) -> Result<Vec<oo7::dbus::Item>, VaultError> {
        let collection = Self::collection()?;
        futures_lite::future::block_on(
            collection.search_items(&[("muxy-service", service), ("muxy-account", account)]),
        )
        .map_err(|error| secret_service(&error))
    }
}

#[cfg(target_os = "linux")]
fn secret_service(error: &oo7::dbus::Error) -> VaultError {
    VaultError::Failed(format!("the Secret Service refused the request: {error}"))
}

#[cfg(target_os = "linux")]
fn declined(error: &oo7::dbus::Error) -> VaultError {
    VaultError::Declined(format!(
        "the Secret Service could not open the keyring: {error}"
    ))
}

#[cfg(target_os = "linux")]
impl Vault for SystemVault {
    fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError> {
        let Some(item) = Self::items(service, account)?.into_iter().next() else {
            return Ok(None);
        };
        futures_lite::future::block_on(item.secret())
            .map(|secret| Some(secret.as_bytes().to_vec()))
            .map_err(|error| secret_service(&error))
    }

    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
        let collection = Self::collection()?;
        futures_lite::future::block_on(collection.create_item(
            &format!("{service} {account}"),
            &[("muxy-service", service), ("muxy-account", account)],
            secret.to_vec(),
            true,
            None,
        ))
        .map(|_| ())
        .map_err(|error| secret_service(&error))
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
        for item in Self::items(service, account)? {
            futures_lite::future::block_on(item.delete(None))
                .map_err(|error| secret_service(&error))?;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn credential(service: &str, account: &str) -> Result<keyring::Entry, VaultError> {
    keyring::Entry::new_with_target(&windows_target(service, account), service, "Muxy")
        .map_err(|error| credential_manager(&error))
}

#[cfg(any(windows, test))]
fn windows_target(service: &str, account: &str) -> String {
    let hex = |text: &str| {
        text.bytes().fold(String::new(), |mut out, byte| {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
            out
        })
    };
    format!("{}.{}", hex(service), hex(account))
}

#[cfg(windows)]
fn credential_manager(error: &keyring::Error) -> VaultError {
    VaultError::Failed(format!(
        "Windows Credential Manager refused the request: {error}"
    ))
}

#[cfg(windows)]
impl Vault for SystemVault {
    fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError> {
        match credential(service, account)?.get_secret() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(credential_manager(&error)),
        }
    }

    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
        credential(service, account)?
            .set_secret(secret)
            .map_err(|error| credential_manager(&error))
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
        match credential(service, account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(credential_manager(&error)),
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
impl Vault for SystemVault {
    fn get(&self, _: &str, _: &str) -> Result<Option<Vec<u8>>, VaultError> {
        Err(VaultError::Unavailable(
            "this system has no supported keyring".into(),
        ))
    }

    fn set(&self, _: &str, _: &str, _: &[u8]) -> Result<(), VaultError> {
        Err(VaultError::Unavailable(
            "this system has no supported keyring".into(),
        ))
    }

    fn delete(&self, _: &str, _: &str) -> Result<(), VaultError> {
        Err(VaultError::Unavailable(
            "this system has no supported keyring".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::windows_target;

    #[test]
    fn windows_targets_stay_distinct_when_compared_without_case() {
        let targets = [
            windows_target("Muxy/extension/first", "Token"),
            windows_target("Muxy/extension/first", "token"),
            windows_target("Muxy/extension/first", "a.b"),
            windows_target("Muxy/extension/first.a", "b"),
            windows_target("Muxy/extension/first", "x\0.Muxy/extension/second"),
        ];
        for (index, target) in targets.iter().enumerate() {
            assert!(
                target
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'.')
            );
            for other in &targets[index + 1..] {
                assert!(!target.eq_ignore_ascii_case(other), "{target} {other}");
            }
        }
    }
}
