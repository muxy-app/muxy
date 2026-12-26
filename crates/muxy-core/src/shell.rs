use std::ffi::{CStr, OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[cfg(target_vendor = "apple")]
const FALLBACK: &str = "/bin/zsh";
#[cfg(not(target_vendor = "apple"))]
const FALLBACK: &str = "/bin/sh";

const ENTRY_LIMIT: usize = 1024 * 1024;

const REFUSES_LOGIN: [&str; 2] = ["nologin", "false"];

pub fn user_shell() -> PathBuf {
    user_shell_with(std::env::var_os("SHELL"))
}

fn user_shell_with(inherited: Option<OsString>) -> PathBuf {
    resolve([account_shell(), inherited])
}

fn resolve(candidates: [Option<OsString>; 2]) -> PathBuf {
    candidates
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .find(|shell| usable(shell))
        .unwrap_or_else(|| PathBuf::from(FALLBACK))
}

fn usable(shell: &Path) -> bool {
    shell.is_absolute()
        && !shell
            .file_name()
            .is_some_and(|name| REFUSES_LOGIN.iter().any(|refused| name == *refused))
        && is_executable(shell)
}

fn is_executable(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

#[allow(
    unsafe_code,
    reason = "getpwuid_r reads the login shell from the user database"
)]
fn account_shell() -> Option<OsString> {
    let uid = rustix::process::getuid().as_raw();
    let mut size = 1024;
    loop {
        let mut buffer: Vec<libc::c_char> = vec![0; size];
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                entry.as_mut_ptr(),
                buffer.as_mut_ptr(),
                buffer.len(),
                &raw mut found,
            )
        };
        if status == libc::ERANGE && size < ENTRY_LIMIT {
            size *= 2;
            continue;
        }
        if status != 0 || found.is_null() {
            return None;
        }
        let shell = unsafe { (*found).pw_shell };
        if shell.is_null() {
            return None;
        }
        let shell = unsafe { CStr::from_ptr(shell) }.to_bytes();
        return (!shell.is_empty()).then(|| OsStr::from_bytes(shell).to_owned());
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "Tests fail immediately on fixture errors"
    )]
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    use super::*;

    fn file(directory: &Path, name: &str, mode: u32) -> OsString {
        let path = directory.join(name);
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path.into_os_string()
    }

    #[test]
    fn the_account_shell_wins_then_shell_then_the_fallback() {
        let directory = tempfile::tempdir().unwrap();
        let account = file(directory.path(), "fish", 0o755);
        let inherited = file(directory.path(), "zsh", 0o755);
        let plain = file(directory.path(), "plain", 0o644);
        let nologin = file(directory.path(), "nologin", 0o755);
        let refused = file(directory.path(), "false", 0o755);
        let fallback = PathBuf::from(FALLBACK);

        assert_eq!(
            resolve([Some(account.clone()), Some(inherited.clone())]),
            PathBuf::from(account)
        );
        for unusable in [
            None,
            Some(OsString::new()),
            Some("fish".into()),
            Some(plain),
            Some(nologin),
            Some(refused),
            Some(directory.path().into()),
            Some(directory.path().join("missing").into()),
        ] {
            assert_eq!(
                resolve([unusable.clone(), Some(inherited.clone())]),
                PathBuf::from(&inherited)
            );
            assert_eq!(resolve([unusable.clone(), unusable]), fallback);
        }
    }

    #[test]
    fn the_user_database_wins_over_an_inherited_shell() {
        let directory = tempfile::tempdir().unwrap();
        let inherited = file(directory.path(), "zsh", 0o755);
        let expected = account_shell()
            .map(PathBuf::from)
            .filter(|shell| usable(shell))
            .unwrap_or_else(|| PathBuf::from(&inherited));
        assert_eq!(user_shell_with(Some(inherited)), expected);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_falls_back_to_sh() {
        assert_eq!(resolve([None, None]), Path::new("/bin/sh"));
    }

    #[cfg(target_vendor = "apple")]
    fn database_entry() -> Vec<u8> {
        Command::new("id").arg("-P").output().unwrap().stdout
    }

    #[cfg(target_os = "linux")]
    fn database_entry() -> Vec<u8> {
        let uid = rustix::process::getuid().as_raw().to_string();
        Command::new("getent")
            .args(["passwd", &uid])
            .output()
            .unwrap()
            .stdout
    }

    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    #[test]
    fn reads_the_login_shell_from_the_user_database() {
        let entry = database_entry();
        let expected = entry
            .trim_ascii_end()
            .rsplit(|byte| *byte == b':')
            .next()
            .filter(|shell| !shell.is_empty())
            .map(|shell| OsStr::from_bytes(shell).to_owned());
        assert_eq!(account_shell(), expected);
    }
}
