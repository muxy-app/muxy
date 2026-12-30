use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use muxy_ui::form::Form;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Entity, FluentBuilder, FontWeight, IntoElement, Pixels,
    Render, SharedString, Subscription, WeakEntity, Window, point, px,
};
use muxy_ui::task::then;
use muxy_ui::{
    Align, BorderWidth, Direction, FontFamily, Identified, Justify, Length, LiveRegion, Paint,
    Radius, ScrollState, Sides, Space, Spacer, Stack, TextStyle, accessibility,
    components::IconGlyph,
    controls::{self, ButtonKind, Choice, Style, collection},
    text_input::{InputEvent, TextInput},
    theme::{Metrics, Theme},
};

use crate::l10n::{tr, tr_key, translate};
use crate::{
    extensions::{
        authoring::AgentTask,
        marketplace::{self, ExtensionDetails, MarketplaceItem, Sort},
        publish::PublishFailure,
    },
    model::{
        AppModel,
        extensions::{ActiveInstall, FinishedInstall, UpdateCheck},
    },
};
use muxy_app_core::extensions::{Consent, Extension, Marketplace, Rule};

mod cards;
mod configuration;
mod detail;
mod marketplaces;
mod pictures;
#[cfg(test)]
mod tests;

async fn settled<T: 'static>(
    task: runtime::Result<runtime::Task<Result<T, String>>>,
) -> Result<T, String> {
    task.map_err(|error| error.to_string())?.await
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Installed,
    Marketplace,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mutation {
    Install,
    Update,
    UpdateAll,
    Enable,
    Disable,
    Remove,
    LoadUnpacked,
    Reload,
    Publish,
    ResetPermissions,
    RemoveRule,
    Trust,
    Untrust,
    AddMarketplace,
    RemoveMarketplace,
}

impl From<&ActiveInstall> for Mutation {
    fn from(job: &ActiveInstall) -> Self {
        match job {
            ActiveInstall::Install { .. } => Self::Install,
            ActiveInstall::Update { .. } => Self::Update,
            ActiveInstall::UpdateAll => Self::UpdateAll,
        }
    }
}

impl Mutation {
    fn button(self) -> &'static str {
        match self {
            Self::Install => "extension-install",
            Self::Update => "extension-update",
            Self::UpdateAll => "extension-update-all",
            Self::Enable | Self::Disable => "extension-enable",
            Self::Remove => "extension-remove",
            Self::LoadUnpacked => "extension-load",
            Self::Reload => "extension-reload",
            Self::Publish => "extension-publish",
            Self::ResetPermissions => "extension-reset-permissions",
            Self::RemoveRule => "extension-rule-remove",
            Self::Trust => "extension-trust",
            Self::Untrust => "extension-untrust",
            Self::AddMarketplace => "extension-marketplace-add",
            Self::RemoveMarketplace => "extension-marketplace-remove",
        }
    }

    fn label(self, idle: &str) -> &'static str {
        match self {
            Self::Install => tr_key!("Installing…"),
            Self::Update | Self::UpdateAll => tr_key!("Updating…"),
            Self::Enable => tr_key!("Enabling…"),
            Self::Disable => tr_key!("Disabling…"),
            Self::Remove if idle == "Unload folder" => tr_key!("Unloading…"),
            Self::Remove => tr_key!("Uninstalling…"),
            Self::LoadUnpacked => tr_key!("Loading…"),
            Self::Reload => tr_key!("Reloading…"),
            Self::Publish => tr_key!("Publishing…"),
            Self::ResetPermissions => tr_key!("Clearing…"),
            Self::RemoveRule | Self::RemoveMarketplace => tr_key!("Removing…"),
            Self::Trust | Self::Untrust => tr_key!("Saving…"),
            Self::AddMarketplace => tr_key!("Adding…"),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Loading {
    Search,
    More,
    Details(String),
}

pub(crate) struct ExtensionsView {
    model: WeakEntity<AppModel>,
    theme: Rc<Theme>,
    metrics: Metrics,
    layout_metrics: Metrics,
    tab: Tab,
    search: Entity<TextInput>,
    marketplace_input: Entity<TextInput>,
    sources: Vec<Marketplace>,
    unavailable: Vec<Marketplace>,
    items: Vec<MarketplaceItem>,
    page: u32,
    has_next: bool,
    query: String,
    category: Option<&'static str>,
    sort: Sort,
    revision: u64,
    loading: Option<Loading>,
    mutation: Option<Mutation>,
    completed: Option<Mutation>,
    error: Option<String>,
    install_status: Option<String>,
    published: Option<(String, String)>,
    started_install: bool,
    selected: Option<ExtensionDetails>,
    screenshot: usize,
    pictures: pictures::Pictures,
    list_scroll: ScrollState,
    detail_scroll: ScrollState,
    sections: Vec<(detail::Section, usize)>,
    jumped: Option<detail::Section>,
    shown_error: Option<String>,
    width: Rc<Cell<Pixels>>,
    folder: Option<muxy_ui::dialog::FolderPicker>,
    setting_inputs: std::collections::HashMap<(String, String), Entity<TextInput>>,
    declared_settings:
        std::collections::HashMap<(String, String), muxy_app_core::extensions::Setting>,
    setting_edits: std::collections::HashMap<(String, String), muxy_app_core::extensions::Setting>,
    invalid_settings: std::collections::HashSet<(String, String)>,
    setting_blurs: std::collections::HashMap<(String, String), (runtime::WindowId, Subscription)>,
    subscriptions: Vec<Subscription>,
}

impl ExtensionsView {
    pub(crate) fn new(
        model: WeakEntity<AppModel>,
        theme: Rc<Theme>,
        layout_metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Self {
        let metrics = super::content_metrics(layout_metrics);
        let style =
            controls::ControlSize::Medium.input_style(&Style::new(theme.clone(), layout_metrics));
        let search = cx.new(|cx| {
            TextInput::new(style, cx)
                .with_placeholder_key(tr_key!("Search extensions…"))
                .with_accessibility_id("extension-search")
        });
        let changes = cx.subscribe(&search, |view: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                view.query = view.search.read(cx).text().to_owned();
                view.selected = None;
                view.completed = None;
                if view.tab == Tab::Marketplace {
                    view.fetch(true, cx);
                }
                cx.notify();
            }
        });
        let marketplace_input = cx.new(|cx| {
            let mut input = TextInput::new(style, cx)
                .with_placeholder_key(tr_key!("owner/repo"))
                .with_accessibility_id("extension-marketplace-input");
            input.set_accessible_name(tr!("Marketplace repository").to_string());
            input
        });
        let sources = vec![Marketplace::official()];
        let mut subscriptions = vec![changes];
        if let Some(model) = model.upgrade() {
            subscriptions.push(cx.observe(&model, |view, _, cx| {
                view.take_finished_install(cx);
                view.sync_marketplaces(cx);
                cx.notify();
            }));
        }
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = view.update(cx, Self::take_finished_install);
        });
        cx.on_release(|view, cx| view.pictures.release(cx)).detach();
        Self {
            model,
            theme,
            metrics,
            layout_metrics,
            tab: Tab::Installed,
            search,
            marketplace_input,
            sources,
            unavailable: Vec::new(),
            items: Vec::new(),
            page: 1,
            has_next: false,
            query: String::new(),
            category: None,
            sort: Sort::default(),
            revision: 0,
            loading: None,
            mutation: None,
            completed: None,
            error: None,
            install_status: None,
            published: None,
            started_install: false,
            selected: None,
            screenshot: 0,
            pictures: pictures::Pictures::default(),
            list_scroll: ScrollState::new(),
            detail_scroll: ScrollState::new(),
            sections: Vec::new(),
            jumped: None,
            shown_error: None,
            width: Rc::new(Cell::new(px(0.0))),
            folder: None,
            setting_inputs: std::collections::HashMap::new(),
            declared_settings: std::collections::HashMap::new(),
            setting_edits: std::collections::HashMap::new(),
            invalid_settings: std::collections::HashSet::new(),
            setting_blurs: std::collections::HashMap::new(),
            subscriptions,
        }
    }

    pub(crate) fn sync_appearance(
        &mut self,
        theme: Rc<Theme>,
        layout_metrics: Metrics,
        cx: &mut Context<Self>,
    ) {
        self.theme = theme;
        self.metrics = super::content_metrics(layout_metrics);
        self.layout_metrics = layout_metrics;
        let style = controls::ControlSize::Medium.input_style(&self.layout_style());
        for input in [&self.search, &self.marketplace_input]
            .into_iter()
            .chain(self.setting_inputs.values())
        {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
        cx.notify();
    }

    fn layout_style(&self) -> Style {
        Style::new(self.theme.clone(), self.layout_metrics)
    }

    fn active_install<'a>(&self, cx: &'a runtime::App) -> Option<&'a ActiveInstall> {
        let model = self.model.upgrade()?;
        model.read(cx).extensions.installs.active.as_ref()
    }

    fn status_note(&self, cx: &runtime::App) -> Option<String> {
        self.model
            .upgrade()
            .and_then(|model| model.read(cx).extensions.installs.status.clone())
            .or_else(|| self.install_status.clone())
    }

    fn mutating(&self, cx: &runtime::App) -> bool {
        self.mutation.is_some() || self.active_install(cx).is_some()
    }

    fn busy(&self, cx: &runtime::App) -> bool {
        self.mutating(cx) || self.loading.is_some()
    }

    fn fetch(&mut self, reset: bool, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        self.revision += 1;
        let revision = self.revision;
        if reset {
            self.page = 1;
            self.items.clear();
            self.has_next = false;
            self.pictures.forget_listed_screenshots(cx);
        }
        let page = if reset { 1 } else { self.page + 1 };
        let query = self.query.clone();
        let category = self.category;
        let sort = self.sort;
        let sources = self.marketplaces(cx);
        self.loading = Some(if reset {
            Loading::Search
        } else {
            Loading::More
        });
        self.error = None;
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(180))
                .await;
            if !view
                .update(cx, |view, _| view.revision == revision)
                .unwrap_or(false)
            {
                return;
            }
            let result = crate::extensions::io::network(move || {
                marketplace::list(&sources, &query, page, category, sort)
            })
            .await;
            let _ = view.update(cx, |view, cx| {
                if view.revision != revision {
                    return;
                }
                view.loading = None;
                match result {
                    Ok(listing) => {
                        view.has_next = listing.has_next;
                        view.page = page;
                        view.unavailable = listing.unavailable;
                        view.items.extend(listing.items);
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn installed_from(&self, name: &str, cx: &runtime::App) -> Marketplace {
        self.model
            .upgrade()
            .map_or_default(|model| model.read(cx).extensions.registry.source(name))
    }

    fn details(&mut self, source: Marketplace, name: String, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        self.revision += 1;
        let revision = self.revision;
        self.loading = Some(Loading::Details(name.clone()));
        self.error = None;
        then(
            cx,
            async move {
                crate::extensions::io::network(move || marketplace::detail_from(&source, &name))
                    .await
            },
            move |view, result, cx| {
                if view.revision != revision {
                    return;
                }
                view.loading = None;
                match result {
                    Ok(mut details) => {
                        details.about.official |= view.items.iter().any(|item| {
                            item.name == details.name
                                && item.source == details.source
                                && item.about.official
                        });
                        view.open_details(details, cx);
                    }
                    Err(error) => {
                        if view.tab == Tab::Marketplace && view.items.is_empty() {
                            view.fetch(true, cx);
                        }
                        view.error = Some(error);
                    }
                }
                cx.notify();
            },
        )
        .detach();
        cx.notify();
    }

    fn load_unpacked(&mut self, cx: &mut Context<Self>) {
        if self.folder.is_some() || self.mutating(cx) {
            return;
        }
        let (sender, receiver) = async_channel::bounded(1);
        match muxy_ui::dialog::choose_folder(
            cx,
            &tr!("Choose an extension folder containing package.json or a built dist folder"),
            std::path::Path::new("/"),
            move |path| {
                let _ = sender.try_send(path);
            },
        ) {
            Ok(folder) => {
                self.folder = Some(folder);
                self.mutation = Some(Mutation::LoadUnpacked);
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        }
        cx.spawn(async move |view, cx| {
            let answer = receiver.recv().await.unwrap_or(Ok(None));
            let task = view.update(cx, |view, cx| {
                view.folder = None;
                answer.map(|path| {
                    path.map(|path| {
                        view.model
                            .update(cx, |model, cx| model.load_unpacked_extension(path, cx))
                    })
                })
            });
            let result = match task {
                Ok(Ok(Some(Ok(task)))) => task.await,
                Ok(Ok(None)) => Ok(()),
                Ok(Err(error)) => Err(error.to_string()),
                Ok(Ok(Some(Err(error)))) | Err(error) => Err(error.to_string()),
            };
            let _ = view.update(cx, |view, cx| {
                view.mutation = None;
                match result {
                    Ok(()) => {
                        view.tab = Tab::Installed;
                        view.selected = None;
                        view.error = None;
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        let Some(details) = self.selected.clone() else {
            return;
        };
        let started = self.model.update(cx, |model, cx| {
            model.install_marketplace_extension(details, cx)
        });
        self.install_started(started.unwrap_or(false));
    }

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        self.completed = None;
        self.install_status = None;
        self.error = None;
        marketplace::refresh();
        let _ = self.model.update(cx, AppModel::check_extension_updates);
        cx.notify();
    }

    fn update_all(&mut self, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        let started = self.model.update(cx, AppModel::update_all_extensions);
        self.install_started(started.unwrap_or(false));
    }

    fn install_started(&mut self, started: bool) {
        if started {
            self.started_install = true;
            self.install_status = None;
            self.completed = None;
            self.error = None;
        }
    }

    fn take_finished_install(&mut self, cx: &mut Context<Self>) {
        let finished = self
            .model
            .update(cx, |model, _| model.extensions.installs.finished.take());
        if let Ok(Some(finished)) = finished {
            self.show_finished_install(finished, cx);
            cx.notify();
        }
    }

    fn show_finished_install(&mut self, finished: FinishedInstall, cx: &mut Context<Self>) {
        let started = std::mem::take(&mut self.started_install);
        let succeeded = finished.error.is_none();
        self.pictures.forget_files(cx);
        self.error = finished.error;
        let opened = match &finished.job {
            ActiveInstall::Install { name } if started && succeeded => {
                self.open_installed(name, false, cx)
            }
            ActiveInstall::Update { name } if started && succeeded => {
                self.open_installed(name, true, cx)
            }
            _ => false,
        };
        if !opened {
            self.install_status = finished.status;
        }
    }

    fn open_installed(&mut self, name: &str, updated: bool, cx: &mut Context<Self>) -> bool {
        let details = self.model.upgrade().and_then(|model| {
            model
                .read(cx)
                .extensions
                .registry
                .extensions
                .get(name)
                .map(|extension| ExtensionDetails {
                    source: model.read(cx).extensions.registry.source(name),
                    ..ExtensionDetails::from(extension)
                })
        });
        let Some(details) = details else {
            return false;
        };
        self.tab = Tab::Installed;
        self.query.clear();
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.open_details(details, cx);
        self.completed = updated.then_some(Mutation::Update);
        true
    }

    fn open_details(&mut self, details: ExtensionDetails, cx: &mut Context<Self>) {
        let same = self
            .selected
            .as_ref()
            .is_some_and(|selected| selected.name == details.name);
        if !same {
            self.screenshot = 0;
            self.jumped = None;
            self.detail_scroll
                .set_offset_preserving_target(point(px(0.0), px(0.0)));
        }
        self.selected = Some(details);
        self.error = None;
        cx.notify();
    }

    fn enable(&mut self, name: &str, enabled: bool, cx: &mut Context<Self>) {
        self.change_extension(name, Some(enabled), cx);
    }

    fn remove(&mut self, name: &str, unpacked: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        let name = name.to_owned();
        let parent = muxy_ui::dialog::Parent::new(window.window_handle(), self.style());
        cx.spawn(async move |view, cx| {
            let answer =
                crate::views::confirm::prompt_remove_extension(&parent, &name, unpacked, cx).await;
            let _ = view.update(cx, |view, cx| match answer {
                Ok(true) if view.busy(cx) => {
                    view.error = Some(
                        tr!("Wait for the current extension action to finish, then try again.")
                            .to_string(),
                    );
                    cx.notify();
                }
                Ok(true) => view.change_extension(&name, None, cx),
                Ok(false) => {}
                Err(error) => {
                    view.error = Some(error);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn change_extension(&mut self, name: &str, enabled: Option<bool>, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        let name = name.to_owned();
        let checks = if enabled == Some(true) {
            Vec::new()
        } else {
            self.model
                .update(cx, |model, cx| {
                    model.extension_close_checks(Some(&name), cx)
                })
                .unwrap_or_default()
        };
        self.mutation = Some(match enabled {
            Some(true) => Mutation::Enable,
            Some(false) => Mutation::Disable,
            None => Mutation::Remove,
        });
        self.error = None;
        cx.spawn(async move |view, cx| {
            let mut prevented = false;
            for surface in checks {
                let check = surface.update(cx, crate::views::webview::Webview::before_close);
                if check.recv().await.unwrap_or(true) {
                    prevented = true;
                    break;
                }
            }
            let result = if prevented {
                Err(
                    tr!("The extension kept an open view. Save or close it before continuing.")
                        .to_string(),
                )
            } else {
                match view.update(cx, |view, cx| {
                    view.model.update(cx, |model, cx| match enabled {
                        Some(enabled) => model.set_extension_enabled(&name, enabled, cx),
                        None => model.remove_extension(&name, cx),
                    })
                }) {
                    Ok(Ok(task)) => task.await,
                    Ok(Err(error)) | Err(error) => Err(error.to_string()),
                }
            };
            let _ = view.update(cx, |view, cx| {
                view.mutation = None;
                match result {
                    Ok(()) => {
                        view.error = None;
                        if enabled.is_none() {
                            view.selected = None;
                        }
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_permissions(&mut self, owner: &str, cx: &mut Context<Self>) {
        let owner = owner.to_owned();
        self.run(
            Mutation::ResetPermissions,
            move |model, cx| model.reset_extension_permissions(&owner, cx),
            cx,
        );
    }

    fn remove_rule(&mut self, owner: &str, rule: Rule, cx: &mut Context<Self>) {
        let owner = owner.to_owned();
        self.run(
            Mutation::RemoveRule,
            move |model, cx| model.remove_extension_rule(&owner, rule, cx),
            cx,
        );
    }

    fn trust(&mut self, owner: &str, window: &mut Window, cx: &mut Context<Self>) {
        let owner = owner.to_owned();
        let parent = muxy_ui::dialog::Parent::new(window.window_handle(), self.style());
        cx.spawn(async move |view, cx| {
            let (title, message) = AppModel::trust_question(&owner);
            let [cancel, allow] = AppModel::trust_buttons();
            let answer =
                muxy_ui::dialog::choose(&parent, &title, &message, &[&cancel, &allow], cx).await;
            match answer {
                Ok(Some(1)) => {
                    let _ = view.update(cx, |view, cx| view.set_trusted(&owner, true, cx));
                }
                Ok(_) => {}
                Err(error) => {
                    let _ = view.update(cx, |view, cx| {
                        view.error = Some(error.to_string());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn set_trusted(&mut self, owner: &str, trusted: bool, cx: &mut Context<Self>) {
        let owner = owner.to_owned();
        self.run(
            if trusted {
                Mutation::Trust
            } else {
                Mutation::Untrust
            },
            move |model, cx| model.set_extension_trusted(&owner, trusted, cx),
            cx,
        );
    }

    fn run(
        &mut self,
        mutation: Mutation,
        change: impl FnOnce(&mut AppModel, &mut Context<AppModel>) -> runtime::Task<Result<(), String>>,
        cx: &mut Context<Self>,
    ) {
        if self.mutating(cx) {
            return;
        }
        let task = self.model.update(cx, change);
        self.mutation = Some(mutation);
        self.completed = None;
        self.error = None;
        then(cx, settled(task), move |view, result, cx| {
            view.mutation = None;
            view.completed = result.is_ok().then_some(mutation);
            view.error = result.err();
            cx.notify();
        })
        .detach();
    }

    fn reveal(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.open_in_background(
            move || crate::opener::reveal(&path),
            |error| tr!("Could not show the file: %@", error).to_string(),
            cx,
        );
    }

    fn open_link(&mut self, url: String, cx: &mut Context<Self>) {
        self.open_in_background(
            move || crate::opener::open_url(&url, None),
            |error| tr!("Could not open link: %@", error).to_string(),
            cx,
        );
    }

    fn open_in_background(
        &mut self,
        open: impl FnOnce() -> std::io::Result<()> + Send + 'static,
        describe: fn(String) -> String,
        cx: &mut Context<Self>,
    ) {
        let page = self.current_page();
        match crate::opener::submit(open) {
            Ok(result) => then(
                cx,
                async move { result.recv().await },
                move |view, result, cx| {
                    if let Ok(Err(error)) = result {
                        view.show_open_error(&page, describe(error.to_string()), cx);
                    }
                },
            )
            .detach(),
            Err(error) => self.error = Some(describe(error.to_string())),
        }
    }

    fn current_page(&self) -> (Tab, Option<String>) {
        let selected = self.selected.as_ref().map(|details| details.name.clone());
        (self.tab, selected)
    }

    fn show_open_error(
        &mut self,
        page: &(Tab, Option<String>),
        error: String,
        cx: &mut Context<Self>,
    ) {
        if self.current_page() != *page {
            return;
        }
        self.error = Some(error);
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        let task = self.model.update(cx, AppModel::reload_extensions);
        self.pictures.forget_files(cx);
        self.mutation = Some(Mutation::Reload);
        self.completed = None;
        self.error = None;
        then(cx, settled(task), move |view, result, cx| {
            view.pictures.forget_files(cx);
            view.mutation = None;
            view.completed = result.is_ok().then_some(Mutation::Reload);
            view.error = result.err();
            cx.notify();
        })
        .detach();
        cx.notify();
    }

    fn agent_task(&self, task: AgentTask, cx: &mut Context<Self>) {
        let _ = self
            .model
            .update(cx, |model, cx| model.open_extension_agent(task, cx));
    }

    fn publish(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        let name = name.to_owned();
        let task = self
            .model
            .update(cx, |model, cx| model.publish_extension(&name, cx));
        self.mutation = Some(Mutation::Publish);
        self.published = None;
        self.error = None;
        then(
            cx,
            async move {
                match task {
                    Ok(task) => task.await,
                    Err(error) => Err(PublishFailure::Failed(error.to_string())),
                }
            },
            move |view, result, cx| {
                view.mutation = None;
                match result {
                    Ok(request) => {
                        view.install_status = Some(if request.updated {
                            tr!("Updated the open pull request on %@.", request.branch).to_string()
                        } else {
                            tr!("Opened a pull request from %@.", request.branch).to_string()
                        });
                        view.published = Some((name.clone(), request.url));
                    }
                    Err(PublishFailure::Declined) => {}
                    Err(PublishFailure::Failed(error)) => view.error = Some(error),
                    Err(failure) => {
                        let _ = view.model.update(cx, |model, cx| {
                            model.offer_publish_help(&name, &failure, cx);
                        });
                    }
                }
                cx.notify();
            },
        )
        .detach();
        cx.notify();
    }

    fn button_label<'a>(&self, id: &str, idle: &'a str, cx: &runtime::App) -> &'a str {
        let mutation = self
            .mutation
            .or_else(|| self.active_install(cx).map(Mutation::from));
        if let Some(mutation) = mutation
            && mutation.button() == id
        {
            return mutation.label(idle);
        }
        match self.completed {
            Some(Mutation::Reload) if id == "extension-reload" => return tr_key!("Reloaded"),
            Some(Mutation::ResetPermissions) if id == "extension-reset-permissions" => {
                return tr_key!("Cleared");
            }
            _ => {}
        }
        match &self.loading {
            Some(Loading::Details(_)) if id == "extension-check-update" => tr_key!("Checking…"),
            Some(Loading::More) if id == "extension-more" => tr_key!("Loading…"),
            _ => idle,
        }
    }

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stack<Identified> {
        self.styled_button(id, label, ButtonKind::Secondary, action, cx)
    }

    fn styled_button(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        kind: ButtonKind,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stack<Identified> {
        let id = id.into();
        let text = translate(self.button_label(&id, label, cx));
        let style = &self.layout_style();
        let button =
            controls::Button::new(style, format!("settings-button-{id}"), &text).kind(kind);
        let button = if kind == ButtonKind::Link {
            button.icon(Icon::ArrowUpRight)
        } else {
            button
        };
        button
            .enabled(!self.busy(cx))
            .test_selector(|| id.to_string())
            .on_activate(cx.listener(move |view, _, window, cx| {
                if !view.busy(cx) {
                    view.completed = None;
                    view.install_status = None;
                    action(view, window, cx);
                    cx.notify();
                }
            }))
    }
}

impl Render for ExtensionsView {
    #[allow(clippy::too_many_lines, reason = "The page's one declarative layout")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(model) = self.model.upgrade() else {
            return muxy_ui::empty();
        };
        let selected = self.selected.as_ref().and_then(|details| {
            let name = details.name.as_str();
            let runtime = &model.read(cx).extensions;
            let extension = runtime.registry.extensions.get(name)?.clone();
            let stored = runtime.settings.get(name).cloned().unwrap_or_default();
            Some((extension, stored))
        });
        if let Some((extension, stored)) = selected {
            self.sync_setting_inputs(&extension, &stored, window, cx);
        }
        let registry = &model.read(cx).extensions.registry;
        let installed: Vec<_> = registry
            .extensions
            .values()
            .cloned()
            .map(|extension| {
                let enabled = registry.enabled(&extension.name).is_some();
                let unpacked = registry.is_unpacked(&extension.name);
                (extension, enabled, unpacked)
            })
            .collect();
        let errors = registry.errors.clone();
        let status = self.status_note(cx);
        let capabilities = &model.read(cx).capabilities;
        let mut unavailable: Vec<_> = [
            muxy_core::capability::Feature::ExtensionScripts,
            muxy_core::capability::Feature::ExtensionWebviews,
        ]
        .into_iter()
        .filter_map(|feature| capabilities.reason(feature))
        .map(SharedString::from)
        .collect();
        if !unavailable.is_empty() {
            unavailable.push(tr!(
                "Language packs and other resource-only extensions keep working."
            ));
        }

        if self.error != self.shown_error {
            if self.error.is_some() {
                let top = point(px(0.0), px(0.0));
                self.list_scroll.set_offset(top);
                self.detail_scroll.set_offset_preserving_target(top);
                self.jumped = None;
            }
            self.shown_error.clone_from(&self.error);
        }
        let mut children: Vec<AnyElement> = Vec::new();
        if let Some(error) = &self.error {
            children.push(
                Form::new(&self.style())
                    .note(error, true)
                    .id("extension-error")
                    .label(error.clone())
                    .live_region(LiveRegion::Assertive)
                    .into_any_element(),
            );
        }
        if let Some(status) = &status {
            children.push(
                Form::new(&self.style())
                    .note(status, false)
                    .id("extension-status")
                    .label(status.clone())
                    .live_region(LiveRegion::Polite)
                    .into_any_element(),
            );
        }
        children.extend(errors.iter().enumerate().map(|(index, error)| {
            Form::new(&self.style())
                .note(error, true)
                .id(("extension-registry-error", index))
                .label(error.clone())
                .live_region(LiveRegion::Assertive)
                .into_any_element()
        }));
        children.extend(unavailable.iter().map(|reason| {
            Form::new(&self.style())
                .note(reason, false)
                .into_any_element()
        }));
        let mut sections = Vec::new();
        if let Some(details) = &self.selected {
            for (section, child) in self.detail_children(details, &installed, cx) {
                if let Some(section) = section {
                    sections.push((section, children.len()));
                }
                children.push(child);
            }
        } else if self.tab == Tab::Installed {
            children.push(self.installed_body(&installed, cx).into_any_element());
        } else {
            children.push(self.marketplace_body(cx).into_any_element());
        }
        self.sections = sections;

        let header = if let Some(details) = &self.selected {
            self.detail_bar(details, &installed, cx)
        } else {
            self.header(&installed, cx).child(self.toolbar(cx))
        };
        let width = self.width.clone();
        let view = cx.entity_id();
        let (scroll, scroll_id) = if self.selected.is_some() {
            (&self.detail_scroll, "extension-detail-scroll")
        } else {
            (&self.list_scroll, "extension-list-scroll")
        };

        Stack::new(&self.style())
            .direction(Direction::Column)
            .fill()
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .text_style(TextStyle::BODY)
            .child(
                muxy_ui::Scroll::new(&self.style(), "extension-header-scroll")
                    .margin(Sides::HORIZONTAL, -controls::FOCUS_ROOM)
                    .padding_on(Sides::HORIZONTAL, controls::FOCUS_ROOM)
                    .child(
                        header
                            .fixed()
                            .padding_on(Sides::TOP, Space::S2)
                            .padding_on(Sides::BOTTOM, Space::S7)
                            .border_width(Sides::BOTTOM, BorderWidth::Hairline)
                            .border_paint(Paint::Border),
                    ),
            )
            .child(
                Stack::block(&self.style())
                    .relative()
                    .flexible()
                    .min_height(Length::ZERO)
                    .min_width(Length::ZERO)
                    .child(muxy_ui::Measure::width_changes(
                        &self.style(),
                        width,
                        px(0.5),
                        view,
                    ))
                    .child(
                        muxy_ui::Scroll::with_state(&self.style(), scroll_id, scroll)
                            .on_scroll(cx.listener(|view, _, _, cx| {
                                if view.selected.is_some() {
                                    view.jumped = None;
                                    cx.notify();
                                }
                            }))
                            .height(Length::FULL)
                            .gap(Space::S7)
                            .margin(Sides::HORIZONTAL, -controls::FOCUS_ROOM)
                            .padding_on(Sides::HORIZONTAL, controls::FOCUS_ROOM)
                            .padding_on(Sides::BOTTOM, Space::S7)
                            .padding_on(
                                Sides::TOP,
                                if self.selected.is_some()
                                    || self.layout(cx)
                                        == muxy_app_core::settings::ExtensionsLayout::Grid
                                {
                                    Space::S7
                                } else {
                                    controls::FOCUS_ROOM
                                },
                            )
                            .children(children),
                    ),
            )
            .into_any_element()
    }
}

impl ExtensionsView {
    fn style(&self) -> Style {
        Style::new(self.theme.clone(), self.metrics)
    }

    pub(crate) fn open_listing(&mut self, name: String, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        let source = self.installed_from(&name, cx);
        self.tab = Tab::Marketplace;
        self.category = None;
        self.query.clear();
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.items.clear();
        self.page = 1;
        self.has_next = false;
        self.selected = None;
        self.completed = None;
        self.install_status = None;
        self.loading = None;
        self.details(source, name, cx);
    }

    fn close_details(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.error = None;
        if self.tab == Tab::Marketplace && self.items.is_empty() {
            self.fetch(true, cx);
        }
        cx.notify();
    }

    pub(crate) fn browse_languages(&mut self, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        self.category = Some("localization");
        self.query.clear();
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.switch_tab(Tab::Marketplace, cx);
    }

    fn switch_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        self.tab = tab;
        self.selected = None;
        self.error = None;
        self.completed = None;
        self.revision += 1;
        self.install_status = None;
        self.loading = None;
        if tab == Tab::Marketplace {
            self.fetch(true, cx);
        }
        cx.notify();
    }

    fn header(&self, installed: &[(Extension, bool, bool)], cx: &Context<Self>) -> Stack {
        let heading =
            collection::page_title(&self.layout_style())
                .fixed()
                .child(accessibility::label(
                    "extensions-heading",
                    tr!("Extensions"),
                ));
        let tabs = Stack::block(&self.style())
            .fixed()
            .child(self.tab_control(installed.len(), cx));
        let installed_tab = self.tab == Tab::Installed;
        let packaged = installed.iter().any(|(_, _, unpacked)| !unpacked);
        let status = Stack::new(&self.style())
            .flexible()
            .min_width(Length::ZERO)
            .justify(Justify::End)
            .when(installed_tab && packaged, |status| {
                status.children(self.update_status(cx))
            });
        let actions = installed_tab.then(|| self.header_actions(installed, cx));
        let row = || {
            Stack::new(&self.style())
                .align(Align::Center)
                .gap(Space::S6)
        };
        let compact = self.compact();
        let header = Stack::new(&self.layout_style())
            .direction(Direction::Column)
            .gap(Space::S6);
        if compact {
            header
                .child(
                    row()
                        .align(Align::Start)
                        .child(heading)
                        .child(Spacer::new(&self.style()))
                        .children(actions),
                )
                .child(row().child(tabs).child(status))
        } else {
            header.child(
                row()
                    .align(Align::Start)
                    .child(heading)
                    .child(tabs)
                    .child(status)
                    .children(actions),
            )
        }
    }

    fn tab_control(&self, installed: usize, cx: &Context<Self>) -> AnyElement {
        let enabled = !self.mutating(cx);
        let choices = [
            Choice::new(
                "installed",
                if installed == 0 {
                    tr!("Installed")
                } else {
                    tr!("Installed (%@)", installed.to_string())
                },
            ),
            Choice::new("marketplace", tr!("Browse")),
        ]
        .map(|mut choice| {
            choice.enabled = enabled;
            choice
        });
        controls::segmented(
            &self.layout_style(),
            controls::ControlSize::Medium,
            "extensions",
            &tr!("Extensions"),
            &choices,
            if self.tab == Tab::Installed {
                "installed"
            } else {
                "marketplace"
            },
            cx.listener(|view, value: &SharedString, _, cx| {
                view.switch_tab(
                    if value.as_ref() == "installed" {
                        Tab::Installed
                    } else {
                        Tab::Marketplace
                    },
                    cx,
                );
            }),
        )
        .max_height(self.metrics.control_medium())
        .into_any_element()
    }

    fn update_status(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let model = self.model.upgrade()?;
        let model = model.read(cx);
        let (message, error) = match model.extension_update_check() {
            UpdateCheck::Idle => return None,
            UpdateCheck::Checking => (tr!("Checking for extension updates…"), false),
            UpdateCheck::Complete => (
                match model.extension_update_count() {
                    0 => tr!("All extensions are up to date."),
                    1 => tr!("1 update available"),
                    count => tr!("%@ updates available", count.to_string()),
                },
                false,
            ),
            UpdateCheck::Failed(error) => (
                tr!("Could not check for extension updates: %@", error),
                true,
            ),
        };
        let status = Stack::block(&self.style())
            .id("extension-check-status")
            .min_width(Length::ZERO)
            .truncate()
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(if error { Paint::Danger } else { Paint::FgMuted })
            .child(message.clone())
            .tooltip(message.clone());
        Some(
            status
                .label(message)
                .live_region(if error {
                    LiveRegion::Assertive
                } else {
                    LiveRegion::Polite
                })
                .into_any_element(),
        )
    }

    fn compact(&self) -> bool {
        let width = self.width.get();
        width > px(0.0) && width < self.layout_metrics.scaled(720.0)
    }

    fn icon_button(
        &self,
        id: &str,
        label: &'static str,
        icon: Icon,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stack<Identified> {
        let checking = id == "extension-check-updates"
            && self.model.upgrade().is_some_and(|model| {
                *model.read(cx).extension_update_check() == UpdateCheck::Checking
            });
        let label = if checking {
            tr!("Checking…")
        } else {
            translate(self.button_label(id, label, cx))
        };
        controls::Button::new(&self.layout_style(), format!("settings-button-{id}"), "")
            .kind(ButtonKind::Ghost)
            .named(&label)
            .icon(icon)
            .enabled(!self.busy(cx) && !checking)
            .on_activate(cx.listener(move |view, _, window, cx| {
                if !view.busy(cx) {
                    view.completed = None;
                    view.install_status = None;
                    action(view, window, cx);
                    cx.notify();
                }
            }))
            .tooltip(label)
    }

    fn header_actions(&self, installed: &[(Extension, bool, bool)], cx: &Context<Self>) -> Stack {
        let updates = self
            .model
            .upgrade()
            .map_or(0, |model| model.read(cx).extension_update_count());
        let packaged = installed.iter().any(|(_, _, unpacked)| !unpacked);
        collection::actions(&self.layout_style())
            .fixed()
            .child(self.icon_button(
                "extension-load",
                tr_key!("Load Unpacked…"),
                Icon::Folder,
                |view, _, cx| view.load_unpacked(cx),
                cx,
            ))
            .child(self.icon_button(
                "extension-reload",
                tr_key!("Reload"),
                Icon::Refresh,
                |view, _, cx| view.reload(cx),
                cx,
            ))
            .when(packaged, |actions| {
                actions.child(
                    self.icon_button(
                        "extension-check-updates",
                        tr_key!("Check for updates"),
                        Icon::CheckCircle,
                        |view, _, cx| view.check_updates(cx),
                        cx,
                    )
                    .test_selector(|| "extension-check-updates".into()),
                )
            })
            .when(packaged && updates > 0, |actions| {
                actions.child(
                    self.styled_button(
                        "extension-update-all",
                        tr_key!("Update all"),
                        ButtonKind::Primary,
                        |view, _, cx| view.update_all(cx),
                        cx,
                    )
                    .description(if updates == 1 {
                        tr!("1 update available")
                    } else {
                        tr!("%@ updates available", updates.to_string())
                    })
                    .child(controls::count_on_accent(&self.layout_style(), updates)),
                )
            })
    }

    fn card(&self) -> Stack {
        controls::card(&self.style()).fixed().width(Length::FULL)
    }

    fn badge(&self, text: impl Into<SharedString>, active: bool) -> Stack {
        let line = (self.metrics.font_footnote() * super::CONTENT_LINE_HEIGHT).ceil();
        Stack::new(&self.style())
            .fixed()
            .align(Align::Center)
            .min_height(line + self.metrics.spacing2())
            .child(controls::badge(&self.layout_style(), active).child(text.into()))
    }

    fn section(&self, title: &str, content: impl IntoElement) -> Stack {
        self.section_with_actions(title, Stack::block(&self.style()), content)
    }

    fn section_with_actions(
        &self,
        title: &str,
        actions: impl IntoElement,
        content: impl IntoElement,
    ) -> Stack {
        collection::section(
            &self.layout_style(),
            accessibility::label(
                SharedString::from(format!("extension-section-{title}")),
                title.to_owned(),
            ),
            actions,
        )
        .child(content)
    }

    fn rules_section(&self, owner: &str, model: &AppModel, cx: &Context<Self>) -> Stack {
        let rules = model.extension_rules(owner);
        let trusted = model.extension_trusted(owner);
        let audit_log = model.extension_audit_log();
        let clear = owner.to_owned();
        let trust = owner.to_owned();
        let actions = collection::actions(&self.layout_style())
            .wrap(true)
            .child(self.button(
                "extension-audit-log",
                tr_key!("Reveal audit log"),
                move |view, _, cx| view.reveal(audit_log.clone(), cx),
                cx,
            ))
            .when(!rules.is_empty(), |actions| {
                actions.child(self.button(
                    "extension-reset-permissions",
                    tr_key!("Clear all"),
                    move |view, _, cx| view.reset_permissions(&clear, cx),
                    cx,
                ))
            })
            .when(!trusted, |actions| {
                actions.child(self.styled_button(
                    "extension-trust",
                    tr_key!("Always Allow…"),
                    ButtonKind::Danger,
                    move |view, window, cx| view.trust(&trust, window, cx),
                    cx,
                ))
            });
        let content = if rules.is_empty() {
            Stack::block(&self.style()).text_paint(Paint::FgMuted).child(accessibility::label(
                "extension-no-rules",
                tr!("No saved rules. When you choose to remember an answer to a permission request, it appears here."),
            ))
        } else {
            rules.iter().enumerate().fold(
                Stack::new(&self.style())
                    .direction(Direction::Column)
                    .gap(Space::S3),
                |list, (index, rule)| list.child(self.rule_row(owner, index, rule, cx)),
            )
        };
        let content = Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S6)
            .when(trusted, |column| column.child(self.trusted_row(owner, cx)))
            .child(content);
        self.section_with_actions(&tr!("Permission rules"), actions, content)
    }

    fn trusted_row(&self, owner: &str, cx: &Context<Self>) -> Stack {
        let owner = owner.to_owned();
        Stack::new(&self.style()).align(Align::Center)
            .wrap(true)
            .justify(Justify::SpaceBetween)
            .gap(Space::S6)
            .padding_on(Sides::HORIZONTAL, Space::S5)
            .padding_on(Sides::VERTICAL, Space::S3)
            .radius(Radius::SM)
            .border_width(Sides::ALL, BorderWidth::Hairline)
            .border_paint(Paint::Danger)
            .child(
                Stack::block(&self.style())
                    .flexible()
                    .min_width(Length::ZERO)
                    .text_paint(Paint::Danger)
                    .child(accessibility::label(
                        "extension-trusted",
                        tr!("Always allowed: every permission request from this extension is allowed without asking, and the rules below don't apply."),
                    )),
            )
            .child(self.button(
                "extension-untrust",
                tr_key!("Stop Always Allowing"),
                move |view, _, cx| view.set_trusted(&owner, false, cx),
                cx,
            ))
    }

    fn rule_row(&self, owner: &str, index: usize, rule: &Rule, cx: &Context<Self>) -> Stack {
        let (decision, color) = match rule.consent {
            Consent::Allow => (tr!("allow"), Paint::DiffAdd),
            Consent::Blocked => (tr!("blocked"), Paint::Danger),
            Consent::Deny | Consent::Ask => (tr!("deny"), Paint::Danger),
        };
        let scope = if rule.consent == Consent::Blocked {
            tr!("blocks all %@", rule.gate.kind())
        } else {
            rule.scope().into()
        };
        let (owner, removed) = (owner.to_owned(), rule.clone());
        let name = tr!("Remove %@ %@ %@", &decision, rule.gate.name(), &scope);
        Form::new(&self.layout_style())
            .action_row()
            .wrap(false)
            .child(
                Stack::block(&self.style())
                    .fixed()
                    .width(self.layout_metrics.scaled(64.0))
                    .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
                    .text_paint(color)
                    .child(decision),
            )
            .child(
                Stack::block(&self.style())
                    .fixed()
                    .width(self.layout_metrics.scaled(130.0))
                    .truncate()
                    .child(rule.gate.name()),
            )
            .child(
                Stack::block(&self.style())
                    .flexible()
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(
                        TextStyle::default().family(FontFamily::Named(".SystemUIFontMonospaced")),
                    )
                    .text_paint(Paint::FgMuted)
                    .child(scope),
            )
            .child(
                self.styled_button(
                    format!("extension-rule-remove-{index}"),
                    tr_key!("Remove"),
                    ButtonKind::Secondary,
                    move |view, _, cx| view.remove_rule(&owner, removed.clone(), cx),
                    cx,
                )
                .label(name),
            )
    }

    fn empty_state(&self, title: &str, description: &str) -> Stack {
        Stack::new(&self.style())
            .direction(Direction::Column)
            .fixed()
            .width(Length::FULL)
            .align(Align::Center)
            .gap(Space::S6)
            .padding(Space::S9)
            .child(IconGlyph::new(
                Icon::Puzzle,
                self.metrics.icon_xxl(),
                self.theme.fg_muted,
            ))
            .child(
                Stack::block(&self.style())
                    .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD))
                    .child(accessibility::label(
                        "extension-empty-title",
                        title.to_owned(),
                    )),
            )
            .child(
                Stack::block(&self.style())
                    .text_paint(Paint::FgMuted)
                    .text_style(TextStyle::default().align(muxy_ui::TextAlign::Center))
                    .child(accessibility::label(
                        "extension-empty-description",
                        description.to_owned(),
                    )),
            )
    }

    fn agent_action(
        &self,
        extension: &Extension,
        unpacked: bool,
        cx: &Context<Self>,
    ) -> Option<(&'static str, AgentTask)> {
        let name = extension.name.clone();
        if unpacked {
            let folder = self
                .model
                .upgrade()?
                .read(cx)
                .extension_source(&name)
                .ok()?;
            return Some((
                tr_key!("Edit with Agent…"),
                AgentTask::Edit { name, folder },
            ));
        }
        Some((
            tr_key!("Clone and Modify…"),
            AgentTask::Clone {
                name,
                installed: extension.directory.clone(),
            },
        ))
    }

    fn agent_button(
        &self,
        id: &str,
        extension: &Extension,
        unpacked: bool,
        cx: &Context<Self>,
    ) -> Option<Stack<Identified>> {
        let (label, task) = self.agent_action(extension, unpacked, cx)?;
        Some(self.styled_button(
            format!("{id}-{}", extension.name),
            label,
            ButtonKind::Secondary,
            move |view, _, cx| view.agent_task(task.clone(), cx),
            cx,
        ))
    }
}

fn permissions_note(permissions: Option<&BTreeSet<String>>) -> Option<SharedString> {
    match permissions {
        None => Some(tr!(
            "The marketplace did not list this extension's permissions."
        )),
        Some(permissions) if permissions.is_empty() => Some(tr!("No permissions requested.")),
        Some(_) => None,
    }
}
