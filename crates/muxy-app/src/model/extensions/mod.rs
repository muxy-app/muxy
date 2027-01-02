mod app;
mod authoring;
mod background;
mod calls;
mod checks;
mod commands;
mod consent;
mod controls;
mod events;
mod http;
mod installs;
mod items;
mod pages;
mod scripts;
mod surfaces;
#[cfg(test)]
mod tests;
mod updates;
mod workspace;
mod worktrees;

pub(crate) use checks::UpdateCheck;
pub(crate) use commands::{ExtensionShortcut, RunCommand};
pub(crate) use installs::{ActiveInstall, FinishedInstall};
pub(crate) use items::{Item, Placement};
pub(crate) use pages::is_page_verb;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use muxy_app_core::extensions::{
    AUDIT_LOG, AuditLog, Grants, Registry, Request, Rule, required_permission,
};
use muxy_app_core::settings::{CustomCommand, RunIn};
use muxy_app_core::{PaneContent, ServerId};
use muxy_core::capability::Feature;
use muxy_desktop_core::extensions::{local, logs};
use muxy_protocol::ProjectId;
use muxy_ui::runtime::{self, Context, Entity, Window};
use muxy_ui::task::then;
use serde_json::{Map, Value, json};

use super::AppModel;
use crate::l10n::tr;
use crate::views::webview::{Request as PageRequest, Webview};

