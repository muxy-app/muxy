use gpui::{AnyWindowHandle, Context};
use muxy_app_core::ServerId;
use muxy_client::ClientError;
use muxy_core::release;

use super::remote_servers::{Install, released_version};
use super::{AppModel, Quitting};
use crate::boot::Work;

const MANAGED_LINK: &str = ".muxy/current/muxy";

pub(super) const INSTALLED_COMMAND: &str = r#"sh -c 'export PATH="$PATH:$HOME/.local/bin"; muxy=$(command -v muxy) || exit 127; printf "%s\n%s\n" "$muxy" "$(readlink "$muxy")"; exec "$muxy" --version'"#;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Installed {
    pub(crate) version: String,
    pub(crate) path: String,
    pub(crate) managed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Outdated {
    pub(crate) running: String,
    pub(crate) installed: Option<Installed>,
}

impl Outdated {
    pub(crate) fn waiting(&self) -> Option<&str> {
        self.installed
            .as_ref()
            .filter(|installed| release::is_newer(&installed.version, &self.running))
            .map(|installed| installed.version.as_str())
    }

    pub(crate) fn updatable(&self) -> bool {
        released_version().is_some_and(|version| {
            self.installed.as_ref().is_some_and(|installed| {
                installed.managed && release::is_newer(version, &installed.version)
            })
        })
    }
}

pub(super) fn parse_installed(printed: &str) -> Option<Installed> {
    let mut lines = printed.lines().map(str::trim);
    let path = lines.next().filter(|path| path.starts_with('/'))?;
    let link = lines.next()?;
    let version = lines.next()?.strip_prefix("muxy ")?.trim();
    release::Version::parse(version)?;
    Some(Installed {
        version: version.into(),
        path: path.into(),
        managed: link == MANAGED_LINK,
    })
}

pub(super) fn update_command(version: &str) -> String {
    format!(
        r#"sh -c 'export PATH="$PATH:$HOME/.local/bin"; muxy=$(command -v muxy) && [ "$(readlink "$muxy")" = {MANAGED_LINK} ] || {{ echo "Muxy there was not installed by install-muxy.sh" >&2; exit 1; }}; installer=$(curl -fsSL {}/v{version}/install-muxy.sh) || exit 1; printf "%s\n" "$installer" | sh -s -- --version {version} --install-dir "${{muxy%/*}}" --replace'"#,
        crate::updater::RELEASES
    )
}

impl AppModel {
    pub(crate) fn outdated(&self, server: ServerId) -> Option<Outdated> {
        if server.is_local() || !self.ready(server) {
            return None;
        }
        let runtime = self.servers.get(server)?;
        let running = &runtime.info.as_ref()?.build.version;
        release::is_newer(env!("CARGO_PKG_VERSION"), running).then(|| Outdated {
            running: running.clone(),
            installed: runtime.installed.clone(),
        })
    }

    pub(super) fn receive_remote_info(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        runtime.installed = None;
        let behind = runtime
            .info
            .as_ref()
            .is_some_and(|info| release::is_newer(env!("CARGO_PKG_VERSION"), &info.build.version));
        if behind {
            self.probe_installed(server, cx);
        }
    }

