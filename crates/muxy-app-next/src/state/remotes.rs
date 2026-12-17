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
#[derive(Clone)]
pub(crate) enum Action {
    Manage,
    Forget(Vec<ServerId>),
    Group(Vec<ServerId>, Option<String>),
    Move(Vec<ServerId>, String),
    Batch(Vec<ServerId>, fn(ServerId) -> ServerCmd),
    Offer(ServerId),
    Install(super::Epoch),
    CopyCommand,
    Edit(Option<ServerId>),
    Cancel,
    Changed(usize),
    Identity(ServerId, String),
    Save,
    Probe,
    Trust,
    OfferTest,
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
    pub(super) fn editor(&mut self) -> Option<&mut Form> {
        self.windows.get_mut(&Win::Main)?.server_form.as_deref_mut()
    }
    pub(super) fn remote_action(&mut self, a: Action, out: &mut Effects) {
        if !self.capabilities.supports(SshRemotes) || self.quitting != Quitting::Idle {
            return;
        }
        if matches!(a, Probe | Save) && self.editor().is_some_and(|f| f.result == Some(Installing))
        {
            return;
        }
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
                self.windows.entry(Win::Main).or_default().server_form = Some(Box::new(f));
                out.push(Effect::Activate(Win::Main));
                out.push(Effect::FocusField(key.into()));
                self.find_identity(out);
            }
            Cancel => self.windows.entry(Win::Main).or_default().server_form = None,
            Changed(i) => {
                if let Some(f) = self.editor() {
                    f.invalidate();
                    if (2..=6).contains(&i) {
                        f.fields[7] = TextEdit::new("");
                        f.fields[7].set_secure(true);
                    }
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
                if let Some(f) = self.editor().filter(|f| f.ticket == ticket && f.automatic) {
                    f.fields[6] = TextEdit::new(path);
                }
            }
            Tested(ticket, test) => {
                if let Some(f) = self.editor().filter(|f| f.ticket == ticket) {
                    f.result = Some(test);
                }
            }
            Action::OfferTest => {
                if let Some(v) = ssh::released_version()
                    && let Some(f) = self.editor().filter(|f| f.installable())
                    && let Ok(entry) = f.entry()
                {
                    let job = Effect::Manage(Job::Probe(f.ticket, true));
                    self.confirm(Win::Main, install(entry.destination(), v), job);
                }
            }
            Save => out.push(Effect::Manage(Job::Save)),
            Action::Trust | Probe => {
                let Some(f) = self.editor() else { return };
                if matches!(a, Probe) {
                    f.invalidate();
                } else if !matches!(f.result, Some(UntrustedHost(_))) {
                    return;
                }
                out.push(Effect::Manage(Job::Probe(f.ticket, false)));
            }
            Listed(entries, connect) => {
                if connect.is_some() {
                    self.windows.entry(Win::Main).or_default().server_form = None;
                }
                self.refresh_servers(entries, connect, out);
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
        connect: Option<(ServerId, bool)>,
        out: &mut Effects,
    ) {
        let old = std::mem::replace(&mut self.settings.servers, entries);
        let mut removed = Vec::new();
        for e in old {
            let id = e.id;
            let Some(new) = self.settings.server(id) else {
                removed.push(id);
                self.cancel_remote(id);
                self.server_command(ServerCmd::Remove(id), out);
                out.push(Effect::RevokePassword(id));
                continue;
            };
            if !same_target(&e, new) {
                if connect.map(|v| v.0) != Some(id) {
                    out.push(Effect::RevokePassword(id));
                }
                self.retire(id, out);
                if let Some(s) = self.servers.get_mut(&id) {
                    s.worker_available = false;
                }
            }
        }
        if !removed.is_empty() {
            super::transact(out, super::Then::Changed, move |s| {
                removed.iter().try_for_each(|&id| s.forget_server(id))
            });
        }
        self.prune_selection();
        self.start_servers(out);
        if let Some((id, has_password)) = connect {
            if let Some(s) = self.servers.get_mut(&id) {
                s.password_needed &= !has_password;
            }
            out.push(Msg::Server(ServerCmd::Connect(id)).dispatch());
        }
        self.sync_visible(out);
    }
}
impl Runner {
    pub(super) fn manage(&mut self, s: &S, job: Job) -> Option<Msg> {
        if let Job::List(ids, group) = job {
            return Some(self.write_group(s, &ids, group.as_deref()));
        }
        let f = s.windows[&Win::Main].server_form.as_deref()?;
        let ticket = f.ticket;
        let error = |e| Msg::Remote(Tested(ticket, Failed(e)));
        let entry = match f.entry() {
            Ok(e) => e,
            Err(e) => return Some(error(e)),
        };
        let id = entry.id;
        let same = s
            .settings
            .server(id)
            .is_some_and(|old| same_target(old, &entry));
        let typed = &f.fields[7].text;
        let password = entry
            .password_login
            .then_some(typed)
            .filter(|p| !p.is_empty());
        if let Job::Probe(request, install) = job {
            if request != ticket {
                return None;
            }
            let saved = || same.then(|| self.passwords.password(id)).flatten();
            let pass = password.cloned().or_else(saved);
            let (target, once) = match self.test_target(f, &entry, pass) {
                Ok(t) => t,
                Err(e) => return Some(error(e.to_string())),
            };
            let (run, probe, answers) = (
                self.workers.run(),
                self.workers.probe(),
                self.passwords.shared(),
            );
            let command = install
                .then(ssh::released_version)
                .flatten()
                .map(ssh::install_command);
            let pending = if install { Installing } else { Testing };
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
            return self
                .background(Box::new(work))
                .or(Some(Msg::Remote(Tested(ticket, pending))));
        }
        let mut settings = s.settings.clone();
        let path = self.state_path.with_file_name("settings.toml");
        if password.is_some()
            && let Err(e) = self.passwords.listen()
        {
            return Some(error(e.to_string()));
        }
        let result = if f.id.is_some() {
            settings.update_server(entry, &path)
        } else {
            settings.add_server(entry, &path)
        };
        if let Err(e) = result {
            return Some(error(e.to_string()));
        }
        if !same {
            self.passwords.revoke(id);
        }
        if let Some(p) = password
            && let Err(e) = self.passwords.set(id, p.clone())
        {
            return Some(error(e.to_string()));
        }
        Some(Msg::Remote(Listed(
            settings.servers,
            Some((id, self.passwords.has(id))),
        )))
    }
    fn test_target(
        &mut self,
        f: &Form,
        e: &ServerEntry,
        password: Option<String>,
    ) -> std::io::Result<(muxy_client::SshTarget, Option<String>)> {
        let target = ssh::ssh_target(e, self.proxy.as_ref())?;
        if target.is_custom_command() {
            return Ok((target, None));
        }
        if e.password_login && password.is_none() {
            return Err(std::io::Error::other(
                tr!("Enter the password to test logging in with it.").into_owned(),
            ));
        }
        let login = e.password_login.then(|| target.login()).transpose()?;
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
