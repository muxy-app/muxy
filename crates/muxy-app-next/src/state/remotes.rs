mod form;
mod pairing;
use muxy_protocol::Paired;
pub(super) use pairing::Pairing;
use pairing::Request;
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
use std::time::Duration;
#[derive(Clone)]
pub(crate) enum Action {
    Manage,
    Pair(String),
    Paired(Box<Request>, Result<Paired, String>),
    Saved(
        Box<Request>,
        Result<Vec<ServerEntry>, String>,
        Option<ServerId>,
    ),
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
    Listed(Vec<ServerEntry>, Option<(ServerId, bool)>, Vec<ServerId>),
}
pub(super) enum Job {
    Pair(Box<Request>, Option<Paired>),
    List(Vec<ServerId>, Option<String>),
    Save,
    Probe(ServerId, Option<String>),
}
pub(crate) fn send(a: Action) -> impl Fn(&mut Desktop, &mut Tx) + Clone {
    move |d, tx| {
        dispatch(d, Msg::Remote(a.clone()), tx);
    }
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
            Action::Paired(r, Ok(p)) => self.accepted(r, p, out),
            Action::Paired(r, Err(e)) | Action::Saved(r, Err(e), _) => {
                self.pair_result(&r, Some(e), out);
            }
            Action::Saved(r, Ok(entries), id) => {
                self.pair_result(&r, None, out);
                self.refresh_servers(entries, id.map(|i| (i, false)), out);
            }
            Save if self.editor().is_some_and(|f| f.mode == form::Mode::Pair) => {
                self.pair_server(out);
            }
            Edit(id) => self.open_server(id, None, out),
            Action::Pair(link) => self.open_server(None, Some(link), out),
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
                    } else if (2..=5).contains(&i) {
                        let after = Some(Duration::from_millis(250));
                        out.push(Effect::Timer(TimerKey::Identity, after));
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
                    let cmd = ssh::install_command(v);
                    let job = Effect::Manage(Job::Probe(f.ticket, Some(cmd)));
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
                out.push(Effect::Manage(Job::Probe(f.ticket, None)));
            }
            Listed(entries, connect, forgotten) => {
                if connect.is_some() {
                    self.windows.entry(Win::Main).or_default().server_form = None;
                }
                self.refresh_servers(entries, connect, out);
                if !forgotten.is_empty() {
                    super::transact(out, super::Then::Changed, move |s| {
                        forgotten.iter().try_for_each(|&id| s.forget_server(id))
                    });
                }
            }
            other => self.group_action(other, out),
        }
        out.push(Effect::RedrawShared);
    }
    fn open_server(&mut self, id: Option<ServerId>, link: Option<String>, out: &mut Effects) {
        let entry = id.and_then(|id| self.settings.server(id));
        if id.is_some() && entry.is_none() {
            return;
        }
        let mut f = Form::new(entry);
        if link.is_some() || entry.is_some_and(|e| e.paired.is_some()) {
            f.mode = form::Mode::Pair;
            f.fields[2] = TextEdit::new(link.unwrap_or_default());
        }
        let key = f.focus_key();
        self.windows.entry(Win::Main).or_default().server_form = Some(Box::new(f));
        out.push(Effect::Activate(Win::Main));
        out.push(Effect::FocusField(key.into()));
        self.find_identity(out);
    }
    pub(super) fn find_identity(&mut self, out: &mut Effects) {
        if let Some(f) = self
            .editor()
            .filter(|f| f.automatic && f.mode == form::Mode::Ssh)
            && let Ok(entry) = f.entry()
            && let Ok(ssh) = ssh::ssh_target(&entry, None)
        {
            let ticket = f.ticket;
            out.push(Effect::Background(Box::new(move || {
                let path = ssh.default_identity().ok().flatten().unwrap_or_default();
                Msg::Remote(Identity(ticket, path.display().to_string()))
            })));
        }
    }
    fn refresh_servers(
        &mut self,
        entries: Vec<ServerEntry>,
        connect: Option<(ServerId, bool)>,
        out: &mut Effects,
    ) {
        for e in std::mem::replace(&mut self.settings.servers, entries) {
            let id = e.id;
            let new = self.settings.server(id);
            if new.is_some_and(|n| same_target(&e, n)) {
                continue;
            }
            if connect.map(|v| v.0) != Some(id) {
                out.push(Effect::RevokePassword(id));
            }
            if new.is_none() {
                self.cancel_remote(id);
                self.server_command(ServerCmd::Remove(id), out);
            } else {
                self.retire(id, out);
                if let Some(s) = self.servers.get_mut(&id) {
                    s.worker_available = false;
                }
            }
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
        if let Job::Pair(r, p) = job {
            let result = r.save(self, s, p.as_ref());
            return Some(Msg::Remote(match result {
                Ok((entries, connect)) => Action::Saved(r, Ok(entries), connect),
                Err(e) => {
                    let error = if p.is_some() {
                        tr!("The other computer accepted the pairing, but it couldn't be saved: %@. Fix that and pair again with the same link.",e.to_string()).into_owned()
                    } else {
                        e.to_string()
                    };
                    Action::Saved(r, Err(error), None)
                }
            }));
        }
        if let Job::List(ids, group) = job {
            return Some(self.write_group(s, ids, group.as_deref()));
        }
        let f = s.windows[&Win::Main].server_form.as_deref()?;
        if matches!(job, Job::Probe(id, _) if id != f.ticket) {
            return None;
        }
        let result = self.submit(s, f, job);
        Some(result.unwrap_or_else(|e| Msg::Remote(Tested(f.ticket, Failed(e.to_string())))))
    }
    fn submit(&mut self, s: &S, f: &Form, job: Job) -> Result<Msg, Box<dyn std::error::Error>> {
        let entry = f.entry()?;
        let id = entry.id;
        let old = s.settings.server(id);
        let same = old.is_some_and(|old| same_target(old, &entry));
        let typed = &f.fields[7].text;
        let mut pass = (entry.password_login && !typed.is_empty()).then(|| typed.clone());
        if let Job::Probe(ticket, command) = job {
            if same && pass.is_none() {
                pass = self.passwords.password(id);
            }
            let (target, once) = self.test_target(f, &entry, pass)?;
            let run = self.workers.run();
            let probe = self.workers.probe();
            let answers = self.passwords.shared();
            let pending = command.as_ref().map_or(Testing, |_| Installing);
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
            let msg = Msg::Remote(Tested(ticket, pending));
            return Ok(self.background(Box::new(work)).unwrap_or(msg));
        }
        if pass.is_some() {
            self.passwords.listen()?;
        }
        let mut settings = s.settings.clone();
        let path = self.state_path.with_file_name("settings.toml");
        if f.id.is_some() {
            settings.update_server(entry, &path)?;
        } else {
            settings.add_server(entry, &path)?;
        }
        if !same {
            self.passwords.revoke(id);
        }
        if let Some(p) = pass {
            self.passwords.set(id, p)?;
        }
        let saved = Some((id, self.passwords.has(id)));
        Ok(Msg::Remote(Listed(settings.servers, saved, vec![])))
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
        let approved = match &f.result {
            Some(UntrustedHost(p)) => Some(p.clone()),
            _ => None,
        };
        let (token, askpass) = self.passwords.for_test(password, login, approved)?;
        let target = target.with_host_key_prompt().with_askpass(askpass);
        Ok((target, Some(token)))
    }
}