    pub(super) fn probe_installed(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        let Some(target) = runtime.connection_ssh_target().cloned() else {
            return;
        };
        runtime.probes = runtime.probes.wrapping_add(1);
        let (generation, probe) = (runtime.generation, runtime.probes);
        let run = self.servers.run();
        let printed = cx
            .background_executor()
            .spawn(async move { run(&target, INSTALLED_COMMAND, None) });
        cx.spawn(async move |model, cx| {
            let printed = printed.await;
            let _ = model.update(cx, |model, cx| {
                let Some(runtime) = model.servers.get_mut(server) else {
                    return;
                };
                if runtime.generation != generation || runtime.probes != probe {
                    return;
                }
                runtime.installed = printed.ok().as_deref().and_then(parse_installed);
                model.restart_for_update(server, cx);
                model.sync_preferences(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn waiting_update(&self, server: ServerId) -> Option<String> {
        let runtime = self.servers.get(server)?;
        let running = &runtime.info.as_ref()?.build.version;
        runtime
            .installed
            .as_ref()
            .filter(|installed| release::is_newer(&installed.version, running))
            .map(|installed| installed.version.clone())
    }

    pub(super) fn restart_for_update(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if server.is_local() || self.quitting != Quitting::Idle || !self.ready(server) {
            return;
        }
        let Some(version) = self.waiting_update(server) else {
            return;
        };
        let Some(runtime) = self.servers.get(server) else {
            return;
        };
        if runtime.stopping
            || runtime.install == Some(Install::Updating)
            || runtime.restarted_for.as_deref() == Some(version.as_str())
        {
            return;
        }
        self.send(server, Work::RestartIfIdle, cx);
    }

    pub(super) fn receive_idle_restart(
        &mut self,
        server: ServerId,
        result: &Result<bool, ClientError>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(result, Ok(true)) {
            return;
        }
        let version = self.waiting_update(server);
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.restarted_for = version;
        }
        self.disconnect(server, cx);
        self.connect_server(server, cx);
        self.sync_preferences(cx);
    }

    pub(crate) fn confirm_update_server(
        &mut self,
        server: ServerId,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let (Some(name), Some(version), Some(outdated)) = (
            self.server_name(server).map(str::to_owned),
            released_version(),
            self.outdated(server).filter(Outdated::updatable),
        ) else {
            return;
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        self.dismiss_overlay(cx);
        self.ask_once(
            super::dialogs::Question::UpdateServer(server),
            window,
            async move |parent, cx| {
                crate::views::confirm::prompt_update_server(
                    parent,
                    &name,
                    &outdated.running,
                    version,
                    cx,
                )
                .await
            },
            move |model, response, cx| match response {
                Ok(true) => model.update_server(server, version, cx),
                Ok(false) => {}
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
    }

    pub(crate) fn update_server(
        &mut self,
        server: ServerId,
        version: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        let Some(target) = runtime.connection_ssh_target().cloned() else {
            return;
        };
        if matches!(runtime.install, Some(Install::Running | Install::Updating)) {
            return;
        }
        runtime.install = Some(Install::Updating);
        let configured = runtime.target.clone();
        self.sync_preferences(cx);
        cx.notify();
        let run = self.servers.run();
        let command = update_command(version);
        let result = cx
            .background_executor()
            .spawn(async move { run(&target, &command, None).map(drop) });
        cx.spawn(async move |model, cx| {
            let result = result.await;
            let _ = model.update(cx, |model, cx| {
                let Some(runtime) = model
                    .servers
                    .get_mut(server)
                    .filter(|runtime| runtime.target == configured)
                else {
                    return;
                };
                runtime.install = match result {
                    Ok(()) => None,
                    Err(error) => Some(Install::UpdateFailed(error)),
                };
                if runtime.install.is_none() {
                    model.probe_installed(server, cx);
                }
                model.sync_preferences(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    use super::{INSTALLED_COMMAND, parse_installed, update_command};

    fn executable(path: &Path, script: &str) {
        std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        std::fs::write(path, format!("#!/bin/sh\n{script}\n")).expect("script");
        let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(path, permissions).expect("executable");
    }

    fn fake_muxy(path: &Path, version: &str) {
        executable(path, &format!("echo muxy {version}"));
    }

    fn managed_install(home: &Path) -> PathBuf {
        let bin = home.join(".local/bin");
        fake_muxy(&bin.join(".muxy/pair-2.0.0.abc/muxy"), "2.0.0");
        std::os::unix::fs::symlink("pair-2.0.0.abc", bin.join(".muxy/current")).expect("current");
        std::os::unix::fs::symlink(".muxy/current/muxy", bin.join("muxy")).expect("link");
        bin
    }

    fn shell(command: &str, home: &Path, path: &str) -> Output {
        Command::new("/bin/sh")
            .arg("-c")
            .arg(command)
            .env_clear()
            .env("HOME", home)
            .env("PATH", path)
            .output()
            .expect("shell")
    }

    fn probe(home: &Path, path: &str) -> Option<super::Installed> {
        let output = shell(INSTALLED_COMMAND, home, path);
        parse_installed(&String::from_utf8_lossy(&output.stdout))
    }

    #[test]
    fn only_an_install_script_install_is_offered_for_replacement() {
        let root = tempfile::tempdir().expect("temporary folder");
        let home = root.path().join("home");
        let bin = managed_install(&home);
        let managed = probe(&home, "/usr/bin:/bin").expect("managed install");
        assert!(managed.managed);
        assert_eq!(managed.version, "2.0.0");
        assert_eq!(Path::new(&managed.path), bin.join("muxy"));

        let packaged = root.path().join("opt/bin/muxy");
        fake_muxy(&packaged, "2.0.4");
        let path = format!(
            "{}:/usr/bin:/bin",
            packaged.parent().expect("bin").display()
        );
        let other = probe(&home, &path).expect("packaged install");
        assert!(!other.managed);
        assert_eq!(other.version, "2.0.4");

        let bundle = root.path().join("Muxy.app/Contents/MacOS/muxy");
        fake_muxy(&bundle, "2.0.9");
        std::fs::remove_file(bin.join("muxy")).expect("unlinked");
        std::os::unix::fs::symlink(&bundle, bin.join("muxy")).expect("app link");
        let linked = probe(&home, "/usr/bin:/bin").expect("app install");
        assert!(!linked.managed);
        assert_eq!(linked.version, "2.0.9");
    }

    #[test]
    fn an_update_runs_the_installer_only_on_the_install_script_install_muxy_uses() {
        let root = tempfile::tempdir().expect("temporary folder");
        let home = root.path().join("home");
        let bin = managed_install(&home);
        let tools = root.path().join("tools");
        executable(
            &tools.join("curl"),
            r#"echo 'printf "%s\n" "$@" > "$HOME/installer-arguments"'"#,
        );
        let path = format!("{}:/usr/bin:/bin", tools.display());
        let arguments = home.join("installer-arguments");

        let updated = shell(&update_command("2.1.0"), &home, &path);
        assert!(updated.status.success(), "{updated:?}");
        let directory = bin.display().to_string();
        assert_eq!(
            std::fs::read_to_string(&arguments).expect("installer ran"),
            [
                "--version",
                "2.1.0",
                "--install-dir",
                &directory,
                "--replace",
                ""
            ]
            .join("\n")
        );

        std::fs::remove_file(&arguments).expect("reset");
        let packaged = root.path().join("opt/bin/muxy");
        fake_muxy(&packaged, "2.0.4");
        let path = format!("{}:{path}", packaged.parent().expect("bin").display());
        let refused = shell(&update_command("2.1.0"), &home, &path);
        assert!(!refused.status.success());
        assert!(!arguments.exists());
    }
}
