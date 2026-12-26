use std::path::Path;

use muxy_core::tr;

use super::Result;

pub(super) fn lock(directory: &Path) -> Result<muxy_core::file_lock::FileLock> {
    Ok(muxy_client::local::bundle::lock_replacement(directory)?)
}

pub(super) struct Failure {
    pub(super) error: Box<dyn std::error::Error + Send + Sync>,
    pub(super) unchanged: bool,
}

pub(super) fn replace_and_restart(
    current: &Path,
    next: &Path,
    restart: impl FnOnce() -> Result<()>,
) -> std::result::Result<(), Failure> {
    swap(current, next).map_err(|error| Failure {
        error: error.into(),
        unchanged: true,
    })?;
    let Err(error) = restart() else {
        return Ok(());
    };
    if let Err(rollback) = swap(current, next) {
        return Err(Failure {
            error: tr!(
                "Could not install update (%@) or restore the previous app (%@). The previous app is at %@",
                error.to_string(),
                rollback.to_string(),
                next.display().to_string()
            )
            .to_string()
            .into(),
            unchanged: false,
        });
    }
    Err(Failure {
        error: tr!(
            "Could not restart %@; the previous app was restored: %@",
            muxy_core::release::Channel::current().app_name(),
            error.to_string()
        )
        .to_string()
        .into(),
        unchanged: true,
    })
}

fn swap(current: &Path, next: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        current,
        CWD,
        next,
        RenameFlags::EXCHANGE,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(directory: &Path) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
        let (current, next) = (directory.join("Muxy.app"), directory.join("next/Muxy.app"));
        for (app, version) in [(&current, "old"), (&next, "new")] {
            std::fs::create_dir_all(app)?;
            std::fs::write(app.join("version"), version)?;
        }
        Ok((current, next))
    }

    #[test]
    fn replacement_keeps_the_old_app_under_its_own_name() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let (current, next) = apps(directory.path())?;
        assert!(replace_and_restart(&current, &next, || Ok(())).is_ok());
        assert_eq!(std::fs::read(current.join("version"))?, b"new");
        assert_eq!(std::fs::read(next.join("version"))?, b"old");
        Ok(())
    }

    #[test]
    fn a_failed_restart_restores_both_apps() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let (current, next) = apps(directory.path())?;
        assert!(replace_and_restart(&current, &next, || Err("spawn failed".into())).is_err());
        assert_eq!(std::fs::read(current.join("version"))?, b"old");
        assert_eq!(std::fs::read(next.join("version"))?, b"new");
        Ok(())
    }

    #[test]
    fn a_failed_replacement_or_rollback_leaves_an_installed_app() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let (current, next) = apps(directory.path())?;
        assert!(replace_and_restart(&current, &directory.path().join("gone"), || Ok(())).is_err());
        assert_eq!(std::fs::read(current.join("version"))?, b"old");
        let moved = directory.path().join("moved.app");
        assert!(
            replace_and_restart(&current, &next, || {
                std::fs::rename(&next, &moved)?;
                Err("spawn failed".into())
            })
            .is_err()
        );
        assert_eq!(std::fs::read(current.join("version"))?, b"new");
        assert_eq!(std::fs::read(moved.join("version"))?, b"old");
        Ok(())
    }
}
