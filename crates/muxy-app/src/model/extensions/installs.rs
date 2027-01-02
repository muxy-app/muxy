use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use muxy_app_core::extensions::{Extension, Marketplace, Registry};
use muxy_desktop_core::extensions::local;
use muxy_ui::runtime::{self, AsyncApp, Context, Task, WeakEntity};

use super::AppModel;
use crate::extensions::{
    io,
    marketplace::{self, ExtensionDetails},
};
use crate::l10n::tr;

#[derive(Debug, PartialEq)]
pub(crate) enum ActiveInstall {
    Install { name: String },
    Update { name: String },
    UpdateAll,
}

#[derive(Debug, PartialEq)]
pub(crate) struct FinishedInstall {
    pub job: ActiveInstall,
    pub status: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Installs {
    pub active: Option<ActiveInstall>,
    pub status: Option<String>,
    pub finished: Option<FinishedInstall>,
    task: Option<Task<()>>,
}

impl AppModel {
    pub(crate) fn install_marketplace_extension(
        &mut self,
        details: ExtensionDetails,
        cx: &mut Context<Self>,
    ) -> bool {
        self.install_marketplace_extension_with(details, marketplace::download, cx)
    }

    pub(crate) fn install_marketplace_extension_with(
        &mut self,
        details: ExtensionDetails,
        download: impl FnOnce(&ExtensionDetails, &Path) -> Result<tempfile::TempDir, String>
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = details.name.clone();
        let registry = &self.extensions.registry;
        if self.extensions.installs.active.is_some() || registry.is_unpacked(&name) {
            return false;
        }
        let directory = registry.directory();
        let installed = registry.extensions.get(&name).cloned();
        let enabled = registry.enabled(&name).is_some();
        let installed_from = registry.source(&name);
        let refused = if !registry.has_marketplace(&details.source) {
            Some(tr!(
                "Add the %@ marketplace before installing from it.",
                details.source.to_string()
            ))
        } else if installed.is_some() && installed_from != details.source {
            Some(tr!(
                "%@ is already installed from %@. Uninstall it before installing it from %@.",
                &name,
                installed_from.to_string(),
                details.source.to_string()
            ))
        } else {
            None
        };
        if let Some(error) = refused {
            self.begin_install(ActiveInstall::Install { name }, tr!("Checking…").into(), cx);
            self.finish_install(None, Some(error.into()), cx);
            return true;
        }
        let (job, status) = if installed.is_some() {
            let status = tr!("Updating %@…", &name);
            (ActiveInstall::Update { name: name.clone() }, status)
        } else {
            let status = tr!("Installing %@…", &name);
            (ActiveInstall::Install { name: name.clone() }, status)
        };
        self.begin_install(job, status.into(), cx);
        self.extensions.installs.task = Some(cx.spawn(async move |model, cx| {
            let result =
                download_and_apply(&model, details, installed, directory, download, cx).await;
            let _ = model.update(cx, |model, cx| {
                model.finish_single_install(&name, enabled, result, cx);
            });
        }));
        true
    }

    pub(crate) fn update_all_extensions(&mut self, cx: &mut Context<Self>) -> bool {
        let sources = updatable_sources(&self.extensions.registry);
        let lookup = sources.clone();
        self.update_all_extensions_with(
            move |names| marketplace::versions(&sourced(names, &lookup)),
            move |extension, directory| {
                let source = sources.get(&extension.name).ok_or_else(|| {
                    tr!("The extension changed. Check for updates and try again.").to_string()
                })?;
                let details = marketplace::detail_from(source, &extension.name)?;
                if marketplace::available_update(extension, source, &details).is_none() {
                    return Err(
                        tr!("The extension changed. Check for updates and try again.").into(),
                    );
                }
                marketplace::download(&details, directory)
            },
            cx,
        )
    }

