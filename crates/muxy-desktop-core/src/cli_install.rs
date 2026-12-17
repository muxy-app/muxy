#[cfg(unix)]
use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, symlink};
use std::path::{Path, PathBuf};

use muxy_core::{capability::Capability, tr};
pub const CAPABILITY: Capability = Capability::of(cfg!(unix));

pub fn installation_message(
    result: io::Result<PathBuf>,
) -> (std::borrow::Cow<'static, str>, String) {
    match result {
        Ok(path) => {
            let on_path = std::env::var_os("PATH").is_some_and(|value| {
                std::env::split_paths(&value).any(|entry| Some(entry.as_path()) == path.parent())
            });
            let guidance = if on_path {
                tr!("Run muxy --help in your terminal.")
            } else {
                tr!(
                    "Add ~/.local/bin to your PATH. For this shell, run:\nexport PATH=\"$HOME/.local/bin:$PATH\""
                )
            };
            (
                tr!("Command Line Tool Installed"),
                tr!("Installed %@.\n\n%@", path.display().to_string(), &guidance).to_string(),
            )
        }
        Err(error) => (
            tr!("Could Not Install Command Line Tool"),
            error.to_string(),
        ),
    }
}

#[cfg(windows)]
pub fn install() -> io::Result<PathBuf> {
    Err(unsupported())
}

#[cfg(windows)]
pub fn installed_tool(_: &Path) -> io::Result<PathBuf> {
    Err(unsupported())
}

#[cfg(windows)]
fn unsupported() -> io::Error {
    io::Error::other(
        muxy_core::capability::Feature::CommandLineTool
            .unsupported_reason()
            .into_owned(),
    )
}

#[cfg(unix)]
fn problem(message: std::borrow::Cow<'static, str>) -> io::Error {
    io::Error::other(message.into_owned())
}

#[cfg(unix)]
fn changed() -> io::Error {
    problem(tr!(
        "The installed app changed. Reopen it before installing the command line tool."
    ))
}

#[cfg(unix)]
pub fn install() -> io::Result<PathBuf> {
    let executable = muxy_core::executable::current_path()?;
    let target = installed_tool(&executable)?;
    for executable in [&target, &target.with_file_name("muxy-server")] {
        if crate::server::read_build_info(executable)? != muxy_protocol::BuildInfo::current() {
            return Err(changed());
        }
    }
    let home = std::env::home_dir().ok_or_else(|| problem(tr!("Home directory unavailable")))?;
    let destination = home.join(".local/bin/muxy");
    if target != destination {
        install_link(&target, &destination)?;
    }
    Ok(destination)
}