fn approved_command(command: &CustomCommand) -> [(&'static str, Value); 3] {
    [
        ("command", json!(command.command)),
        ("runIn", json!(command.run_in)),
        ("pressEnter", json!(command.press_enter)),
    ]
}

pub(crate) struct Runtime {
    pub registry: Registry,
    grants: Result<Grants, String>,
    local: local::Local,
    local_revision: u64,
    pub epoch: u64,
    epochs: HashMap<String, u64>,
    clients: HashMap<ServerId, muxy_client::Client>,
    connection_installs: HashMap<ServerId, u64>,
    next_install: u64,
    pub(crate) installs: installs::Installs,
    checks: checks::Checks,
    opening: HashSet<(ServerId, u64)>,
    scripts: HashMap<u64, scripts::Running>,
    backgrounds: HashMap<String, background::Background>,
    loading_scripts: usize,
    loading_backgrounds: HashSet<String>,
    jobs: HashMap<(String, String), Job>,
    cancelled_jobs: HashSet<(String, String)>,
    next: u64,
    waiting: VecDeque<consent::Waiting>,
    sheet: Option<consent::Sheet>,
    pub logs: logs::Logs,
    audit: AuditLog,
    native_modal: Option<scripts::Picker>,
    pub settings: BTreeMap<String, Map<String, Value>>,
    pub(crate) items: surfaces::Items,
    shortcuts: Vec<surfaces::Shortcut>,
    events: events::Tracker,
    gh_user: Option<(std::time::Instant, Value)>,
    runtimes_probed: bool,
}

impl Runtime {
    pub(crate) fn reserve_job(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(crate) fn new(profile: &Path) -> Self {
        Self {
            registry: Registry::empty(profile),
            grants: Err("extensions are loading".into()),
            #[cfg(not(test))]
            local: local::Local::new(profile),
            #[cfg(test)]
            local: local::Local::with_vault(profile, Box::new(tests::secrets::TestVault)),
            local_revision: 0,
            epoch: 1,
            epochs: HashMap::new(),
            clients: HashMap::new(),
            connection_installs: HashMap::new(),
            next_install: 0,
            installs: installs::Installs::default(),
            checks: checks::Checks::default(),
            opening: HashSet::new(),
            scripts: HashMap::new(),
            backgrounds: HashMap::new(),
            loading_scripts: 0,
            loading_backgrounds: HashSet::new(),
            jobs: HashMap::new(),
            cancelled_jobs: HashSet::new(),
            next: 0,
            waiting: VecDeque::new(),
            sheet: None,
            logs: logs::Logs::new(),
            audit: AuditLog::new(profile),
            native_modal: None,
            settings: BTreeMap::new(),
            items: surfaces::Items::default(),
            shortcuts: Vec::new(),
            events: events::Tracker::default(),
            gh_user: None,
            runtimes_probed: false,
        }
    }

    fn epoch_for(&self, owner: &str) -> u64 {
        self.epochs.get(owner).copied().unwrap_or(0)
    }

    pub(super) fn connection_install(&self, server: ServerId) -> Option<u64> {
        self.connection_installs.get(&server).copied()
    }

    pub(crate) fn client(&self, server: ServerId) -> Option<muxy_client::Client> {
        self.clients.get(&server).cloned()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        for (_, client) in self.clients.drain() {
            client.disconnect();
        }
    }
}

struct Job {
    id: u64,
    call: Call,
}

#[derive(Clone)]
enum Reply {
    Page(runtime::WeakEntity<Webview>, PageRequest),
    Script(u64, std::sync::mpsc::SyncSender<String>),
}

impl Reply {
    fn send(&self, result: Result<Value, String>, cx: &mut runtime::App) {
        match self {
            Self::Page(view, request) => {
                let _ = view.update(cx, |view, _| view.reply(request, result));
            }
            Self::Script(_, reply) => {
                let _ = reply.try_send(envelope(result).to_string());
            }
        }
    }

    fn key(&self) -> String {
        match self {
            Self::Page(view, request) => {
                format!("page:{:?}:{}", view.entity_id(), request.generation)
            }
            Self::Script(id, _) => format!("script:{id}"),
        }
    }
}

fn envelope(result: Result<Value, String>) -> Value {
    match result {
        Ok(value) => json!({"ok":true,"value":value}),
        Err(error) => json!({"ok":false,"cancelled":error == "cancelled","error":error}),
    }
}

#[derive(Clone)]
struct Call {
    owner: String,
    epoch: u64,
    generation: u64,
    project: ProjectId,
    verb: String,
    args: Value,
    reply: Reply,
    approved: bool,
}

impl AppModel {
    pub(crate) fn extension_client(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let (sender, receiver) = async_channel::bounded(1);
        let generation = self.generation(server);
        if self.extensions.opening.contains(&(server, generation)) {
            return;
        }
        if !self.send(server, crate::boot::Work::ExtensionConnection(sender), cx) {
            return;
        }
        self.extensions.opening.insert((server, generation));
        cx.spawn(async move |model, cx| {
            let connected = receiver.recv().await;
            let _ = model.update(cx, |model, _| {
                model.extensions.opening.remove(&(server, generation));
            });
            let Ok(connected) = connected else {
                return;
            };
            let connected = connected.and_then(|client| {
                let events = client.events().ok_or("extension events already taken")?;
                let (sender, receiver) = async_channel::bounded(64);
                std::thread::Builder::new()
                    .name("extension-events".into())
                    .spawn(move || {
                        for event in events {
                            if matches!(
                                event,
                                muxy_client::ClientEvent::FilesChanged { .. }
                                    | muxy_client::ClientEvent::Disconnected
                            ) && sender.send_blocking(event).is_err()
                            {
                                break;
                            }
                        }
                    })
                    .map_err(|error| error.to_string())?;
                Ok((client, receiver))
            });
            let (client, events) = match connected {
                Ok(connected) => connected,
                Err(error) => {
                    let _ = model.update(cx, |model, _| {
                        let message = model.server_message(server, &error);
                        model.extension_log("", format!("[muxy] {message}"));
                    });
                    return;
                }
            };
            let installed = model
                .update(cx, |model, cx| {
                    if model.generation(server) != generation || !model.ready(server) {
                        return None;
                    }
                    model.disconnect_extensions(server);
                    model.extensions.next_install += 1;
                    let install = model.extensions.next_install;
                    model.extensions.clients.insert(server, client.clone());
                    model.extensions.connection_installs.insert(server, install);
                    model.extension_connected(server, cx);
                    Some(install)
                })
                .ok()
                .flatten();
            let Some(install) = installed else {
                client.disconnect();
                return;
            };
            drop(client);
            while let Ok(event) = events.recv().await {
                if model
                    .update(cx, |model, cx| {
                        if model.generation(server) != generation
                            || model.extensions.connection_installs.get(&server) != Some(&install)
                        {
                            return;
                        }
                        match event {
                            muxy_client::ClientEvent::FilesChanged { project, changes } => {
                                model.extension_files_changed(project, changes, cx);
                            }
                            muxy_client::ClientEvent::Disconnected => {
                                model.disconnect_extensions(server);
                                let message = model
                                    .server_message(server, "extension server connection closed");
                                model.extension_log("", format!("[muxy] {message}"));
                                if model.ready(server) && model.quitting == super::Quitting::Idle {
                                    model.extension_client(server, cx);
                                }
                            }
                            _ => (),
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn extension_connected(&mut self, server: ServerId, cx: &mut Context<Self>) {
        self.sync_extension_events(cx);
        self.resume_remote(server, cx);
        self.check_remote_projects(server, cx);
        self.sync_project_icons(cx);
    }

    pub(super) fn disconnect_extensions(&mut self, server: ServerId) {
        self.extensions.connection_installs.remove(&server);
        if let Some(client) = self.extensions.clients.remove(&server) {
            client.disconnect();
        }
        let state = &self.state;
        self.extensions
            .events
            .forget_watches(|project| state.project_server(project) == Some(server));
    }

    fn call_server(&self, call: &Call) -> ServerId {
        self.state
            .project_server(call.project)
            .unwrap_or_else(ServerId::local)
    }

    fn call_client(&self, call: &Call) -> Option<muxy_client::Client> {
        self.extensions
            .clients
            .get(&self.call_server(call))
            .cloned()
    }

    fn probe_extension_runtimes(&mut self, cx: &mut Context<Self>) {
        if self.extensions.runtimes_probed || self.extensions.registry.active().next().is_none() {
            return;
        }
        self.extensions.runtimes_probed = true;
        let probe = cx.background_executor().spawn(async {
            [
                (
                    Feature::ExtensionScripts,
                    muxy_desktop_core::javascript::probe(),
                ),
                (
                    Feature::ExtensionWebviews,
                    super::capabilities::from_ui(muxy_ui::webview::probe()),
                ),
            ]
        });
        then(cx, probe, move |model, found, cx| {
            for (feature, capability) in found {
                if model.capabilities.has_backend(feature) && !capability.is_supported() {
                    model.capabilities.set(feature, capability);
                }
            }
            cx.notify();
        })
        .detach();
    }

    fn receive_extension_snapshot(&mut self, snapshot: local::Snapshot, cx: &mut Context<Self>) {
        if snapshot.revision <= self.extensions.local_revision {
            return;
        }
        let first_load = !self.extensions_loaded();
        let disabled: Vec<_> = self
            .extensions
            .registry
            .active()
            .filter(|extension| snapshot.registry.enabled(&extension.name).is_none())
            .map(|extension| extension.name.clone())
            .collect();
        for owner in disabled {
            self.stop_extension(&owner, cx);
        }
        self.extensions.local_revision = snapshot.revision;
        self.extensions.registry = snapshot.registry;
        self.extensions
            .checks
            .retain_installed(&self.extensions.registry);
        if first_load {
            self.start_extension_update_checks(cx);
            self.start_wanted_offers(cx);
        }
        self.probe_extension_runtimes(cx);
        self.extensions.grants = snapshot.grants;
        let changed = events::changed_settings(&self.extensions.settings, &snapshot.settings);
        self.extensions.settings = snapshot.settings;
        for (owner, key) in changed.into_iter().filter(|_| !first_load) {
            self.emit_extension_event(
                Some(&owner),
                "settings.changed",
                &events::strings([("key", key)]),
                cx,
            );
        }
        self.read_earlier_logs(cx);
        self.invalidate_webview_shortcuts();
        self.register_extension_surfaces(cx);
        self.load_extension_icons(cx);
        self.sync_backgrounds(cx);
        self.sync_extension_events(cx);
        self.close_hidden_popover(cx);
        self.sync_language(cx);
        self.sync_preferences(cx);
        self.sync_agents_panel(cx);
        cx.notify();
    }

    fn read_earlier_logs(&mut self, cx: &mut Context<Self>) {
        let extensions: Vec<_> = self
            .extensions
            .registry
            .extensions
            .values()
            .map(|extension| (extension.name.clone(), extension.directory.clone()))
            .collect();
        for (owner, root) in extensions {
            let Some(lines) = self.extensions.logs.read_earlier(&owner, &root) else {
                continue;
            };
            then(
                cx,
                async move { lines.recv().await },
                move |model, result, cx| {
                    if let Ok(lines) = result {
                        model.extensions.logs.prepend(&owner, lines);
                        cx.notify();
                    }
                },
            )
            .detach();
        }
    }

    pub(crate) fn extension_rules(&self, owner: &str) -> Vec<Rule> {
        self.extensions
            .grants
            .as_ref()
            .map_or_else(|_| Vec::new(), |grants| grants.rules(owner))
    }

    pub(crate) fn extension_trusted(&self, owner: &str) -> bool {
        self.extensions
            .grants
            .as_ref()
            .is_ok_and(|grants| grants.trusted(owner))
    }

    pub(crate) fn set_extension_trusted(
        &mut self,
        owner: &str,
        trusted: bool,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let owner = owner.to_owned();
        self.change_extensions(
            move |state| {
                if trusted && !state.registry.extensions.contains_key(&owner) {
                    return Err(tr!("extension is not installed").to_string());
                }
                state
                    .grants
                    .as_mut()
                    .map_err(|error| error.clone())?
                    .set_trusted(&owner, trusted)
            },
            cx,
        )
    }

    pub(crate) fn remove_extension_rule(
        &mut self,
        owner: &str,
        rule: Rule,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let owner = owner.to_owned();
        self.change_extensions(
            move |state| {
                state
                    .grants
                    .as_mut()
                    .map_err(|error| error.clone())?
                    .remove(&owner, &rule)
            },
            cx,
        )
    }

    pub(crate) fn extension_audit_log(&self) -> std::path::PathBuf {
        self.path.with_file_name(AUDIT_LOG)
    }

    pub(crate) fn extensions_loaded(&self) -> bool {
        self.extensions.local_revision > 0
    }

    fn change_extensions(
        &mut self,
        operation: impl FnOnce(&mut local::State) -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let task = self.extensions.local.submit_waiting(move |state| {
            let result = operation(state);
            Ok((state.snapshot(), result, state.take_cleanups()))
        });
        cx.spawn(async move |model, cx| {
            let (snapshot, result, cleanups) = task.await?;
            model
                .update(cx, |model, cx| {
                    model.receive_extension_snapshot(snapshot, cx);
                })
                .map_err(|error| error.to_string())?;
            let cleaned = cleanups.await;
            result.and(cleaned)
        })
    }

    pub(crate) fn refresh_installed_extensions(&mut self, cx: &mut Context<Self>) {
        let task = self.refresh_installed_extensions_task(cx);
        then(cx, task, move |model, result, cx| {
            if let Err(error) = result {
                model.fail(error, cx);
            }
        })
        .detach();
    }

    pub(crate) fn refresh_installed_extensions_task(
        &mut self,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        self.change_extensions(
            |state| {
                state.registry.reload();
                Ok(())
            },
            cx,
        )
    }

    pub(crate) fn load_unpacked_extension(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let checking = path.clone();
        let checked = self.extensions.local.submit(move |state| {
            let target = state.registry.unpacked_target(&checking)?;
            if state.removing.contains(&target.name) {
                return Err("the extension is being removed".into());
            }
            if target.new_source {
                state.forget_secrets(&target.name);
            }
            Ok((target, state.take_cleanups()))
        });
        cx.spawn(async move |model, cx| {
            let (cleaned, cleanups) = checked.await?;
            cleanups.await?;
            model
                .update(cx, |model, cx| model.register_unpacked(path, cleaned, cx))
                .map_err(|error| error.to_string())?
                .await
        })
    }

    fn register_unpacked(
        &mut self,
        path: std::path::PathBuf,
        cleaned: muxy_app_core::extensions::Unpacked,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        self.change_extensions(
            move |state| {
                if state.removing.contains(&cleaned.name) {
                    return Err("the extension is being removed".into());
                }
                if state.registry.unpacked_target(&path)? != cleaned {
                    return Err("the folder changed while it was loading; load it again".into());
                }
                if cleaned.new_source {
                    state
                        .grants
                        .as_mut()
                        .map_err(|error| error.clone())?
                        .clear(&cleaned.name)?;
                }
                state.registry.load_unpacked_as(&path, &cleaned)?;
                Ok(())
            },
            cx,
        )
    }

    pub(crate) fn reload_extensions(
        &mut self,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let checks = self.extension_close_checks(None, cx);
        let epoch = self.extensions.epoch;
        cx.spawn(async move |model, cx| {
            for view in checks {
                let check = view.update(cx, Webview::before_close);
                if check.recv().await.unwrap_or(true) {
                    return Err(tr!(
                        "The extension kept an open view. Save or close it before reloading."
                    )
                    .into());
                }
            }
            let task = model
                .update(cx, |model, cx| {
                    if model.extensions.epoch != epoch {
                        return Err(
                            tr!("Extensions changed while reloading. Try again.").to_string()
                        );
                    }
                    model.stop_extensions(cx);
                    Ok(model.refresh_installed_extensions_task(cx))
                })
                .map_err(|error| error.to_string())??;
            task.await
        })
    }

    fn stop_extension(&mut self, owner: &str, cx: &mut Context<Self>) {
        self.extensions.epoch += 1;
        *self.extensions.epochs.entry(owner.into()).or_default() += 1;
        if self
            .extensions
            .native_modal
            .as_ref()
            .is_some_and(|picker| picker.owner == owner)
        {
            self.extensions.native_modal = None;
            if matches!(
                self.overlay,
                Some(crate::views::overlays::Overlay::Native(_))
            ) {
                self.overlay = None;
            }
        }
        self.stop_backgrounds(Some(owner));
        self.extensions
            .scripts
            .retain(|_, running| running.owner != owner);
        self.extensions
            .shortcuts
            .retain(|shortcut| shortcut.owner != owner);
        self.extensions.items.clear(Some(owner));
        if self
            .extensions
            .sheet
            .as_ref()
            .is_some_and(|sheet| sheet.owner == owner)
        {
            self.extensions.sheet = None;
        }
        let waiting = std::mem::take(&mut self.extensions.waiting);
        for waiting in waiting {
            if waiting.owner() == owner {
                self.fail_waiting(waiting, "extension disabled", cx);
            } else {
                self.extensions.waiting.push_back(waiting);
            }
        }
        self.prune_extension_jobs(cx);
        self.remove_owner_surfaces(Some(owner), cx);
    }

    pub(in crate::model) fn prune_extension_jobs(&mut self, cx: &mut Context<Self>) {
        let expired: Vec<_> = self
            .extensions
            .jobs
            .iter()
            .filter(|(_, job)| !self.call_live(&job.call, cx))
            .map(|(key, _)| key.clone())
            .collect();
        for key in expired {
            if let Some(job) = self.extensions.jobs.remove(&key)
                && let Some(client) = self.call_client(&job.call)
            {
                cx.spawn(async move |_, _| {
                    let _ = client.cancel_exec_async(job.id).await;
                })
                .detach();
            }
        }
    }

    pub(super) fn clear_secrets_for_fresh_install(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<(), String>> + use<> {
        let name = name.to_owned();
        let queued = self.extensions.local.submit(move |state| {
            if state.removing.contains(&name) {
                return Err("the extension is being removed".into());
            }
            if state.registry.extensions.contains_key(&name) || state.registry.is_unpacked(&name) {
                return Err("an extension with this name is already loaded".into());
            }
            if state.registry.directory().join(&name).exists() {
                return Err("an extension with this name is already installed".into());
            }
            state.forget_secrets(&name);
            Ok(state.take_cleanups())
        });
        async move { queued.await?.await }
    }

    pub(crate) fn set_extension_enabled(
        &mut self,
        owner: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let owner = owner.to_owned();
        self.change_extensions(
            move |state| {
                if enabled && state.removing.contains(&owner) {
                    return Err("the extension is being removed".into());
                }
                state.registry.set_enabled(&owner, enabled)
            },
            cx,
        )
    }

    pub(crate) fn extension_writes_done(&self) -> impl Future<Output = ()> + use<> {
        let done = self.extensions.local.submit_waiting(|_| Ok(()));
        async move {
            let _ = done.await;
        }
    }

    pub(crate) fn set_extension_setting(
        &mut self,
        owner: &str,
        key: &str,
        value: Option<Value>,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let (owner, key) = (owner.to_owned(), key.to_owned());
        self.change_extensions(
            move |state| {
                let extension = state
                    .registry
                    .extensions
                    .get(&owner)
                    .ok_or_else(|| tr!("extension is not installed").to_string())?;
                state.settings.set(extension, &key, value).map(|_| ())
            },
            cx,
        )
    }

    pub(crate) fn reset_extension_permissions(
        &mut self,
        owner: &str,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let owner = owner.to_owned();
        self.change_extensions(
            move |state| {
                state
                    .grants
                    .as_mut()
                    .map_err(|error| error.clone())?
                    .clear(&owner)
            },
            cx,
        )
    }

    pub(crate) fn remove_extension(
        &mut self,
        owner: &str,
        cx: &mut Context<Self>,
    ) -> runtime::Task<Result<(), String>> {
        let owner = owner.to_owned();
        let flushed = self.extensions.logs.flush();
        let disabling = owner.clone();
        let marked = Arc::new(AtomicBool::new(false));
        let marking = marked.clone();
        let disabled = self.change_extensions(
            move |state| {
                if state.removing.contains(&disabling) {
                    return Err("the extension is already being removed".into());
                }
                state.registry.set_enabled(&disabling, false)?;
                state.removing.insert(disabling.clone());
                marking.store(true, Ordering::Release);
                state.forget_secrets(&disabling);
                Ok(())
            },
            cx,
        );
        cx.spawn(async move |model, cx| {
            let cleaned = disabled.await;
            if !marked.load(Ordering::Acquire) {
                return cleaned;
            }
            model
                .update(cx, |model, cx| {
                    model.change_extensions(
                        move |state| {
                            state.removing.remove(&owner);
                            cleaned?;
                            state
                                .grants
                                .as_mut()
                                .map_err(|error| error.clone())?
                                .clear(&owner)?;
                            if let Ok(done) = flushed {
                                let _ = done.recv_blocking();
                            }
                            state.registry.remove(&owner)
                        },
                        cx,
                    )
                })
                .map_err(|error| error.to_string())?
                .await
        })
    }

    pub(super) fn stop_extensions(&mut self, cx: &mut Context<Self>) {
        self.stop_extension_tasks(cx);
        self.stop_backgrounds(None);
        self.extensions.shortcuts.clear();
        self.extensions.items.clear(None);
        self.invalidate_webview_shortcuts();
        self.remove_extension_surfaces(cx);
    }

    pub(super) fn stop_extension_tasks(&mut self, cx: &mut Context<Self>) {
        self.extensions.epoch = self.extensions.epoch.wrapping_add(1);
        for owner in self.extensions.registry.extensions.keys() {
            *self.extensions.epochs.entry(owner.clone()).or_default() += 1;
        }
        self.extensions.sheet = None;
        for waiting in self.extensions.waiting.drain(..).collect::<Vec<_>>() {
            self.fail_waiting(waiting, "extension runtime stopped", cx);
        }
        let jobs: Vec<_> = self.extensions.jobs.drain().map(|(_, job)| job).collect();
        for job in jobs {
            let error = Err("extension runtime stopped".into());
            if job.call.verb == "exec.start" {
                self.extension_evaluate(
                    &job.call.reply,
                    &format!(
                        "globalThis.__muxyResolveExec?.({}, {});",
                        job.call.args["id"],
                        envelope(error)
                    ),
                    cx,
                );
            } else {
                job.call.reply.send(error, cx);
            }
            if let Some(client) = self.call_client(&job.call) {
                cx.spawn(async move |_, _| {
                    let _ = client.cancel_exec_async(job.id).await;
                })
                .detach();
            }
        }
        let backgrounds: HashSet<u64> = self
            .extensions
            .backgrounds
            .values()
            .map(|background| background.script)
            .collect();
        self.extensions
            .scripts
            .retain(|id, _| backgrounds.contains(id));
        self.extensions.cancelled_jobs.clear();
        if self.extensions.native_modal.take().is_some()
            && matches!(
                self.overlay,
                Some(crate::views::overlays::Overlay::Native(_))
            )
        {
            self.overlay = None;
        }
    }

    pub(super) fn extension_log(&mut self, owner: &str, line: String) {
        let root = self
            .extensions
            .registry
            .extensions
            .get(owner)
            .map(|extension| extension.directory.clone());
        self.extensions.logs.append(owner, root.as_deref(), line);
    }

    pub(super) fn authorize_page(
        &self,
        owner: &str,
        verb: &str,
        args: &Value,
    ) -> Result<(), String> {
        if owner == "foundation" && cfg!(debug_assertions) {
            return Ok(());
        }
        let extension = self
            .extensions
            .registry
            .enabled(owner)
            .ok_or("extension is disabled or unloaded")?;
        if let Some(permission) = required_permission(verb, args)
            && !extension.allows(permission)
        {
            return Err(format!("permission denied ({permission})"));
        }
        Ok(())
    }

    pub(super) fn extension_views(&self) -> Vec<&Entity<Webview>> {
        self.webviews
            .panes
            .values()
            .map(|surface| &surface.view)
            .chain(
                self.webviews
                    .panels
                    .values()
                    .map(|panel| &panel.surface.view),
            )
            .chain(self.webviews.modal.iter().map(|modal| &modal.surface.view))
            .chain(
                self.webviews
                    .popover
                    .iter()
                    .map(|popover| &popover.surface.view),
            )
            .chain(
                self.webviews
                    .sidebar
                    .iter()
                    .map(|sidebar| &sidebar.surface.view),
            )
            .collect()
    }

    pub(super) fn extension_page_request(
        &mut self,
        view: &Entity<Webview>,
        request: &PageRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = view.read(cx).source.owner.clone();
        let args = request.body["args"].clone();
        let project = self.extension_project(&args, self.page_project(view, cx));
        match project {
            Ok(project) => self.extension_call(
                Call {
                    owner: owner.clone(),
                    epoch: self.extensions.epoch_for(&owner),
                    generation: self.project_generation(project),
                    project,
                    verb: request.body["verb"].as_str().unwrap_or("").into(),
                    args,
                    reply: Reply::Page(view.downgrade(), request.clone()),
                    approved: false,
                },
                window,
                cx,
            ),
            Err(error) => view.read(cx).reply(request, Err(error)),
        }
    }

    fn page_project(&self, view: &Entity<Webview>, _cx: &runtime::App) -> ProjectId {
        self.state
            .panes()
            .find(|placed| {
                self.webviews
                    .panes
                    .get(&placed.pane.id)
                    .is_some_and(|surface| surface.view == *view)
            })
            .and_then(|placed| placed.project)
            .map_or_else(
                || {
                    self.state
                        .current_project_id()
                        .unwrap_or_else(|| ProjectId::from_u128(0))
                },
                |project| project.id,
            )
    }

    fn extension_project(&self, args: &Value, default: ProjectId) -> Result<ProjectId, String> {
        let Some(identifier) = args["project"].as_str().filter(|id| !id.is_empty()) else {
            return Ok(default);
        };
        let project = self
            .find_project(identifier)
            .ok_or_else(|| format!("project not found {identifier}"))?;
        Ok(if project.parent_id.is_some() {
            project.id
        } else {
            self.preferred_worktree(project.id)
        })
    }

    fn call_live(&self, call: &Call, cx: &runtime::App) -> bool {
        call.epoch == self.extensions.epoch_for(&call.owner)
            && call.generation == self.project_generation(call.project)
            && self.extensions.registry.enabled(&call.owner).is_some()
            && match &call.reply {
                Reply::Page(view, request) => view
                    .upgrade()
                    .is_some_and(|view| view.read(cx).native.generation() == request.generation),
                Reply::Script(id, _) => self.extensions.scripts.contains_key(id),
            }
    }

    fn consent_request(&self, call: &Call) -> Result<Option<Request>, String> {
        match call.verb.as_str() {
            "exec" | "exec.start" => {
                calls::exec_request(call, 1)?;
            }
            "panes.send" | "panes.sendKeys" | "panes.readScreen" => {
                Self::check_pane_request(&call.args)?;
            }
            "tabs.open" => self.check_tab_request(&call.args)?,
            "composer.submit" | "composer.insert" if self.composer.view.is_none() => {
                return Err("the composer is closed".into());
            }
            "commands.run" => {
                let id = call.args["id"].as_str().unwrap_or("");
                if let Some(custom) = id.strip_prefix("command.") {
                    let command = self
                        .settings
                        .commands
                        .iter()
                        .find(|command| command.id == custom)
                        .ok_or_else(|| format!("command not found {id}"))?;
                    let approved = call.args["command"].as_str().unwrap_or(&command.command);
                    return Ok(Some(match command.run_in {
                        RunIn::NewTab => Request::custom_command(&command.name, approved),
                        RunIn::CurrentTerminal => Request::typed_command(
                            &command.name,
                            approved,
                            command.press_enter,
                            &self.typing_target(&call.args, id)?,
                        ),
                    }));
                }
            }
            "projects.delete" => {
                let project = self
                    .find_project(call.args["identifier"].as_str().unwrap_or(""))
                    .ok_or_else(|| {
                        format!(
                            "project not found {}",
                            call.args["identifier"].as_str().unwrap_or("")
                        )
                    })?;
                if self.state.server_requires_project(project.id) {
                    return Err("the server requires its Home project".into());
                }
                return Ok(Some(Request::project_delete(
                    &project.name,
                    &project.directory.display().to_string(),
                )));
            }
            "projects.create" => {
                if let Some(workspace) = call.args["workspace"]
                    .as_str()
                    .map(str::trim)
                    .filter(|workspace| !workspace.is_empty())
                    && self.find_workspace(workspace).is_none()
                {
                    return Err(format!("workspace not found '{workspace}'"));
                }
                let path = workspace::standardized(call.args["path"].as_str().unwrap_or(""));
                return Ok((call.args["createIfMissing"].as_bool() == Some(true)
                    && !path.exists())
                .then(|| Request::file("mkdir", &path.display().to_string())));
            }
            _ => (),
        }
        let location = self
            .state
            .project(call.project)
            .map_or_default(|project| project.directory.display().to_string());
        Ok(Request::for_call(
            &call.owner,
            &call.verb,
            &call.args,
            &location,
        ))
    }

    fn typing_target(&self, args: &Value, id: &str) -> Result<String, String> {
        let placed = self
            .pane_arg(args)
            .ok()
            .and_then(|pane| self.state.placed_pane(pane))
            .filter(|placed| matches!(placed.pane.content, PaneContent::Terminal { .. }))
            .ok_or_else(|| format!("command {id} is not available now"))?;
        let project = placed
            .project
            .map_or_default(|project| format!(" in {}", project.name));
        Ok(format!(
            "{}{project} (pane {})",
            placed.pane.title, placed.pane.id
        ))
    }

    fn bind_custom_command(&self, mut call: Call) -> Call {
        if call.verb != "commands.run" {
            return call;
        }
        let approved = call.args["id"]
            .as_str()
            .and_then(|id| id.strip_prefix("command."))
            .and_then(|id| {
                self.settings
                    .commands
                    .iter()
                    .find(|command| command.id == id)
            })
            .map(approved_command);
        if let Some(arguments) = call.args.as_object_mut() {
            arguments.remove("command");
            arguments.remove("paneID");
            for (key, value) in approved.into_iter().flatten() {
                arguments.insert(key.into(), value);
            }
            if let Some(pane) = self.active_pane() {
                arguments.insert("paneID".into(), json!(pane.to_string()));
            }
        }
        call
    }

    fn extension_call(&mut self, call: Call, window: &mut Window, cx: &mut Context<Self>) {
        if !self.call_live(&call, cx) {
            call.reply.send(Err("extension call expired".into()), cx);
            return;
        }
        if let Err(error) = self.authorize_page(&call.owner, &call.verb, &call.args) {
            call.reply.send(Err(error), cx);
            return;
        }
        if call.approved {
            self.dispatch_extension(call, window, cx);
            return;
        }
        let call = self.bind_custom_command(call);
        if call.verb == "http.fetch" {
            self.check_http(call, cx);
            return;
        }
        match self.consent_request(&call) {
            Ok(Some(request)) => self.gate(call, request, window, cx),
            Ok(None) => self.dispatch_extension(call, window, cx),
            Err(error) => call.reply.send(Err(error), cx),
        }
    }
}