    pub(crate) fn update_all_extensions_with(
        &mut self,
        versions: impl FnOnce(&[String]) -> Result<BTreeMap<String, String>, String> + Send + 'static,
        download: impl Fn(&Extension, &Path) -> Result<tempfile::TempDir, String>
        + Send
        + Sync
        + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.extensions.installs.active.is_some() {
            return false;
        }
        let registry = &self.extensions.registry;
        let installed: Vec<_> = registry
            .extensions
            .values()
            .filter(|extension| updatable(registry, &extension.name))
            .cloned()
            .collect();
        if installed.is_empty() {
            return false;
        }
        let directory = registry.directory();
        let enabled: BTreeSet<_> = registry
            .active()
            .map(|extension| extension.name.clone())
            .collect();
        self.begin_install(
            ActiveInstall::UpdateAll,
            tr!("Checking for extension updates…").into(),
            cx,
        );
        let download = Arc::new(download);
        self.extensions.installs.task = Some(cx.spawn(async move |model, cx| {
            let names: Vec<_> = installed
                .iter()
                .map(|extension| extension.name.clone())
                .collect();
            let versions = match io::network(move || versions(&names)).await {
                Ok(versions) => versions,
                Err(error) => {
                    let _ = model.update(cx, |model, cx| {
                        model.finish_install(None, Some(error), cx);
                    });
                    return;
                }
            };
            let updates: Vec<_> = installed
                .into_iter()
                .filter(|extension| {
                    versions
                        .get(&extension.name)
                        .is_some_and(|version| marketplace::is_update(&extension.version, version))
                })
                .collect();
            let total = updates.len();
            let mut result = BatchResult::default();
            for (index, extension) in updates.into_iter().enumerate() {
                let name = extension.name.clone();
                let _ = model.update(cx, |model, cx| {
                    model.extensions.installs.status =
                        Some(tr!("Updating %@ (%@ of %@)…", &name, index + 1, total).into());
                    cx.notify();
                });
                let outcome = apply_update(
                    &model,
                    extension,
                    directory.clone(),
                    Arc::clone(&download),
                    cx,
                )
                .await;
                match outcome {
                    Ok(()) => {
                        result.updated += 1;
                        if enabled.contains(&name)
                            && model
                                .read_with(cx, |model, _| {
                                    model.extensions.registry.enabled(&name).is_none()
                                })
                                .unwrap_or(false)
                        {
                            result.disabled.push(name);
                        }
                    }
                    Err(error) => result.failed.push(format!("{name}: {error}")),
                }
            }
            let _ = model.update(cx, |model, cx| {
                let error = (!result.failed.is_empty()).then(|| result.failed.join("\n"));
                model.finish_install(Some(result.message()), error, cx);
            });
        }));
        true
    }