#[cfg(unix)]
fn is_desktop_app(executable: &Path) -> bool {
    matches!(
        executable.file_name().and_then(|v| v.to_str()),
        Some("muxy-app" | "muxy-next")
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn installed_tool(executable: &Path) -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(root) = muxy_core::bundle::linux_root(executable) {
        let current = root.join("current");
        if !is_desktop_app(executable)
            || current
                .join(executable.file_name().ok_or_else(changed)?)
                .canonicalize()?
                != executable
        {
            return Err(changed());
        }
        return Ok(current.join("muxy"));
    }
    let app_name = muxy_core::release::Channel::current().app_name();
    let temporary = [Path::new("/tmp"), Path::new("/var/tmp")]
        .into_iter()
        .chain([std::env::temp_dir().as_path()])
        .any(|folder| executable.starts_with(folder));
    if temporary || !is_desktop_app(executable) {
        return Err(problem(tr!(
            "Install %@ and open it from there before installing its command line tool.",
            app_name
        )));
    }
    Ok(executable.with_file_name("muxy"))
}

#[cfg(target_os = "macos")]
pub fn installed_tool(executable: &Path) -> io::Result<PathBuf> {
    let app_name = muxy_core::release::Channel::current().app_name();
    let bundle = executable
        .ancestors()
        .nth(3)
        .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
        .ok_or_else(|| {
            problem(tr!(
                "Install and open %@.app before installing its command line tool.",
                app_name
            ))
        })?;
    if !is_desktop_app(executable)
        || executable.parent() != Some(bundle.join("Contents/MacOS").as_path())
        || bundle.starts_with("/Volumes")
        || bundle.starts_with("/tmp")
        || bundle.starts_with("/private/tmp")
        || bundle.starts_with("/private/var/folders")
        || bundle.components().any(|part| {
            part.as_os_str() == "AppTranslocation"
                || part
                    .as_os_str()
                    .to_string_lossy()
                    .starts_with(".muxy-beta-update-")
        })
        || bundle.ends_with("previous.app")
    {
        return Err(problem(tr!(
            "Move %@.app to Applications and reopen it before installing its command line tool.",
            app_name
        )));
    }
    Ok(bundle.join("Contents/MacOS/muxy"))
}

#[cfg(unix)]
fn install_link(target: &Path, destination: &Path) -> io::Result<()> {
    if !target.is_absolute() || !target.is_file() {
        return Err(problem(tr!("Bundled muxy executable is missing")));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| problem(tr!("Missing installation directory")))?;
    fs::create_dir_all(parent)?;
    let _lock = muxy_client::local::try_lock(&parent.join(".muxy-cli-install.lock")).map_err(
        muxy_core::file_lock::busy(tr!(
            "Another installation of the muxy command is in progress"
        )),
    )?;
    let receipt = parent.join(".muxy-cli-link.json");
    let managed: Vec<Vec<u8>> = match fs::read(&receipt) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let name = destination.display().to_string();
    let existing = match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.is_symlink() => {
            let previous = fs::read_link(destination)?;
            if previous != target
                && !managed
                    .iter()
                    .any(|value| value == previous.as_os_str().as_bytes())
            {
                return Err(problem(tr!(
                    "%@ is an unrelated link; move it before installing Muxy.",
                    name
                )));
            }
            Some((metadata.dev(), metadata.ino(), previous))
        }
        Ok(_) => {
            return Err(problem(tr!(
                "%@ already exists; move it before installing Muxy.",
                name
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let staging = tempfile::Builder::new()
        .prefix(".muxy-link-")
        .tempdir_in(parent)?;
    let link = staging.path().join("muxy");
    symlink(target, &link)?;
    let mut targets = vec![target.as_os_str().as_bytes().to_vec()];
    if let Some((_, _, previous)) = &existing {
        targets.push(previous.as_os_str().as_bytes().to_vec());
    }
    let record = staging.path().join("receipt");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&record)?;
    serde_json::to_writer(&mut file, &targets)?;
    file.sync_all()?;
    let unchanged = match (fs::symlink_metadata(destination), &existing) {
        (Err(error), None) => error.kind() == io::ErrorKind::NotFound,
        (Ok(metadata), Some((device, inode, _))) => {
            (metadata.dev(), metadata.ino()) == (*device, *inode)
        }
        _ => false,
    };
    if !unchanged {
        return Err(problem(tr!(
            "The command path changed during installation; try again."
        )));
    }
    fs::rename(&record, receipt)?;
    fs::rename(link, destination)?;
    fs::File::open(parent)?.sync_all()
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    #[test]
    fn installs_repairs_managed_links_and_refuses_unrelated_paths() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let target = root.path().join("App With Spaces/muxy");
        fs::create_dir(target.parent().ok_or_else(|| io::Error::other("parent"))?)?;
        fs::write(&target, b"executable")?;
        let destination = root.path().join("bin/muxy");
        install_link(&target, &destination)?;
        assert_eq!(fs::read_link(&destination)?, target);
        install_link(&target, &destination)?;
        let next = root.path().join("moved-muxy");
        fs::rename(&target, &next)?;
        install_link(&next, &destination)?;
        assert_eq!(fs::read_link(&destination)?, next);
        fs::remove_file(&destination)?;
        symlink("/usr/bin/false", &destination)?;
        assert!(install_link(&next, &destination).is_err());
        assert_eq!(
            fs::read_link(&destination)?,
            PathBuf::from("/usr/bin/false")
        );
        fs::remove_file(&destination)?;
        fs::write(&destination, b"unrelated")?;
        assert!(install_link(&next, &destination).is_err());
        assert_eq!(fs::read(&destination)?, b"unrelated");
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_tool_is_found_beside_an_installed_app_wherever_that_is() -> io::Result<()> {
        for folder in ["/usr/bin", "/opt/Muxy App/bin", "/home/me/.local/bin"] {
            let folder = Path::new(folder);
            assert_eq!(
                installed_tool(&folder.join("muxy-next"))?,
                folder.join("muxy")
            );
            assert_eq!(
                installed_tool(&folder.join("muxy-app"))?,
                folder.join("muxy")
            );
        }
        for running in [
            "/tmp/.mount_Muxy12/usr/bin/muxy-next",
            "/tmp/.mount_Muxy12/usr/bin/muxy-app",
            "/var/tmp/build/muxy-app",
            "/usr/bin/muxy",
        ] {
            assert!(installed_tool(Path::new(running)).is_err(), "{running}");
        }
        assert!(installed_tool(&std::env::temp_dir().join("muxy-app")).is_err());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn both_desktops_require_a_stationary_bundle_for_cli_installation() -> io::Result<()> {
        for app in ["muxy-app", "muxy-next"] {
            let path = Path::new("Muxy.app/Contents/MacOS").join(app);
            let installed = Path::new("/Applications").join(&path);
            assert_eq!(
                installed_tool(&installed)?,
                installed.with_file_name("muxy")
            );
            for root in [
                "/Volumes/Muxy",
                "/private/tmp",
                "/Users/me/AppTranslocation",
            ] {
                assert!(installed_tool(&Path::new(root).join(&path)).is_err());
            }
            assert!(installed_tool(&Path::new("/usr/bin").join(app)).is_err());
        }
        Ok(())
    }
}
