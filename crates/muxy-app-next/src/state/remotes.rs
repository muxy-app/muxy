mod form;
mod groups;
mod updates;
use super::{
    Effect, Effects, Msg, Quitting, Runner, S, ServerId, TimerKey, Win, WindowUi,
    messages::ServerCmd,
};
use crate::desktop::{Desktop, dispatch};
use Action::{Cancel, Changed, Edit, Identity, Listed, Probe, Save, Tested};
use Test::{Failed, InstallFailed, Installing, NotInstalled, Succeeded, Testing, UntrustedHost};
pub(super) use form::Form;
use muxy_app_core::settings::ServerEntry;
use muxy_core::{capability::Feature::SshRemotes, tr};
use muxy_desktop_core::{
    askpass::Passwords,
    boot::ProbeFailure,
    remote_install::Source,
    remote_servers::{self as ssh, ConnectionTest as Test, ServerFields},
};
use muxy_ui_next::Dialog;
use rune::{TextEdit, Tx};
pub(crate) enum Action {
    Manage,
    Forget(Vec<ServerId>),
    Group(Vec<ServerId>, Option<String>),
    Move(Vec<ServerId>, String),
    Saved(Vec<ServerEntry>, Vec<ServerId>),
    Batch(Vec<ServerId>, bool),
    Offer(ServerId),
    Install(super::Epoch),
    CopyCommand,
    Edit(Option<ServerId>),
    Cancel,
    Changed(usize),
    Identity(ServerId, String),
    Save,
    Trust,
    Probe(bool),
    Tested(ServerId, Test),
    Listed(Vec<ServerEntry>, Option<(ServerId, bool)>),
}
pub(super) enum Job {
    List(Vec<ServerId>, Option<String>),
    Save,
    Probe(ServerId, bool),
}
fn send(action: Action, d: &mut Desktop, tx: &mut Tx) {
    dispatch(d, Msg::Remote(action), tx);
}
pub(crate) fn add(d: &mut Desktop, tx: &mut Tx) {
    send(Edit(None), d, tx);
}
fn install(name: &str, version: &str) -> Dialog {
    Dialog::confirm(
        tr!("Install muxy-server on %@?", name),
        Source::Release(version.into()).description(name),
        tr!("Install"),
        tr!("Cancel"),
    )
}
fn same_target(a: &ServerEntry, b: &ServerEntry) -> bool {
    a.ssh == b.ssh
        && a.ssh_command == b.ssh_command
        && a.identity_file == b.identity_file
        && a.password_login == b.password_login
        && a.paired == b.paired
}
impl S {
    #[allow(
        clippy::too_many_lines,
        reason = "Dispatch server actions after checking platform and quit state"
    )]
    pub(super) fn remote_action(&mut self, a: Action, out: &mut Effects) {
        if !self.capabilities.supports(SshRemotes) || self.quitting != Quitting::Idle {
            return;
        }
        let ui = self.windows.entry(Win::Main).or_default();
        let form = ui.server_form.as_deref_mut();
        match a {
            Action::Offer(id) => self.remote_install(id, false, out),
            Action::Install(epoch) => {
                if self.server(epoch).is_some() {
                    self.remote_install(epoch.server, true, out);
                }
            }
            Action::CopyCommand => {
                if let Some(v) = ssh::released_version() {
                    out.push(Effect::Copy(ssh::update_command(v)));
                }
            }
            Action::Manage => {
                self.open_settings(Some(muxy_core::shortcuts::ShortcutId::ShowServers), out);
            }
            Edit(id) => {
                let entry = id.and_then(|id| self.settings.server(id));
                if entry.is_some_and(|e| e.paired.is_some()) {
                    return out.push(Msg::Route(tr!("Pair with Link…").into_owned()).dispatch());
                }
                if id.is_some() && entry.is_none() {
                    return;
                }
                let f = Form::new(entry);
                let key = if f.custom {
                    "server-command"
                } else {
                    "server-host"
                };
                ui.server_form = Some(Box::new(f));
                out.push(Effect::Activate(Win::Main));
                out.push(Effect::FocusField(key.into()));
                self.find_identity(out);
            }
            Cancel => ui.server_form = None,
            Changed(i) => {
                if let Some(f) = form {
                    f.invalidate();
                    if i == 6 {
                        f.automatic = false;
                    }
                    if (2..=5).contains(&i) {
                        out.push(Effect::Timer(
                            TimerKey::Identity,
                            Some(std::time::Duration::from_millis(250)),
                        ));
                    }
                }
            }
            Identity(ticket, path) => {
                if let Some(f) = form.filter(|f| f.ticket == ticket && f.automatic) {
                    f.fields[6] = TextEdit::new(path);
                }
            }
            Tested(ticket, test) => {
                if let Some(f) = form.filter(|f| f.ticket == ticket) {
                    f.result = Some(test);
                }
            }
            Action::Trust | Save | Probe(_) => {
                let Some(f) = form.filter(|f| f.result != Some(Installing)) else {
                    return;
                };
                let Ok(entry) = f.entry().map_err(|e| f.result = Some(Failed(e))) else {
                    return;
                };
                let ticket = f.ticket;
                match a {
                    Probe(true) => {
                        if let Some(v) = ssh::released_version()
                            && matches!(f.result, Some(NotInstalled(_) | InstallFailed(_)))
                        {
                            self.confirm(
                                Win::Main,
                                install(entry.destination(), v),
                                Effect::Manage(Job::Probe(ticket, true)),
                            );
                        }
                    }
                    Probe(false) | Action::Trust => {
                        if matches!(a, Probe(false)) {
                            f.invalidate();
                        }
                        out.push(Effect::Manage(Job::Probe(f.ticket, false)));
                    }
                    _ => out.push(Effect::Manage(Job::Save)),
                }
            }
            Listed(entries, connect) => {
                if connect.is_some() {
                    ui.server_form = None;
                }
                self.refresh_servers(entries, connect.map(|v| v.0), out);
                if let Some((id, true)) = connect
                    && let Some(s) = self.servers.get_mut(&id)
                {
                    s.password_needed = false;
                }
            }
            other => self.group_action(other, out),
        }
        out.push(Effect::RedrawShared);
    }
    pub(super) fn find_identity(&self, out: &mut Effects) {
        if let Some(f) = self.windows[&Win::Main]
            .server_form
            .as_ref()
            .filter(|f| f.automatic && !f.custom)
            && let Ok(entry) = f.entry()
            && let Ok(ssh) = ssh::ssh_target(&entry, None)
        {
            let ticket = f.ticket;
            out.push(Effect::Background(Box::new(move || {
                let path = ssh
                    .default_identity()
                    .ok()
                    .flatten()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                Msg::Remote(Identity(ticket, path))
            })));
        }
    }
    fn refresh_servers(
        &mut self,
        entries: Vec<ServerEntry>,
        connect: Option<ServerId>,
        out: &mut Effects,
    ) {
        let old = std::mem::replace(&mut self.settings.servers, entries);
        for e in old {
            let id = e.id;
            let Some(new) = self.settings.server(id) else {
                self.cancel_remote(id);
                self.server_command(ServerCmd::Remove(id), out);
                out.push(Effect::ForgetPassword(id));
                continue;
            };
            if !same_target(&e, new) {
                if connect != Some(id) {
                    out.push(Effect::ForgetPassword(id));
                }
                self.retire(id, out);
                if let Some(s) = self.servers.get_mut(&id) {
                    s.worker_available = false;
                }
            }
        }
        self.start_servers(out);
        if let Some(id) = connect {
            out.push(Msg::Server(ServerCmd::Connect(id)).dispatch());
        }
        self.sync_visible(out);
    }
}
impl Runner {
    pub(super) fn manage(&mut self, s: &S, job: Job) -> Option<Msg> {
        if let Job::List(ids, group) = job {
            return Some(self.write_group(s, ids, group));
        }
        let f = s.windows[&Win::Main].server_form.as_deref()?;
        let ticket = f.ticket;
        let error = |e| Msg::Remote(Tested(ticket, Failed(e)));
        let entry = f.entry().ok()?;
        if let Job::Probe(id, install) = job {
            if id != ticket {
                return None;
            }
            let test = match self.test_target(s, f, &entry) {
                Ok(t) => t,
                Err(e) => return Some(error(e.to_string())),
            };
            let (target, once) = test;
            let (run, probe, answers) = (
                self.workers.run(),
                self.workers.probe(),
                self.passwords.shared(),
            );
            let command =
                install.then(|| ssh::install_command(ssh::released_version().unwrap_or_default()));
            let work = move || {
                let mut result = match command.map(|c| run(&target, &c, None)) {
                    Some(Err(e)) => InstallFailed(e),
                    _ => match probe(&target) {
                        Ok(v) => Succeeded(v),
                        Err(ProbeFailure::Other(e)) => Failed(e),
                        Err(ProbeFailure::NotInstalled(e)) => NotInstalled(e),
                    },
                };
                if let Some(prompt) = once.and_then(|t| Passwords::finish_test(&answers, &t)) {
                    result = UntrustedHost(prompt);
                }
                Msg::Remote(Tested(ticket, result))
            };
            return self.background(Box::new(work)).or_else(|| {
                Some(Msg::Remote(Tested(
                    ticket,
                    if install { Installing } else { Testing },
                )))
            });
        }
        let mut settings = s.settings.clone();
        let path = self.state_path.with_file_name("settings.toml");
        let id = entry.id;
        let keep = settings
            .server(id)
            .is_some_and(|old| same_target(old, &entry));
        let password = entry
            .password_login
            .then_some(&f.fields[7].text)
            .filter(|p| !p.is_empty());
        let previous = self.passwords.password(id);
        if let Some(p) = password
            && let Err(e) = self.passwords.set(id, p.clone())
        {
            return Some(error(e.to_string()));
        }
        let result = if f.id.is_some() {
            settings.update_server(entry, &path)
        } else {
            settings.add_server(entry, &path)
        };
        if let Err(e) = result {
            if let Some(p) = previous {
                let _ = self.passwords.set(id, p);
            } else {
                self.passwords.forget(id);
            }
            return Some(error(e.to_string()));
        }
        if !keep && password.is_none() {
            self.passwords.forget(id);
        }
        Some(Msg::Remote(Listed(
            settings.servers,
            Some((id, self.passwords.has(id))),
        )))
    }
    fn test_target(
        &mut self,
        s: &S,
        f: &Form,
        e: &ServerEntry,
    ) -> std::io::Result<(muxy_client::SshTarget, Option<String>)> {
        let target = ssh::ssh_target(e, self.proxy.as_ref())?;
        if target.is_custom_command() {
            return Ok((target, None));
        }
        let (password, login) = if e.password_login {
            let typed = &f.fields[7].text;
            let p = if typed.is_empty() {
                s.settings
                    .server(e.id)
                    .filter(|old| same_target(old, e))
                    .and_then(|_| self.passwords.password(e.id))
            } else {
                Some(typed.clone())
            };
            (
                Some(p.ok_or_else(|| {
                    std::io::Error::other(
                        tr!("Enter the password to test logging in with it.").into_owned(),
                    )
                })?),
                Some(target.login()?),
            )
        } else {
            (None, None)
        };
        let prompt = if let Some(UntrustedHost(p)) = &f.result {
            Some(p.clone())
        } else {
            None
        };
        let (token, askpass) = self.passwords.for_test(password, login, prompt)?;
        Ok((
            target.with_host_key_prompt().with_askpass(askpass),
            Some(token),
        ))
    }
}
