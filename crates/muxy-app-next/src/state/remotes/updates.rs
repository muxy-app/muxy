use super::{Action, Dialog, Effect, Effects, Msg, Quitting, S, ServerId, Win, install, ssh, tr};
use crate::state::{Epoch, Work};
use muxy_client::RemoteReason::{Incompatible, NotInstalled};
impl S {
    pub(in crate::state) fn check_remote(&mut self, epoch: Epoch, out: &mut Effects) {
        let Some(entry) = self.settings.server(epoch.server) else {
            return;
        };
        let Some(s) = self.servers.get_mut(&epoch.server) else {
            return;
        };
        if let Some(info) = &s.info
            && muxy_core::release::is_newer(env!("CARGO_PKG_VERSION"), &info.build.version)
        {
            s.outdated = Some(ssh::Outdated {
                running: info.build.version.clone(),
                installed: None,
            });
            if entry.paired.is_none() && !s.installing {
                out.push(Effect::Remote(epoch, ssh::INSTALLED_COMMAND.into()));
            }
        }
    }
    pub(crate) fn update_note(&self, id: ServerId) -> Option<String> {
        let s = self.servers.get(&id)?;
        if s.failure == Some(NotInstalled) && ssh::released_version().is_none() {
            return Some(
                tr!("Install a Linux build there by hand, from scripts/build-linux-dev.sh.").into(),
            );
        }
        let old = s.outdated.as_ref()?;
        let running = old.running.as_str();
        Some(if self.settings.server(id)?.paired.is_some(){
            tr!("Muxy %@ there is older than this app. Update Muxy on that computer.",running)
        }else if let Some(v)=old.waiting(){
            tr!("Muxy %@ is installed there. Its server switches to it once no terminals are running there.",v)
        }else if let Some(i)=old.installed.as_ref().filter(|i|!i.managed){
            tr!("Muxy %@ there is older than this app. Update %@ with the tool that installed it.",running,i.path.as_str())
        }else{tr!("Muxy %@ there is older than this app.",running)}.into_owned())
    }
    pub(super) fn remote_install(&mut self, id: ServerId, confirmed: bool, out: &mut Effects) {
        let Some(v) = ssh::released_version() else {
            return;
        };
        let Some(e) = self.settings.server(id).filter(|e| e.paired.is_none()) else {
            return;
        };
        let update = self.server_controls(id).1;
        let Some(s) = self
            .servers
            .get_mut(&id)
            .filter(|s| !s.installing && !s.stopping)
        else {
            return;
        };
        let epoch = s.epoch(id);
        let name = e.name.as_str();
        let dialog = if update && let Some(old) = &s.outdated {
            let message = tr!(
                "Muxy %@ is downloaded from GitHub and replaces Muxy %@ there. Running terminals keep going, and its server switches to the new version once none are running.",
                v,
                old.running.as_str()
            );
            Dialog::confirm(
                tr!("Update Muxy on %@?", name),
                message,
                tr!("Update"),
                tr!("Cancel"),
            )
        } else if s.failure == Some(NotInstalled) {
            install(name, v)
        } else {
            return;
        };
        if confirmed {
            s.installing = true;
            s.error = None;
            out.push(Effect::Remote(
                epoch,
                if update {
                    ssh::managed_update(v)
                } else {
                    ssh::install_command(v)
                },
            ));
        } else {
            self.confirm(
                Win::Main,
                dialog,
                Msg::Remote(Action::Install(epoch)).dispatch(),
            );
        }
    }
    pub(in crate::state) fn remote_result(
        &mut self,
        epoch: Epoch,
        result: Result<String, String>,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        let Some(s) = self.server(epoch) else { return };
        if std::mem::take(&mut s.installing) {
            match result {
                Err(e) => {
                    s.error = Some(
                        if s.ready() {
                            tr!("Update failed: %@", e)
                        } else {
                            tr!("Install failed: %@", e)
                        }
                        .into_owned(),
                    );
                }
                Ok(_) if s.ready() => {
                    out.push(Effect::Remote(epoch, ssh::INSTALLED_COMMAND.into()));
                }
                Ok(_) => self.connect(id, Work::Connect, out),
            }
        } else if s.failure == Some(Incompatible) {
            if let Ok(v) = result
                && let Some(e) = self.settings.server(id)
            {
                let msg = ssh::incompatible_guidance(
                    &e.name,
                    Some(v.trim().trim_start_matches("muxy").trim()),
                );
                self.server_problem(id, msg, out);
            }
        } else if let Some(old) = &mut s.outdated {
            old.installed = result.ok().as_deref().and_then(ssh::parse_installed);
            self.restart_if_idle(id, out);
        }
        out.push(Effect::RedrawShared);
    }
    pub(in crate::state) fn restart_if_idle(&self, id: ServerId, out: &mut Effects) {
        if let Some(s) = self.servers.get(&id)
            && let Some(v) = s.outdated.as_ref().and_then(ssh::Outdated::waiting)
            && self.quitting == Quitting::Idle
            && s.ready()
            && !s.stopping
            && !s.installing
            && s.restarted_for.as_deref() != Some(v)
        {
            out.push(s.epoch(id).send(Work::RestartIfIdle));
        }
    }
}