    pub(crate) fn add_extension_marketplace(
        &mut self,
        marketplace: Marketplace,
        window: runtime::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool, String>> {
        if self.extensions.registry.has_marketplace(&marketplace) {
            let error = tr!("%@ is already added.", marketplace.to_string()).to_string();
            return Task::ready(Err(error));
        }
        let (reply, answer) = async_channel::bounded(1);
        let shown = marketplace.to_string();
        self.ask_once(
            crate::model::dialogs::Question::AddMarketplace(shown.clone()),
            window,
            async move |parent, cx| {
                crate::views::confirm::prompt_add_marketplace(parent, &shown, cx).await
            },
            move |model, response, cx| match response {
                Ok(true) => {
                    let task = model.change_extensions(
                        move |state| state.registry.add_marketplace(marketplace),
                        cx,
                    );
                    cx.spawn(async move |_, _| {
                        let _ = reply.send(task.await.map(|()| true)).await;
                    })
                    .detach();
                }
                Ok(false) => {
                    let _ = reply.try_send(Ok(false));
                }
                Err(error) => {
                    let _ = reply.try_send(Err(error));
                }
            },
            cx,
        );
        cx.spawn(async move |_, _| answer.recv().await.unwrap_or(Ok(false)))
    }

    pub(crate) fn remove_extension_marketplace(
        &mut self,
        marketplace: Marketplace,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        self.change_extensions(
            move |state| state.registry.remove_marketplace(&marketplace),
            cx,
        )
    }

    fn begin_install(&mut self, job: ActiveInstall, status: String, cx: &mut Context<Self>) {
        let installs = &mut self.extensions.installs;
        installs.active = Some(job);
        installs.status = Some(status);
        installs.finished = None;
        cx.notify();
    }

    fn finish_single_install(
        &mut self,
        name: &str,
        was_enabled: bool,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let registry = &self.extensions.registry;
        let result = result.and_then(|()| {
            if registry.extensions.contains_key(name) {
                return Ok(());
            }
            Err(
                tr!("The installed extension could not be loaded. Reload extensions to try again.")
                    .to_string(),
            )
        });
        let status = result.is_ok().then(|| {
            if matches!(
                self.extensions.installs.active,
                Some(ActiveInstall::Install { .. })
            ) {
                return tr!("Installed %@.", name).to_string();
            }
            BatchResult {
                updated: 1,
                disabled: (was_enabled && registry.enabled(name).is_none())
                    .then(|| name.to_owned())
                    .into_iter()
                    .collect(),
                failed: Vec::new(),
            }
            .message()
        });
        self.finish_install(status, result.err(), cx);
    }

    fn finish_install(
        &mut self,
        status: Option<String>,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let installs = &mut self.extensions.installs;
        let Some(job) = installs.active.take() else {
            return;
        };
        installs.status = None;
        installs.task = None;
        installs.finished = Some(FinishedInstall { job, status, error });
        self.onboarding_install_finished(cx);
        cx.notify();
    }
}

async fn download_and_apply(
    model: &WeakEntity<AppModel>,
    details: ExtensionDetails,
    installed: Option<Extension>,
    directory: PathBuf,
    download: impl FnOnce(&ExtensionDetails, &Path) -> Result<tempfile::TempDir, String>
    + Send
    + 'static,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let name = details.name.clone();
    let source = details.source.clone();
    let staging = directory.clone();
    let stage = io::network(move || download(&details, &staging)).await?;
    let task = if let Some(installed) = installed {
        model.update(cx, |model, cx| model.update_extension(installed, stage, cx))
    } else {
        let installing = name.clone();
        model
            .update(cx, |model, _| model.clear_secrets_for_fresh_install(&name))
            .map_err(|error| error.to_string())?
            .await?;
        io::run(move || marketplace::install(&stage, &directory, &installing)).await?;
        model.update(cx, |model, cx| {
            model.change_extensions(move |state| record_fresh_install(state, &name, &source), cx)
        })
    };
    task.map_err(|error| error.to_string())?.await
}

pub(super) fn record_fresh_install(
    state: &mut local::State,
    name: &str,
    source: &Marketplace,
) -> Result<(), String> {
    let recorded = if state.removing.contains(name) {
        Err("the extension is being removed".into())
    } else if state.registry.is_unpacked(name) {
        Err("an extension with this name is already loaded".into())
    } else {
        state.registry.set_source(name, source)
    };
    if let Err(error) = &recorded {
        let installed = state.registry.directory().join(name);
        match std::fs::remove_dir_all(&installed) {
            Ok(()) => {}
            Err(removal) if removal.kind() == std::io::ErrorKind::NotFound => {}
            Err(removal) => {
                return Err(format!(
                    "{error}; the installed copy could not be removed ({removal}), remove {} before restarting Muxy",
                    installed.display()
                ));
            }
        }
    }
    state.registry.reload();
    recorded
}

async fn apply_update(
    model: &WeakEntity<AppModel>,
    extension: Extension,
    directory: PathBuf,
    download: Arc<
        impl Fn(&Extension, &Path) -> Result<tempfile::TempDir, String> + Send + Sync + 'static,
    >,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let current = extension.clone();
    let stage = io::network(move || download(&current, &directory)).await?;
    let task = model
        .update(cx, |model, cx| model.update_extension(extension, stage, cx))
        .map_err(|error| error.to_string())?;
    task.await
}

#[derive(Default)]
struct BatchResult {
    updated: usize,
    disabled: Vec<String>,
    failed: Vec<String>,
}

impl BatchResult {
    fn message(&self) -> String {
        let mut message = match self.updated {
            0 if self.failed.is_empty() => tr!("All extensions are up to date.").to_string(),
            1 => tr!("Updated 1 extension.").to_string(),
            count => tr!("Updated %@ extensions.", count).to_string(),
        };
        if !self.disabled.is_empty() {
            message.push(' ');
            message.push_str(&tr!(
                "Review permissions and enable when ready: %@.",
                self.disabled.join(", ")
            ));
        }
        message
    }
}

pub(super) fn updatable(registry: &Registry, name: &str) -> bool {
    !registry.is_unpacked(name) && registry.has_marketplace(&registry.source(name))
}

pub(super) fn updatable_sources(registry: &Registry) -> BTreeMap<String, Marketplace> {
    registry
        .extensions
        .keys()
        .filter(|name| updatable(registry, name))
        .map(|name| (name.clone(), registry.source(name)))
        .collect()
}

pub(super) fn sourced(
    names: &[String],
    sources: &BTreeMap<String, Marketplace>,
) -> Vec<(String, Marketplace)> {
    names
        .iter()
        .filter_map(|name| Some((name.clone(), sources.get(name)?.clone())))
        .collect()
}
