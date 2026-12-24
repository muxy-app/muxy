use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use muxy_core::release::{self, Channel};
use muxy_core::tr;

use super::{Release, Result, client, download, latest, replacement};

pub const CAPABILITY: muxy_core::capability::Capability =
    muxy_core::capability::Capability::Supported;

#[derive(Clone, Debug)]
pub struct Installation {
    bundle: PathBuf,
    team: String,
    retired: PathBuf,
}

#[derive(Clone, Debug)]
pub struct PreparedUpdate {
    pub version: String,
    installation: Installation,
    staging: PathBuf,
    pub build: Option<muxy_protocol::BuildInfo>,
}

impl Installation {
    pub fn detect() -> Result<Self> {
        let app_name = Channel::current().app_name();
        release::Version::current().ok_or_else(|| {
            tr!(
                "Automatic updates require an installed release of %@",
                app_name
            )
            .to_string()
        })?;
        let executable = muxy_core::executable::current_path()?;
        let bundle = executable
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
            .ok_or_else(|| {
                tr!("Automatic updates require an installed %@.app", app_name).to_string()
            })?
            .to_owned();
        if bundle.starts_with("/Volumes")
            || bundle
                .components()
                .any(|part| part.as_os_str() == "AppTranslocation")
        {
            return Err(tr!(
                "Move %@.app to Applications and reopen it before updating",
                app_name
            )
            .to_string()
            .into());
        }
        let details = Command::new("/usr/bin/codesign")
            .args(["--display", "--verbose=4"])
            .arg(&bundle)
            .output()?;
        if !details.status.success() {
            return Err(tr!("The installed app has no valid developer signature")
                .to_string()
                .into());
        }
        let details = String::from_utf8(details.stderr)?;
        let team = details
            .lines()
            .find_map(|line| line.strip_prefix("TeamIdentifier="))
            .filter(|team| {
                team.len() == 10
                    && team
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            })
            .ok_or_else(|| tr!("Automatic updates require a Developer ID signed app").to_string())?
            .to_owned();
        let installation = Self {
            bundle,
            team,
            retired: muxy_client::local::bundle::retired_directory()?,
        };
        installation.verify_app(&installation.bundle, env!("CARGO_PKG_VERSION"))?;
        Ok(installation)
    }

    pub fn latest() -> Result<Option<Release>> {
        let client = client()?;
        let (platform, arch) = if cfg!(target_arch = "aarch64") {
            ("macos-aarch64", "arm64")
        } else {
            ("macos-x86_64", "x86_64")
        };
        latest(&client, platform, arch)
    }

    pub fn prepare(&self, release: Release) -> Result<PreparedUpdate> {
        let client = client()?;
        let staging = tempfile::Builder::new()
            .prefix(".muxy-beta-update-")
            .tempdir_in(
                self.bundle
                    .parent()
                    .ok_or_else(|| tr!("Missing application directory").to_string())?,
            )?;
        let download_dir = tempfile::tempdir()?;
        let dmg = download_dir.path().join("update.dmg");
        download(&client, &release, &dmg)?;
        self.verify_signature(&dmg, false)?;
        let mount = MountedImage::attach(&dmg, download_dir.path())?;
        let source = mount.path.join(bundle_name());
        self.verify_app(&source, &release.version)?;
        let candidate = staging.path().join(bundle_name());
        run(Command::new("/usr/bin/ditto").arg(&source).arg(&candidate))?;
        self.verify_app(&candidate, &release.version)?;
        let build =
            crate::server::read_build_info(&candidate.join("Contents/MacOS/muxy-server")).ok();
        if build
            .as_ref()
            .is_some_and(|info| info.version != release.version)
        {
            return Err(tr!("The server version does not match the signed app")
                .to_string()
                .into());
        }
        Ok(PreparedUpdate {
            version: release.version,
            installation: self.clone(),
            staging: staging.keep(),
            build,
        })
    }

