use std::sync::atomic::{AtomicU64, Ordering};

use muxy_app_core::ServerId;
use muxy_app_core::settings::ServerEntry;
use muxy_client::SshTarget;
use muxy_core::capability::Feature;
use muxy_ui::runtime::{self, AnyWindowHandle, Context};
use muxy_ui::task::then;
use muxy_ui::toast::ToastKind;

use super::{AppModel, ConnectionState, Quitting, ServerStatus};
use crate::l10n::tr;

#[derive(Clone, Debug)]
pub(crate) struct RemoteServer {
    pub(crate) entry: ServerEntry,
    pub(crate) needs_password: bool,
    pub(crate) status: ServerStatus,
    pub(crate) error: Option<String>,
    pub(crate) missing: bool,
    pub(crate) incompatible: bool,
    pub(crate) install: Option<Install>,
    pub(crate) outdated: Option<super::Outdated>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingRemote {
    pub(crate) server: ServerId,
    pub(crate) intent: RemoteIntent,
    pub(crate) asked: std::time::Instant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RemoteIntent {
    Folders(crate::views::project_picker::Purpose),
    HomeTab,
}

impl PendingRemote {
    pub(crate) fn new(server: ServerId, intent: RemoteIntent) -> Self {
        Self {
            server,
            intent,
            asked: std::time::Instant::now(),
        }
    }
}

static NEXT_INSTALL: AtomicU64 = AtomicU64::new(0);

fn refused_password(destination: &str) -> String {
    tr!(
        "SSH refused the login to %@. Check the password and try again.",
        destination
    )
    .to_string()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Install {
    Running(u64),
    Failed(String),
    Updating,
    UpdateFailed(String),
}

impl Install {
    pub(crate) fn active(&self) -> bool {
        matches!(self, Self::Running(_) | Self::Updating)
    }
}

pub(crate) use muxy_desktop_core::remote_servers::{
    VERSION_COMMAND, incompatible_guidance, manual_update_command, released_version,
};

pub(crate) use muxy_desktop_core::remote_servers::{
    FormError, ServerField, ServerFields, join_destination, split_destination,
};

pub(crate) fn by_group<'a, T>(
    servers: &'a [T],
    entry: impl Fn(&'a T) -> &'a ServerEntry,
) -> Vec<(Option<&'a str>, Vec<&'a T>)> {
    let mut groups: Vec<(Option<&str>, Vec<&T>)> = Vec::new();
    for server in servers {
        let group = entry(server).group.as_deref();
        match groups.iter_mut().find(|(name, _)| *name == group) {
            Some((_, members)) => members.push(server),
            None => groups.push((group, vec![server])),
        }
    }
    groups.sort_by_key(|(group, _)| group.is_none());
    groups
}

pub(crate) use muxy_desktop_core::remote_servers::{ConnectionTest, group_name};

impl AppModel {
    pub(crate) fn remote_servers(&self) -> Vec<RemoteServer> {
        self.settings
            .servers
            .iter()
            .map(|entry| {
                let runtime = self.servers.get(entry.id);
                RemoteServer {
                    entry: entry.clone(),
                    needs_password: entry.password_login && !self.servers.passwords.has(entry.id),
                    status: self.status_of(entry.id),
                    error: runtime.and_then(|runtime| runtime.error.clone()),
                    missing: runtime.is_some_and(|runtime| {
                        runtime.failure == Some(muxy_client::RemoteReason::NotInstalled)
                    }),
                    incompatible: runtime.is_some_and(|runtime| {
                        runtime.failure == Some(muxy_client::RemoteReason::Incompatible)
                    }),
                    install: runtime.and_then(|runtime| runtime.install.clone()),
                    outdated: self.outdated(entry.id),
                }
            })
            .collect()
    }

    pub(crate) fn server_probe(&self, destination: &str) -> Option<&ConnectionTest> {
        self.server_probe
            .as_ref()
            .filter(|(tried, _)| tried == destination.trim())
            .map(|(_, probe)| probe)
    }

    pub(crate) fn save_remote_server(
        &mut self,
        id: Option<ServerId>,
        form: &ServerFields,
        cx: &mut Context<Self>,
    ) -> Result<ServerId, FormError<ServerField>> {
        if self.quitting != Quitting::Idle {
            return Err(tr!("Muxy is quitting").to_string().into());
        }
        self.capabilities.check(Feature::SshRemotes)?;
        if id.is_some_and(|id| self.settings.server(id).is_none()) {
            return Err(tr!("This remote server is no longer listed")
                .to_string()
                .into());
        }
        let entry = form.entry(id)?;
        let server = entry.id;
        let changed = self
            .settings
            .server(server)
            .is_some_and(|saved| saved.ssh != entry.ssh);
        if changed && entry.password_login && form.password.is_empty() {
            return Err(FormError::at(
                ServerField::Password,
                tr!("Enter the password for the new address.").to_string(),
            ));
        }
        let replace = entry.password_login && !form.password.is_empty();
        if replace {
            self.servers
                .passwords
                .listen()
                .map_err(|error| error.to_string())?;
        }
        let path = self.path.with_file_name("settings.toml");
        if id.is_some() {
            self.settings.update_server(entry, &path)
        } else {
            self.settings.add_server(entry, &path)
        }
        .map_err(|error| error.to_string())?;
        if replace && let Some(saved) = self.settings.server(server) {
            self.servers.passwords.set(saved, form.password.clone());
        }
        self.sync_servers(cx);
        self.connect_on_demand(server, cx);
        Ok(server)
    }

    pub(super) fn sync_servers(&mut self, cx: &mut Context<Self>) {
        let listed = self.settings.servers.clone();
        let unlisted: Vec<_> = self
            .servers
            .ids()
            .into_iter()
            .filter(|server| !server.is_local() && self.settings.server(*server).is_none())
            .collect();
        let hidden = !unlisted.is_empty();
        for server in unlisted {
            self.servers.passwords.revoke(server);
            self.disconnect(server, cx);
            self.servers.remove(server);
        }
        if hidden {
            self.sync_visible(cx);
        }
        for entry in listed {
            if !entry.password_login {
                self.servers.passwords.revoke(entry.id);
            }
            let target = self.servers.target(&entry).ok();
            let Some(runtime) = self.servers.get(entry.id) else {
                self.servers.restart(&entry);
                continue;
            };
            if runtime.target == target {
                continue;
            }
            let connected = runtime.connection != ConnectionState::Disconnected;
            self.disconnect(entry.id, cx);
            self.servers.restart(&entry);
            if connected {
                self.connect_server(entry.id, cx);
            }
        }
        self.sync_preferences(cx);
        cx.notify();
    }

    pub(crate) fn connect_remote_server(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if server.is_local() {
            return;
        }
        if self.servers.get(server).is_none() {
            self.sync_servers(cx);
        }
        self.connect_server(server, cx);
    }

    pub(crate) fn test_remote_server(
        &mut self,
        id: Option<ServerId>,
        form: &ServerFields,
        cx: &mut Context<Self>,
    ) {
        self.run_server_probe(id, form, None, None, cx);
    }

    pub(crate) fn trust_test_server(
        &mut self,
        id: Option<ServerId>,
        form: &ServerFields,
        cx: &mut Context<Self>,
    ) {
        let Ok(destination) = form.destination() else {
            return;
        };
        let Some(ConnectionTest::UntrustedHost(prompt)) = self.server_probe(&destination) else {
            return;
        };
        self.run_server_probe(id, form, None, Some(prompt.clone()), cx);
    }

    pub(crate) fn clear_server_probe(&mut self) {
        self.server_probe = None;
        self.server_probe_generation = self.server_probe_generation.wrapping_add(1);
    }

    pub(crate) fn install_test_server(
        &mut self,
        id: Option<ServerId>,
        form: &ServerFields,
        source: crate::remote_install::Source,
        cx: &mut Context<Self>,
    ) {
        self.run_server_probe(id, form, Some(source), None, cx);
    }

    fn run_server_probe(
        &mut self,
        id: Option<ServerId>,
        form: &ServerFields,
        install: Option<crate::remote_install::Source>,
        trusted_host: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.clear_server_probe();
        let generation = self.server_probe_generation;
        let entry = match self
            .capabilities
            .check(Feature::SshRemotes)
            .map_err(FormError::from)
            .and_then(|()| form.entry(id))
        {
            Ok(entry) => entry,
            Err(error) => {
                self.refuse_server_probe(form.probe_key(), error, cx);
                return;
            }
        };
        let destination = entry.destination().to_owned();
        let target = match self.test_target(&entry, form, trusted_host) {
            Ok(target) => target,
            Err(error) => {
                self.refuse_server_probe(destination, error, cx);
                return;
            }
        };
        let (target, once) = target;
        let answers = self.servers.passwords.shared();
        let password_login = entry.password_login;
        let pending = if install.is_some() {
            ConnectionTest::Installing
        } else {
            ConnectionTest::Testing
        };
        self.server_probe = Some((destination.clone(), pending.clone()));
        self.sync_preferences(cx);
        let probe = self.servers.probe();
        let run = self.servers.run();
        let result = cx.background_executor().spawn(async move {
            let installed = install.map_or(Ok(()), |source| {
                run(&target, &source.command(), source.archive()).map(drop)
            });
            let result = match installed {
                Err(error) => ConnectionTest::InstallFailed(error),
                Ok(()) => match probe(&target) {
                    Ok(version) => ConnectionTest::Succeeded(version),
                    Err(crate::boot::ProbeFailure::NotInstalled(error)) => {
                        ConnectionTest::NotInstalled(error)
                    }
                    Err(crate::boot::ProbeFailure::Refused(error)) => {
                        ConnectionTest::Failed(if password_login {
                            refused_password(target.destination())
                        } else {
                            error
                        })
                    }
                    Err(crate::boot::ProbeFailure::Other(error)) => ConnectionTest::Failed(error),
                },
            };
            if let Some(once) = once
                && let Some(prompt) = crate::askpass::Passwords::finish_test(&answers, &once)
            {
                return ConnectionTest::UntrustedHost(prompt);
            }
            result
        });
        then(cx, result, move |model, result, cx| {
            if model.server_probe_generation == generation {
                model.server_probe = Some((destination, result));
                model.sync_preferences(cx);
                cx.notify();
            }
        })
        .detach();
    }

    fn refuse_server_probe(
        &mut self,
        tried: String,
        error: FormError<ServerField>,
        cx: &mut Context<Self>,
    ) {
        if error.field.is_some()
            && matches!(
                self.overlay,
                Some(crate::views::overlays::Overlay::ServerForm(_))
            )
        {
            self.show_server_form_error(error, cx);
        } else {
            self.server_probe = Some((tried, ConnectionTest::Failed(error.message)));
            self.sync_preferences(cx);
        }
    }

    fn test_target(
        &mut self,
        entry: &ServerEntry,
        form: &ServerFields,
        trusted_host: Option<String>,
    ) -> Result<(SshTarget, Option<String>), FormError<ServerField>> {
        let target = super::servers::ssh_target(entry, self.servers.proxy.as_ref())
            .map_err(|error| error.to_string())?;
        if target.is_custom_command() {
            return Ok((target, None));
        }
        let target = target.with_host_key_prompt();
        let (password, login) = if entry.password_login {
            let password = if form.password.is_empty() {
                self.servers.passwords.password(entry)
            } else {
                Some(form.password.clone())
            }
            .ok_or_else(|| {
                FormError::at(
                    ServerField::Password,
                    tr!("Enter the password to test logging in with it.").to_string(),
                )
            })?;
            (
                Some(password),
                Some(target.login().map_err(|error| error.to_string())?),
            )
        } else {
            (None, None)
        };
        let (token, askpass) = self
            .servers
            .passwords
            .for_test(password, login, trusted_host)
            .map_err(|error| error.to_string())?;
        Ok((target.with_askpass(askpass), Some(token)))
    }

    pub(crate) fn confirm_forget_servers(
        &mut self,
        servers: Vec<ServerId>,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let servers: Vec<_> = servers
            .into_iter()
            .filter(|server| self.server_name(*server).is_some())
            .collect();
        let name = match servers.as_slice() {
            [] => return,
            [server] => self.server_name(*server).map(str::to_owned),
            _ => None,
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        let count = servers.len();
        self.ask_once(
            super::dialogs::Question::ForgetServers(servers.clone()),
            window,
            async move |parent, cx| match name {
                Some(name) => crate::views::confirm::prompt_forget_server(parent, &name, cx).await,
                None => crate::views::confirm::prompt_forget_servers(parent, count, cx).await,
            },
            move |model, response, cx| {
                let result = match response {
                    Ok(true) => model.forget_remote_servers(&servers, cx),
                    Ok(false) => Ok(()),
                    Err(error) => Err(error),
                };
                if let Err(error) = result {
                    model.fail(error, cx);
                }
            },
            cx,
        );
    }

    pub(crate) fn forget_remote_servers(
        &mut self,
        servers: &[ServerId],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.quitting != Quitting::Idle {
            return Err(tr!("Muxy is quitting").to_string());
        }
        let taken = self.take_pairings(servers)?;
        let path = self.path.with_file_name("settings.toml");
        if let Err(error) = self.settings.remove_servers(servers, &path) {
            self.restore_pairings(&taken);
            return Err(error.to_string());
        }
        self.remote_selection
            .retain(|selected| !servers.contains(selected));
        self.sync_servers(cx);
        let forgotten = self.edit_project(
            |state| {
                servers
                    .iter()
                    .try_for_each(|server| state.forget_server(*server))
            },
            cx,
        );
        if forgotten {
            self.select_listed_project(cx);
        }
        Ok(())
    }

    pub(crate) fn move_remote_servers(
        &mut self,
        servers: &[ServerId],
        group: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.quitting != Quitting::Idle {
            return Err(tr!("Muxy is quitting").to_string());
        }
        let group = group.and_then(group_name);
        let listed = &self.settings.servers;
        let before = listed
            .iter()
            .rposition(|entry| entry.group == group && !servers.contains(&entry.id))
            .and_then(|last| {
                listed[last + 1..]
                    .iter()
                    .find(|entry| !servers.contains(&entry.id))
            })
            .map(|entry| entry.id);
        let path = self.path.with_file_name("settings.toml");
        self.settings
            .place_servers(servers, group.as_deref(), before, &path)
            .map_err(|error| error.to_string())?;
        self.sync_servers(cx);
        Ok(())
    }

    pub(crate) fn regroup_remote_servers(
        &mut self,
        servers: &[ServerId],
        group: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.quitting != Quitting::Idle {
            return Err(tr!("Muxy is quitting").to_string());
        }
        let group = group.and_then(group_name);
        let path = self.path.with_file_name("settings.toml");
        self.settings
            .set_servers_group(servers, group.as_deref(), &path)
            .map_err(|error| error.to_string())?;
        self.sync_servers(cx);
        Ok(())
    }

    pub(crate) fn delete_server_group(&mut self, servers: &[ServerId], cx: &mut Context<Self>) {
        if let Err(error) = self.regroup_remote_servers(servers, None, cx) {
            self.fail(error, cx);
        }
    }

    pub(crate) fn can_disconnect_remote(&self, server: ServerId) -> bool {
        !server.is_local()
            && self.servers.get(server).is_some_and(|runtime| {
                !runtime.stopping
                    && (runtime.connection != ConnectionState::Disconnected
                        || runtime.retry.waiting())
            })
    }

    pub(crate) fn disconnect_remote_servers(
        &mut self,
        servers: &[ServerId],
        cx: &mut Context<Self>,
    ) {
        for &server in servers {
            if self.can_disconnect_remote(server) {
                self.retire_remote_connection(server, cx);
            }
        }
        self.sync_preferences(cx);
        cx.notify();
    }

    pub(super) fn retire_remote_connection(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        let Some(generation) = runtime.generation.checked_add(1) else {
            return;
        };
        runtime.generation = generation;
        runtime.retry.hold();
        runtime.stopping = false;
        runtime.catalog.identified = false;
        runtime.error = None;
        runtime.failure = None;
        if let Some(worker) = &runtime.work {
            let _ = worker.send((generation, super::Work::Disconnect));
        }
        if self
            .pending_remote
            .is_some_and(|pending| pending.server == server)
        {
            self.pending_remote = None;
        }
        self.disconnect(server, cx);
    }

    pub(crate) fn confirm_install_server(
        &mut self,
        server: ServerId,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let (Some(name), Some(version)) = (
            self.server_name(server).map(str::to_owned),
            released_version(),
        ) else {
            return;
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        self.ask_once(
            super::dialogs::Question::InstallServer(server),
            window,
            async move |parent, cx| {
                let source = crate::remote_install::Source::Release(version.into());
                crate::views::confirm::prompt_install_server(parent, &name, &source, cx).await
            },
            move |model, response, cx| match response {
                Ok(true) => model.install_server(server, version, cx),
                Ok(false) => {}
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
    }

    pub(crate) fn install_server(
        &mut self,
        server: ServerId,
        version: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        let Some(crate::boot::Target::Ssh(target)) = runtime.target.clone() else {
            return;
        };
        if runtime.install.as_ref().is_some_and(Install::active) {
            return;
        }
        let token = NEXT_INSTALL.fetch_add(1, Ordering::Relaxed);
        runtime.install = Some(Install::Running(token));
        self.sync_preferences(cx);
        let run = self.servers.run();
        let command = crate::remote_install::Source::Release(version.into()).command();
        let result = cx
            .background_executor()
            .spawn(async move { run(&target, &command, None).map(drop) });
        then(cx, result, move |model, result, cx| {
            let Some(runtime) = model
                .servers
                .get_mut(server)
                .filter(|runtime| runtime.install == Some(Install::Running(token)))
            else {
                return;
            };
            match result {
                Ok(()) => {
                    runtime.install = None;
                    runtime.failure = None;
                    runtime.error = None;
                    model.connect_server(server, cx);
                }
                Err(error) => runtime.install = Some(Install::Failed(error)),
            }
            model.sync_preferences(cx);
            cx.notify();
        })
        .detach();
    }

    pub(super) fn explain_incompatible(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let name = self.server_label(server);
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        runtime.error = Some(incompatible_guidance(&name, None));
        let Some(target) = runtime.connection_ssh_target().cloned() else {
            return;
        };
        let generation = runtime.generation;
        let run = self.servers.run();
        let version = cx
            .background_executor()
            .spawn(async move { run(&target, VERSION_COMMAND, None) });
        then(cx, version, move |model, result, cx| {
            let Ok(printed) = result else {
                return;
            };
            let version = printed.trim().trim_start_matches("muxy").trim().to_owned();
            let Some(runtime) = model.servers.get_mut(server) else {
                return;
            };
            if runtime.generation == generation
                && runtime.failure == Some(muxy_client::RemoteReason::Incompatible)
                && !version.is_empty()
            {
                runtime.error = Some(incompatible_guidance(&name, Some(&version)));
                cx.notify();
            }
        })
        .detach();
    }

    pub(crate) fn copy_update_command(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = released_version() {
            cx.write_to_clipboard(runtime::ClipboardItem::new_string(manual_update_command(
                version,
            )));
            self.show_notice(tr!("Copied the update command").to_string(), cx);
        }
    }

    pub(crate) fn reconnect_remote_server(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if self.connection(server) != ConnectionState::Disconnected {
            self.disconnect(server, cx);
        }
        self.connect_remote_server(server, cx);
    }

    pub(crate) fn reconnect_remote_servers(
        &mut self,
        servers: &[ServerId],
        cx: &mut Context<Self>,
    ) {
        let (asking, ready): (Vec<_>, Vec<_>) = servers
            .iter()
            .copied()
            .filter(|server| self.server_name(*server).is_some())
            .partition(|server| {
                self.settings
                    .server(*server)
                    .is_some_and(|entry| entry.password_login)
                    && !self.servers.passwords.has(*server)
            });
        for server in ready.into_iter().chain(asking.into_iter().take(1)) {
            self.reconnect_remote_server(server, cx);
        }
    }

    pub(crate) fn connect_for(
        &mut self,
        server: ServerId,
        intent: RemoteIntent,
        cx: &mut Context<Self>,
    ) {
        let waiting = self
            .pending_remote
            .is_some_and(|pending| pending.server == server && pending.intent == intent);
        self.pending_remote = Some(PendingRemote::new(server, intent));
        self.connect_remote_server(server, cx);
        if !waiting && self.connection(server) == ConnectionState::Connecting {
            let name = self.server_label(server);
            self.show_toast_as(
                ToastKind::Info,
                tr!("Connecting to %@…", name).to_string(),
                None,
                cx,
            );
        }
    }

    pub(crate) fn report_dropped_request(
        &mut self,
        pending: PendingRemote,
        error: &str,
        cx: &mut Context<Self>,
    ) {
        if pending.server.is_local() {
            return;
        }
        let name = self.server_label(pending.server);
        let title = match pending.intent {
            RemoteIntent::Folders(crate::views::project_picker::Purpose::AddProject) => {
                tr!("Couldn't add a project on %@", name)
            }
            RemoteIntent::Folders(crate::views::project_picker::Purpose::NewTab)
            | RemoteIntent::HomeTab => tr!("Couldn't open a tab on %@", name),
        };
        self.fail_detail(title.to_string(), error, cx);
    }

    pub(crate) fn resume_remote(&mut self, server: ServerId, cx: &mut Context<Self>) {
        const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);
        let Some(pending) = self
            .pending_remote
            .filter(|pending| pending.server == server)
        else {
            return;
        };
        let elsewhere = self
            .overlay
            .as_ref()
            .is_some_and(|overlay| !matches!(overlay, crate::views::overlays::Overlay::Onboarding));
        if elsewhere || pending.asked.elapsed() > PATIENCE {
            self.pending_remote = None;
            return;
        }
        match pending.intent {
            RemoteIntent::Folders(purpose) => self.open_remote_folders(server, purpose, cx),
            RemoteIntent::HomeTab if self.state.server_home_directory(server).is_some() => {
                self.new_home_tab(server, cx);
            }
            RemoteIntent::HomeTab => {}
        }
    }

    pub(crate) fn restart_patience(&mut self, server: ServerId) {
        if let Some(pending) = &mut self.pending_remote
            && pending.server == server
        {
            pending.asked = std::time::Instant::now();
        }
    }

    pub(crate) fn remember_password(
        &mut self,
        server: ServerId,
        password: String,
        cx: &mut Context<Self>,
    ) {
        self.restart_patience(server);
        let Some(entry) = self
            .settings
            .server(server)
            .filter(|entry| entry.password_login)
        else {
            return;
        };
        match self.servers.passwords.listen() {
            Ok(()) => {
                self.servers.passwords.set(entry, password);
                self.connect_remote_server(server, cx);
            }
            Err(error) => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.error =
                        Some(tr!("Could not take the password: %@", error.to_string()).to_string());
                }
                self.sync_preferences(cx);
                cx.notify();
            }
        }
    }

    pub(crate) fn cancel_password_login(&mut self, server: ServerId, cx: &mut Context<Self>) {
        self.pending_remote = None;
        self.forget_session_link(server);
        if self.can_disconnect_remote(server) {
            self.servers.passwords.forget(server);
            self.retire_remote_connection(server, cx);
        }
    }

    pub(super) fn name_refused_password(
        &self,
        server: ServerId,
        reason: Option<muxy_client::RemoteReason>,
    ) -> Option<String> {
        reason.filter(|reason| *reason == muxy_client::RemoteReason::AuthenticationFailed)?;
        let entry = self
            .settings
            .server(server)
            .filter(|entry| entry.password_login)?;
        Some(refused_password(&entry.ssh))
    }

    pub(crate) fn accepts_prompts(&self) -> bool {
        !self.quitting() && !self.dialogs.is_open()
    }

    pub(crate) fn status_of(&self, server: ServerId) -> ServerStatus {
        if server.is_local() {
            if self.updates.replacing() {
                return ServerStatus::Restarting;
            }
            if self.server_preferences.control_busy {
                return ServerStatus::Stopping;
            }
        } else if self
            .servers
            .get(server)
            .is_some_and(|runtime| runtime.stopping)
        {
            return ServerStatus::Stopping;
        }
        match self.connection(server) {
            ConnectionState::Ready => ServerStatus::Connected,
            ConnectionState::Connecting => ServerStatus::Connecting,
            ConnectionState::Disconnected => ServerStatus::Disconnected,
        }
    }
}