    pub fn restore(&self, path: &Path) -> Result<Option<(PreparedUpdate, bool)>> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let record: serde_json::Value = serde_json::from_slice(&bytes)?;
        let version = record["version"]
            .as_str()
            .ok_or_else(|| tr!("Invalid pending update").to_string())?
            .to_owned();
        if !release::is_newer(&version, env!("CARGO_PKG_VERSION")) {
            std::fs::remove_file(path)?;
            return Ok(None);
        }
        let staging = PathBuf::from(
            record["staging"]
                .as_str()
                .ok_or_else(|| tr!("Invalid pending update path").to_string())?,
        );
        if !self.owns_staging(&staging) {
            return Err(tr!("Pending update is outside the installation directory")
                .to_string()
                .into());
        }
        let candidate = staging.join(bundle_name());
        self.verify_app(&candidate, &version)?;
        let build =
            crate::server::read_build_info(&candidate.join("Contents/MacOS/muxy-server")).ok();
        if build.as_ref().is_some_and(|build| build.version != version) {
            return Err(tr!("Pending update version mismatch").to_string().into());
        }
        Ok(Some((
            PreparedUpdate {
                version,
                installation: self.clone(),
                staging,
                build,
            },
            record["scheduled"].as_bool() == Some(true),
        )))
    }

    fn owns_staging(&self, path: &Path) -> bool {
        path.parent() == self.bundle.parent() && is_staging(path)
    }

    pub fn cleanup(&self, socket: &Path) -> Result<()> {
        let _server_lock = match crate::server::lock_for_update(socket) {
            Ok(lock) => lock,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let _bundle_lock = replacement::lock(
            self.bundle
                .parent()
                .ok_or_else(|| tr!("Missing application directory").to_string())?,
        )?;
        let client = muxy_client::Client::connect(socket)?;
        self.cleanup_retired(
            client.server_info(),
            muxy_client::local::bundle::lock_unused,
        )
    }

    fn cleanup_retired(
        &self,
        server: &muxy_protocol::ServerInfo,
        lock_unused: impl Fn(&Path) -> std::io::Result<Option<std::fs::File>>,
    ) -> Result<()> {
        let beside_the_app = std::fs::read_dir(
            self.bundle
                .parent()
                .ok_or_else(|| tr!("Missing application directory").to_string())?,
        )?;
        let moved_away = std::fs::read_dir(&self.retired).into_iter().flatten();
        for entry in beside_the_app.chain(moved_away) {
            let path = entry?.path();
            if !is_staging(&path) {
                continue;
            }
            let Ok(bytes) = std::fs::read(path.join("retained.json")) else {
                continue;
            };
            let record: serde_json::Value = serde_json::from_slice(&bytes)?;
            if record["bundle"].as_str() == self.bundle.to_str()
                && record["committed"].as_bool() == Some(true)
                && record["instance"]
                    .as_u64()
                    .is_some_and(|instance| instance != server.instance)
                && let Some(_leases) = [bundle_name().as_str(), "previous.app"]
                    .into_iter()
                    .map(|name| path.join(name))
                    .filter(|app| app.is_dir())
                    .map(|app| lock_unused(&app))
                    .collect::<std::io::Result<Option<Vec<_>>>>()?
            {
                std::fs::remove_dir_all(path)?;
            }
        }
        Ok(())
    }

    fn verify_signature(&self, path: &Path, app: bool) -> Result<()> {
        let mut requirement = format!(
            "anchor apple generic and certificate leaf[subject.OU] = \"{}\"",
            self.team
        );
        if app {
            requirement.push_str(" and identifier \"");
            requirement.push_str(Channel::current().bundle_identifier());
            requirement.push('"');
        }
        verify_code(path, &requirement)
    }

    fn verify_app(&self, app: &Path, version: &str) -> Result<()> {
        self.verify_signature(app, true)?;
        let plist = app.join("Contents/Info.plist");
        for (key, expected) in [
            ("CFBundleIdentifier", Channel::current().bundle_identifier()),
            ("CFBundleExecutable", "muxy-app"),
            ("MuxyVersion", version),
        ] {
            let actual = run(Command::new("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(&plist))?;
            if actual.trim() != expected {
                return Err(tr!("The signed app has an unexpected %@", key)
                    .to_string()
                    .into());
            }
        }
        if let Some(release::Version::Beta { build }) = release::Version::parse(version) {
            let count = run(Command::new("/usr/bin/plutil")
                .args(["-extract", "CFBundleVersion", "raw", "-o", "-"])
                .arg(&plist))?;
            if count.trim().parse::<u64>().ok() != Some(build) {
                return Err(
                    tr!("The signed beta build number does not match the update feed")
                        .to_string()
                        .into(),
                );
            }
        }
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        for binary in ["muxy-app", "muxy", "muxy-server"] {
            run(Command::new("/usr/bin/lipo")
                .arg(app.join("Contents/MacOS").join(binary))
                .args(["-verify_arch", arch]))?;
        }
        let server = crate::server::read_build_info(&app.join("Contents/MacOS/muxy-server"))?;
        let client = crate::server::read_build_info(&app.join("Contents/MacOS/muxy"))?;
        if client != server || server.version != version {
            return Err(
                tr!("The bundled client and server do not match the release")
                    .to_string()
                    .into(),
            );
        }
        Ok(())
    }
}

impl PreparedUpdate {
    pub fn discard(&self, socket: &Path) -> Result<()> {
        if !self.installation.owns_staging(&self.staging) {
            return Ok(());
        }
        let _server_lock = match crate::server::lock_for_update(socket) {
            Ok(lock) => lock,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let _bundle_lock = replacement::lock(
            self.installation
                .bundle
                .parent()
                .ok_or_else(|| tr!("Missing application directory").to_string())?,
        )?;
        if self.installation.owns_staging(&self.staging)
            && !self.staging.join("retained.json").exists()
            && !self.staging.join("previous.app").exists()
        {
            std::fs::remove_dir_all(&self.staging)?;
        }
        Ok(())
    }

    #[cfg(feature = "test-support")]
    pub fn fixture() -> Self {
        let staging = crate::test_support::directory();
        Self {
            version: "2.0.0-beta.1234".into(),
            installation: Installation {
                bundle: staging.join("installed.app"),
                team: "TESTTEAM00".into(),
                retired: staging.join("retired"),
            },
            staging,
            build: Some(muxy_protocol::BuildInfo::current()),
        }
    }

    pub fn compatible_with(&self, server: &muxy_protocol::ServerInfo) -> bool {
        self.build
            .as_ref()
            .is_some_and(|build| build.shares_protocol_with(&server.build))
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.installation
            .verify_app(&self.candidate(), &self.version)?;
        self.installation
            .verify_app(&self.installation.bundle, env!("CARGO_PKG_VERSION"))?;
        let build =
            crate::server::read_build_info(&self.candidate().join("Contents/MacOS/muxy-server"))
                .ok();
        if build != self.build {
            return Err(
                tr!("The staged update metadata changed. Check for updates again.")
                    .to_string()
                    .into(),
            );
        }
        Ok(())
    }

    fn candidate(&self) -> PathBuf {
        self.staging.join(bundle_name())
    }

    pub fn persist(&self, path: &Path, scheduled: bool) -> Result<()> {
        let record = serde_json::json!({"version": self.version, "staging": self.staging, "scheduled": scheduled});
        write_record(path, &record)
    }

    fn retain_bundle(&self, server: &muxy_protocol::ServerInfo) -> Result<()> {
        write_record(
            &self.staging.join("retained.json"),
            &serde_json::json!({
                "bundle": self.installation.bundle, "committed": false, "instance": if server.build.version == env!("CARGO_PKG_VERSION") { server.instance } else { 0 }
            }),
        )
    }

    fn commit_retirement(&self) -> Result<()> {
        let path = self.staging.join("retained.json");
        let mut record: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        record["committed"] = true.into();
        write_record(&path, &record)?;
        let name = self
            .staging
            .file_name()
            .ok_or_else(|| tr!("Missing update directory").to_string())?;
        muxy_core::files::private_dir(&self.installation.retired)?;
        std::fs::rename(&self.staging, self.installation.retired.join(name))?;
        Ok(())
    }

    fn replace(
        &self,
        server: &muxy_protocol::ServerInfo,
        restart: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.retain_bundle(server)?;
        replacement::replace_and_restart(&self.installation.bundle, &self.candidate(), restart)
            .map_err(|failure| {
                if failure.unchanged {
                    let _ = std::fs::remove_file(self.staging.join("retained.json"));
                }
                failure.error
            })
    }

    pub fn install(
        &self,
        _server_lock: muxy_core::file_lock::FileLock,
        server: &muxy_protocol::ServerInfo,
    ) -> Result<()> {
        let _bundle_lock = replacement::lock(
            self.installation
                .bundle
                .parent()
                .ok_or_else(|| tr!("Missing application directory").to_string())?,
        )?;
        self.validate()?;
        self.replace(server, || restart(&self.installation.bundle))?;
        if let Err(error) = self.commit_retirement() {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr(),
                "Retaining update recovery files: {error}"
            );
        }
        Ok(())
    }
}

fn bundle_name() -> String {
    format!("{}.app", Channel::current().app_name())
}

fn is_staging(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(".muxy-beta-update-"))
        && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.is_symlink())
}

fn restart(bundle: &Path) -> Result<()> {
    let mut child = Command::new("/bin/sh")
        .args([
            "-c",
            "while /bin/kill -0 \"$1\" 2>/dev/null; do /bin/sleep 0.1; done; /usr/bin/open \"$2\"",
            "muxy-beta-restart",
        ])
        .arg(std::process::id().to_string())
        .arg(bundle)
        .process_group(0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

struct MountedImage {
    path: PathBuf,
}

impl MountedImage {
    fn attach(dmg: &Path, directory: &Path) -> Result<Self> {
        let path = directory.join("mount");
        std::fs::create_dir(&path)?;
        run(Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&path)
            .arg(dmg)
            .stdin(std::process::Stdio::null()))?;
        Ok(Self { path })
    }
}

impl Drop for MountedImage {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&self.path)
            .output();
    }
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(tr!(
            "%@ failed: %@",
            command.get_program().to_string_lossy(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .to_string()
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn verify_code(path: &Path, requirement: &str) -> Result<()> {
    run(Command::new("/usr/bin/codesign")
        .args([
            "--verify",
            "--strict",
            "--deep",
            "-R",
            &format!("={requirement}"),
        ])
        .arg(path))?;
    Ok(())
}

fn write_record(path: &Path, value: &serde_json::Value) -> Result<()> {
    use std::io::Write;
    let directory = path
        .parent()
        .ok_or_else(|| tr!("Missing update directory").to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(file.as_file_mut(), value)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod retirement_tests {
    use super::*;

    fn update(root: &Path) -> Result<PreparedUpdate> {
        let staging = root.join(".muxy-beta-update-superseded");
        std::fs::create_dir(&staging)?;
        Ok(PreparedUpdate {
            version: "2.0.0-beta.10".into(),
            installation: Installation {
                bundle: root.join("Muxy Beta.app"),
                team: "TESTTEAM00".into(),
                retired: root.join("runtime/retired"),
            },
            staging,
            build: None,
        })
    }

    #[test]
    fn a_retired_app_moves_away_or_stays_beside_the_app_until_its_server_ends() -> Result<()> {
        for can_move in [true, false] {
            let root = tempfile::tempdir()?;
            let update = update(root.path())?;
            let installation = &update.installation;
            if !can_move {
                std::fs::write(root.path().join("runtime"), b"")?;
            }
            std::fs::create_dir(update.staging.join(bundle_name()))?;
            let server = muxy_protocol::ServerInfo::current();
            update.retain_bundle(&server)?;
            assert_eq!(update.commit_retirement().is_ok(), can_move);
            let app = if can_move {
                installation
                    .retired
                    .join(".muxy-beta-update-superseded")
                    .join(bundle_name())
            } else {
                update.staging.join(bundle_name())
            };
            assert!(app.is_dir());
            assert_eq!(update.staging.exists(), !can_move);

            let unused = |app: &Path| std::fs::File::open(app).map(Some);
            installation.cleanup_retired(&server, unused)?;
            assert!(app.is_dir(), "its server still answers");
            let mut next = server;
            next.instance = next.instance.wrapping_add(1);
            installation.cleanup_retired(&next, |_| Ok(None))?;
            assert!(app.is_dir(), "a process still runs from it");
            installation.cleanup_retired(&next, unused)?;
            assert!(!app.exists());
        }
        Ok(())
    }

    #[test]
    fn cleanup_removes_only_this_apps_unused_folders_from_earlier_versions() -> Result<()> {
        let root = tempfile::tempdir()?;
        let installation = update(root.path())?.installation;
        let folder = |name: &str, bundle: &Path, committed: bool| -> Result<PathBuf> {
            let folder = root.path().join(format!(".muxy-beta-update-{name}"));
            std::fs::create_dir_all(folder.join("previous.app"))?;
            write_record(
                &folder.join("retained.json"),
                &serde_json::json!({"bundle": bundle, "committed": committed, "instance": 0}),
            )?;
            Ok(folder)
        };
        let ended = folder("ended", &installation.bundle, true)?;
        let kept = [
            folder("running", &installation.bundle, true)?,
            folder("unfinished", &installation.bundle, false)?,
            folder("other", &root.path().join("Muxy.app"), true)?,
        ];
        let mut server = muxy_protocol::ServerInfo::current();
        server.instance = 1;
        installation.cleanup_retired(&server, |app| {
            if app.starts_with(&kept[0]) {
                return Ok(None);
            }
            std::fs::File::open(app).map(Some)
        })?;
        assert!(!ended.exists());
        for folder in kept {
            assert!(folder.join("previous.app").is_dir(), "{}", folder.display());
        }
        Ok(())
    }

    #[test]
    fn a_failed_update_can_be_discarded_unless_it_holds_the_old_app() -> Result<()> {
        for (swaps, restores) in [(false, true), (true, true), (true, false)] {
            let root = tempfile::tempdir()?;
            let update = update(root.path())?;
            let socket = root.path().join("server.sock");
            let installed = &update.installation.bundle;
            let moved = root.path().join("moved.app");
            std::fs::create_dir(update.candidate())?;
            if swaps {
                std::fs::create_dir(installed)?;
            }
            let result = update.replace(&muxy_protocol::ServerInfo::current(), || {
                if !restores {
                    std::fs::rename(installed, &moved)?;
                }
                Err("restart failed".into())
            });
            assert!(result.is_err());
            update.discard(&socket)?;
            assert_eq!(update.staging.exists(), !restores);
            assert_eq!(update.candidate().exists(), !restores);
        }
        Ok(())
    }

    #[test]
    fn discarded_downloads_respect_installation_locks_and_recovery_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let update = update(root.path())?;
        let staging = update.staging.clone();
        let socket = root.path().join("server.sock");
        let lock = crate::server::lock_for_update(&socket)?;
        update.discard(&socket)?;
        assert!(staging.exists());
        drop(lock);
        std::fs::write(staging.join("retained.json"), b"{}")?;
        update.discard(&socket)?;
        assert!(staging.exists());
        std::fs::remove_file(staging.join("retained.json"))?;
        std::fs::create_dir(staging.join("previous.app"))?;
        update.discard(&socket)?;
        assert!(staging.exists());
        std::fs::remove_dir(staging.join("previous.app"))?;
        update.discard(&socket)?;
        assert!(!staging.exists());
        Ok(())
    }
}
