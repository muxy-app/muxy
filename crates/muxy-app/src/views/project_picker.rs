mod targets;

use super::overlays::Overlay;
use crate::l10n::{tr, tr_key, translate};
use crate::model::{AppModel, PendingRemote, RemoteIntent};
use muxy_app_core::extension_link::ExtensionLink;
use muxy_app_core::session_link::SessionLink;
use muxy_app_core::{ProjectStatus, ServerId, settings::Keymap};
use muxy_core::shortcuts::{ShortcutId, ShortcutSettings};
use muxy_desktop_core::picker::path_service::{self, DirectoryItem, TypedPathState};
use muxy_desktop_core::picker::remote::RemoteFolders;
use muxy_desktop_core::picker::search::{SearchService, Snapshot};
use muxy_desktop_core::picker::session::{InputMode, LoadState, Session};
use muxy_ui::command_palette::Registry;
use muxy_ui::icon::Icon;
use muxy_ui::picker::{
    Picker, PickerAction, PickerConfig, PickerEvent as ListEvent, PickerFooterStyle, PickerItem,
    PickerLeading, PickerRow, PickerStatus,
};
use muxy_ui::runtime::{
    self, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Render, Subscription,
};
use muxy_ui::task::{after, each};
use muxy_ui::theme::{Metrics, Theme};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use targets::Target;

const RELOAD_DELAY: Duration = Duration::from_millis(100);
const LOADING_MESSAGE_DELAY: Duration = Duration::from_millis(500);
const SEARCH_RESULT_LIMIT: usize = 50;
const DIRECTORY_CACHE_LIMIT: usize = 64;
const DIRECTORY_CACHE_ITEMS: usize = 50_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Purpose {
    AddProject,
    NewTab,
}

pub(crate) enum PickerEvent {
    ConfirmTarget {
        target: Target,
        secondary: bool,
    },
    Confirm {
        path: String,
        create_if_missing: bool,
        home_terminal: bool,
    },
    ChooseFolder {
        directory: String,
    },
    Retry,
    Dismiss,
}

pub(crate) struct ProjectPicker {
    purpose: Purpose,
    session: Session,
    search: SearchService,
    targets: Registry<Target>,
    shortcuts: [Option<String>; 2],
    remote: Option<RemoteFolders>,
    listing_error: Option<String>,
    picker: Entity<Picker>,
    generation: usize,
    cancelled: Arc<AtomicBool>,
    directory_cache: std::collections::HashMap<String, Vec<DirectoryItem>>,
    directory_cache_order: Vec<String>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PickerEvent> for ProjectPicker {}

impl Focusable for ProjectPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl ProjectPicker {
    pub(crate) fn new(
        purpose: Purpose,
        search: SearchService,
        search_root: &str,
        project_paths: Vec<String>,
        theme: Rc<Theme>,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Self {
        let session = Session::new(search_root, project_paths);
        let picker = Self::build(purpose, session, search, None, theme, metrics, cx);
        let warm_root = picker.session.search_root_path.clone();
        let warm_search = picker.search.clone();
        let cancelled = picker.cancelled.clone();
        cx.background_executor()
            .spawn(async move { warm_search.prepare(&warm_root, &cancelled) })
            .detach();
        picker
    }

    pub(crate) fn remote(
        purpose: Purpose,
        folders: RemoteFolders,
        project_paths: Vec<String>,
        theme: Rc<Theme>,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Self {
        let session = Session::remote(&folders.home, project_paths);
        Self::build(
            purpose,
            session,
            SearchService::new(),
            Some(folders),
            theme,
            metrics,
            cx,
        )
    }

    fn build(
        purpose: Purpose,
        session: Session,
        search: SearchService,
        remote: Option<RemoteFolders>,
        theme: Rc<Theme>,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder(
            purpose,
            remote.as_ref().map(|folders| folders.name.as_str()),
            None,
        );
        let picker = cx.new(|cx| {
            Picker::new(
                PickerConfig {
                    completion_on_tab: true,
                    confirm_on_click: false,
                    footer_style: PickerFooterStyle::Compact,
                    ..PickerConfig::new("project-picker", placeholder)
                },
                theme,
                metrics,
                cx,
            )
        });
        let subscription =
            cx.subscribe(
                &picker,
                |project_picker: &mut Self, _, event, cx| match event {
                    ListEvent::QueryChanged { query, .. } => {
                        project_picker.session.set_input(query.as_ref());
                        project_picker.reload(cx);
                    }
                    ListEvent::Confirmed(_) | ListEvent::Submitted { secondary: false } => {
                        project_picker.confirm(false, cx);
                    }
                    ListEvent::RowClicked { row, .. } => {
                        project_picker.activate(row.as_ref(), cx);
                    }
                    ListEvent::SelectionChanged(selection) => {
                        project_picker.select(selection.id.as_ref(), cx);
                    }
                    ListEvent::SecondaryConfirmed(_) | ListEvent::Submitted { secondary: true } => {
                        project_picker.confirm(true, cx);
                    }
                    ListEvent::CompletionRequested => {
                        project_picker.complete_highlighted(cx);
                    }
                    ListEvent::NavigateBackRequested => project_picker.go_back(cx),
                    ListEvent::FooterAction(action) => match action.as_ref() {
                        "confirm" => project_picker.confirm(false, cx),
                        "secondary-confirm" => project_picker.confirm(true, cx),
                        "finder" => project_picker.choose_folder(cx),
                        PickerAction::RETRY => {
                            project_picker.picker.update(cx, Picker::focus_query);
                            cx.emit(PickerEvent::Retry);
                        }
                        _ => {}
                    },
                    ListEvent::Dismissed => cx.emit(PickerEvent::Dismiss),
                    _ => {}
                },
            );
        let mut project_picker = Self {
            purpose,
            session,
            search,
            targets: Registry::default(),
            shortcuts: [None, None],
            remote,
            listing_error: None,
            picker,
            generation: 0,
            cancelled: Arc::new(AtomicBool::new(false)),
            directory_cache: std::collections::HashMap::new(),
            directory_cache_order: Vec::new(),
            _subscriptions: vec![subscription],
        };
        project_picker.picker.update(cx, |picker, cx| {
            picker.set_query(project_picker.session.input.clone(), cx);
        });
        project_picker.reload(cx);
        project_picker
    }

    pub(crate) fn name_computer(&self, computer: &str, cx: &mut Context<Self>) {
        let text = placeholder(self.purpose, None, Some(computer));
        self.picker
            .update(cx, |picker, cx| picker.set_placeholder(text, cx));
    }

    pub(crate) fn purpose(&self) -> Purpose {
        self.purpose
    }

    fn set_shortcuts(&mut self, keymap: &Keymap) {
        self.shortcuts = [
            ShortcutId::PopoverConfirm,
            ShortcutId::PopoverSecondaryConfirm,
        ]
        .map(|id| confirmation_shortcut(keymap, id));
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.listing_error = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let mode = self.session.input_mode();
        let query = self.session.search_query().to_owned();
        let root = self.session.search_root_path.clone();
        let paths = self.session.project_paths.clone();
        let path_state = self.session.path_state();
        let search = self.search.clone();
        let cancelled = self.cancelled.clone();

        if mode == InputMode::FolderSearch && (query.is_empty() || self.remote.is_some()) {
            self.session.apply_search_snapshot(Snapshot::default());
            self.sync_picker(cx);
            return;
        }

        if mode == InputMode::Path
            && let Some(items) = self
                .directory_cache
                .get(&path_state.directory_path)
                .cloned()
        {
            self.session
                .apply_directory_snapshot(path_state.directory_items(items), false);
            self.sync_picker(cx);
            return;
        }

        self.sync_picker(cx);
        after(cx, LOADING_MESSAGE_DELAY, move |picker, cx| {
            if picker.generation == generation {
                picker.session.show_loading_message();
                picker.sync_picker(cx);
            }
        })
        .detach();

        match mode {
            InputMode::FolderSearch => {
                cx.spawn(async move |picker, cx| {
                    cx.background_executor().timer(RELOAD_DELAY).await;
                    if picker.read_with(cx, |picker, _| picker.generation).ok() != Some(generation)
                    {
                        return;
                    }
                    let snapshot = cx
                        .background_executor()
                        .spawn(async move {
                            let paths: Vec<String> = paths
                                .into_iter()
                                .filter(|path| Path::new(&path_service::to_native(path)).is_dir())
                                .collect();
                            let mut snapshot = search.search(
                                &query,
                                &root,
                                &paths,
                                SEARCH_RESULT_LIMIT,
                                &cancelled,
                            );
                            snapshot.results.retain(|result| {
                                Path::new(&path_service::to_native(&result.path)).is_dir()
                            });
                            snapshot
                        })
                        .await;
                    let _ = picker.update(cx, |picker, cx| {
                        if picker.generation == generation {
                            picker.session.apply_search_snapshot(snapshot);
                            picker.sync_picker(cx);
                        }
                    });
                })
                .detach();
            }
            InputMode::Path => self.list_directory(path_state.directory_path, generation, cx),
        }
    }

    fn list_directory(&self, directory: String, generation: usize, cx: &mut Context<Self>) {
        let remote = self.remote.clone();
        cx.spawn(async move |picker, cx| {
            cx.background_executor().timer(RELOAD_DELAY).await;
            if picker.read_with(cx, |picker, _| picker.generation).ok() != Some(generation) {
                return;
            }
            let listed = directory.clone();
            let contents = cx
                .background_executor()
                .spawn(async move {
                    match remote {
                        Some(remote) => remote.list(&listed),
                        None => path_service::directory_contents(&listed)
                            .map_err(|error| error.to_string()),
                    }
                })
                .await;
            let _ = picker.update(cx, |picker, cx| {
                if picker.generation != generation {
                    return;
                }
                let path_state = picker.session.path_state();
                picker.listing_error = contents.as_ref().err().cloned();
                match contents {
                    Ok(items) => {
                        picker.cache_items(&directory, items.clone());
                        picker
                            .session
                            .apply_directory_snapshot(path_state.directory_items(items), false);
                    }
                    Err(_) => picker
                        .session
                        .apply_directory_snapshot(path_state.directory_read_failure_items(), true),
                }
                picker.sync_picker(cx);
            });
        })
        .detach();
    }

    fn sync_picker(&self, cx: &mut Context<Self>) {
        let loading = matches!(self.session.load_state, LoadState::Loading { .. });
        let mut items = if loading {
            Vec::new()
        } else {
            match self.session.input_mode() {
                InputMode::FolderSearch => self
                    .session
                    .search_results
                    .iter()
                    .enumerate()
                    .map(|(index, result)| {
                        let mut row =
                            PickerRow::new(format!("search-{index}"), result.name.clone());
                        row.detail = Some(result.display_path.clone().into());
                        row.leading = Some(PickerLeading::Icon(Icon::Folder));
                        PickerItem::Row(row)
                    })
                    .collect(),
                InputMode::Path => self
                    .session
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let mut row = PickerRow::new(
                            format!("path-{index}"),
                            if item.is_parent() {
                                tr!("Parent Directory").to_string()
                            } else {
                                item.name().to_owned()
                            },
                        );
                        row.leading = Some(PickerLeading::Icon(if item.is_parent() {
                            Icon::ChevronLeft
                        } else {
                            Icon::Folder
                        }));
                        PickerItem::Row(row)
                    })
                    .collect(),
            }
        };
        let unreadable = match (&self.remote, &self.listing_error) {
            (Some(_), Some(error)) => error.clone(),
            _ => tr!("Could not read this folder").to_string(),
        };
        if !loading && self.session.shows_unavailable_state() && !items.is_empty() {
            let label = if matches!(self.session.load_state, LoadState::Failed) {
                unreadable.clone()
            } else if self.session.input_mode() == InputMode::Path {
                if self.session.path_state().leaf_filter.is_empty() {
                    tr!("Folder is empty").to_string()
                } else {
                    tr!("No matching folders").to_string()
                }
            } else {
                tr!("No matching folders").to_string()
            };
            let mut row = PickerRow::new("path-unavailable", label);
            row.disabled = true;
            items.push(PickerItem::Row(row));
        }
        let targets = self.target_items();
        let has_targets = !targets.is_empty();
        items.splice(..0, targets);
        let status = match self.session.load_state {
            _ if has_targets => PickerStatus::Ready,
            LoadState::Loading {
                shows_message: true,
            } => PickerStatus::Loading(tr!("Loading folders…")),
            LoadState::Loading {
                shows_message: false,
            } => PickerStatus::Loading("".into()),
            LoadState::Failed if !items.is_empty() => PickerStatus::Ready,
            LoadState::Failed => PickerStatus::Error(unreadable.clone().into()),
            LoadState::Loaded if self.session.shows_unavailable_state() && !items.is_empty() => {
                PickerStatus::Ready
            }
            LoadState::Loaded if self.session.shows_unavailable_state() => {
                PickerStatus::Empty(if self.session.search_query().is_empty() {
                    tr!("Type a folder name, or ~/ to browse")
                } else {
                    tr!("No matching folders")
                })
            }
            LoadState::Loaded => PickerStatus::Ready,
        };
        let ghost = self.session.ghost_text();
        self.picker.update(cx, |picker, cx| {
            picker.set_items(items, cx);
            picker.set_status(status, cx);
            self.sync_selection(picker, cx);
            picker.set_can_navigate_back(self.session.input_mode() == InputMode::Path, cx);
            picker
                .input()
                .update(cx, |input, cx| input.set_ghost(ghost, cx));
        });
    }

    fn sync_selection(&self, picker: &mut Picker, cx: &mut Context<Picker>) {
        if picker
            .selected_row_id()
            .and_then(|id| self.targets.action(id))
            .is_none()
            && let Some(index) = self.session.highlighted_index
        {
            let prefix = match self.session.input_mode() {
                InputMode::FolderSearch => "search",
                InputMode::Path => "path",
            };
            let _ = picker.select_row(&format!("{prefix}-{index}"), cx);
        }
        let target = picker
            .selected_row_id()
            .and_then(|id| self.targets.action(id))
            .copied();
        picker.set_footer_actions(
            self.footer_actions(
                target,
                target.is_none() && self.session.confirmation_path().is_none(),
            ),
            cx,
        );
    }

    fn target_items(&self) -> Vec<PickerItem> {
        let query = self.session.search_query();
        let named = self.session.input_mode() == InputMode::FolderSearch
            || (self.remote.is_some()
                && !query.is_empty()
                && !query.starts_with('~')
                && !query.contains('/'));
        if named {
            self.targets.items(query)
        } else {
            Vec::new()
        }
    }

    fn footer_actions(&self, target: Option<Target>, disabled: bool) -> Vec<PickerAction> {
        let add = if self
            .session
            .confirmation_path()
            .is_some_and(|path| self.missing_remote_folder(&path).is_some())
        {
            tr_key!("Create & Add Project")
        } else {
            self.session.top_right_action_title()
        };
        let titles = match (self.purpose, target) {
            (_, Some(Target::Server(_))) => {
                vec![tr_key!("Browse Folders…"), tr_key!("Terminal in Home")]
            }
            (_, Some(Target::Project(_))) => vec![tr_key!("New Tab")],
            (Purpose::AddProject, None) => vec![add],
            (Purpose::NewTab, None) if self.session.is_existing_project() => {
                vec![tr_key!("New Tab")]
            }
            (Purpose::NewTab, None) => vec![tr_key!("Terminal in Home"), add],
        };
        let mut actions: Vec<_> = ["confirm", "secondary-confirm"]
            .into_iter()
            .zip(titles)
            .zip(&self.shortcuts)
            .map(|((id, title), shortcut)| {
                let mut action = PickerAction::new(id, translate(title));
                action.shortcut = shortcut.clone().map(Into::into);
                action.disabled(disabled)
            })
            .collect();
        if self.purpose == Purpose::AddProject && self.remote.is_none() {
            actions.push(PickerAction::new("finder", crate::opener::browse_label()));
        }
        if self.remote.is_some() && self.listing_error.is_some() {
            actions.push(PickerAction::retry());
        }
        actions
    }

    fn choose_folder(&self, cx: &mut Context<Self>) {
        if self.remote.is_some() {
            return;
        }
        let directory = match self.session.input_mode() {
            InputMode::FolderSearch => self.session.search_root_path.clone(),
            InputMode::Path => self.session.path_state().directory_path,
        };
        cx.emit(PickerEvent::ChooseFolder { directory });
    }

    fn activate(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(target) = self.targets.action(id) {
            cx.emit(PickerEvent::ConfirmTarget {
                target: *target,
                secondary: false,
            });
            return;
        }
        let index = id
            .split_once('-')
            .and_then(|(_, index)| index.parse::<usize>().ok());
        let Some(index) = index else {
            return;
        };
        self.session.select_row(index);
        match self.session.input_mode() {
            InputMode::FolderSearch => self.confirm(false, cx),
            InputMode::Path => {
                let Some(item) = self.session.rows.get(index).cloned() else {
                    return;
                };
                self.session.activate(&item);
                self.apply_input(cx);
            }
        }
    }

    fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(target) = self.targets.action(id).copied() {
            let actions = self.footer_actions(Some(target), false);
            self.picker
                .update(cx, |picker, cx| picker.set_footer_actions(actions, cx));
            return;
        }
        let Some(index) = id
            .split_once('-')
            .and_then(|(_, index)| index.parse::<usize>().ok())
        else {
            return;
        };
        self.session.select_row(index);
        let ghost = self.session.ghost_text();
        let actions = self.footer_actions(None, self.session.confirmation_path().is_none());
        self.picker.update(cx, |picker, cx| {
            picker.set_footer_actions(actions, cx);
            picker
                .input()
                .update(cx, |input, cx| input.set_ghost(ghost, cx));
        });
    }

    fn apply_input(&mut self, cx: &mut Context<Self>) {
        let text = self.session.input.clone();
        self.picker
            .update(cx, |picker, cx| picker.set_query(text, cx));
        self.reload(cx);
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        self.session.go_back();
        self.apply_input(cx);
    }

    fn complete_highlighted(&mut self, cx: &mut Context<Self>) {
        if self
            .picker
            .read(cx)
            .selected_row_id()
            .and_then(|id| self.targets.action(id))
            .is_some()
        {
            return;
        }
        self.session.complete_highlighted();
        self.apply_input(cx);
    }

    fn confirm(&self, secondary: bool, cx: &mut Context<Self>) {
        if let Some(target) = self
            .picker
            .read(cx)
            .selected_row_id()
            .and_then(|id| self.targets.action(id))
        {
            cx.emit(PickerEvent::ConfirmTarget {
                target: *target,
                secondary,
            });
            return;
        }
        let Some(path) = self.session.confirmation_path() else {
            return;
        };
        let home_terminal = match self.purpose {
            Purpose::AddProject if secondary => return,
            Purpose::AddProject => false,
            Purpose::NewTab => !secondary,
        };
        let create_if_missing = !home_terminal
            && self.session.input_mode() == InputMode::Path
            && (self.remote.is_some()
                || self.session.typed_path_state() == TypedPathState::Missing);
        cx.emit(PickerEvent::Confirm {
            path,
            create_if_missing,
            home_terminal,
        });
    }

    fn missing_remote_folder(&self, path: &str) -> Option<String> {
        self.remote.as_ref()?;
        let parent = path_service::parent_path(path);
        let name = path_service::last_component(path);
        let listed = self.directory_cache.get(&parent)?;
        if name.is_empty() || listed.iter().any(|item| item.name() == name) {
            return None;
        }
        let parent = self.session.path_service.abbreviated_display_path(&parent);
        Some(tr!("There is no folder named %@ in %@", name, &parent).to_string())
    }

    fn cache_items(&mut self, directory: &str, items: Vec<DirectoryItem>) {
        if self
            .directory_cache
            .insert(directory.to_owned(), items)
            .is_none()
        {
            self.directory_cache_order.push(directory.to_owned());
        }
        while self.directory_cache_order.len() > DIRECTORY_CACHE_LIMIT
            || self.directory_cache.values().map(Vec::len).sum::<usize>() > DIRECTORY_CACHE_ITEMS
        {
            let evicted = self.directory_cache_order.remove(0);
            self.directory_cache.remove(&evicted);
        }
    }
}

impl Render for ProjectPicker {
    fn render(&mut self, _: &mut runtime::Window, _: &mut Context<Self>) -> impl IntoElement {
        self.picker.clone()
    }
}

impl Drop for ProjectPicker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl AppModel {
    pub(crate) fn open_project_picker(
        &mut self,
        window: &mut runtime::Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_project_picker(self.status_server(), Purpose::AddProject, window, cx);
    }

    pub(crate) fn open_project_picker_on(
        &mut self,
        server: ServerId,
        window: &mut runtime::Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_project_picker(server, Purpose::AddProject, window, cx);
    }

    pub(crate) fn open_new_tab_picker(
        &mut self,
        window: &mut runtime::Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_project_picker(self.status_server(), Purpose::NewTab, window, cx);
    }

    fn toggle_project_picker(
        &mut self,
        server: ServerId,
        purpose: Purpose,
        window: &mut runtime::Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialogs.is_open() {
            return;
        }
        if let Some(Overlay::Projects { picker, .. }) = &self.overlay {
            let open = picker.read(cx).purpose();
            self.dismiss_overlay(cx);
            if open == purpose {
                return;
            }
        }
        let browses = purpose == Purpose::AddProject
            || self.status_of(server) == crate::model::ServerStatus::Connected;
        if self.server_name(server).is_some() && browses {
            self.open_remote_folders(server, purpose, cx);
            return;
        }
        let root = self
            .settings
            .projects
            .search_root
            .clone()
            .or_else(|| self.state.server_home_directory(ServerId::local()))
            .unwrap_or_else(|| PathBuf::from("/"))
            .to_string_lossy()
            .into_owned();
        self.picker_search
            .set_skipped_paths(&self.settings.projects.search_skip);
        let paths = self.project_paths(ServerId::local());
        let targets = match purpose {
            Purpose::AddProject => Registry::default(),
            Purpose::NewTab => targets::registry(self),
        };
        let picker = cx.new(|cx| {
            ProjectPicker::new(
                purpose,
                self.picker_search.clone(),
                &root,
                paths,
                self.theme.clone(),
                self.metrics,
                cx,
            )
        });
        let computer =
            (!self.settings.servers.is_empty()).then(|| self.server_label(ServerId::local()));
        picker.update(cx, |picker, cx| {
            picker.targets = targets;
            if let Some(computer) = &computer {
                picker.name_computer(computer, cx);
            }
        });
        picker.focus_handle(cx).focus(window, cx);
        self.show_project_picker(ServerId::local(), picker, cx);
    }

    pub(crate) fn open_remote_project_picker(&mut self, server: ServerId, cx: &mut Context<Self>) {
        self.open_remote_folders(server, Purpose::AddProject, cx);
    }

    pub(crate) fn open_remote_folders(
        &mut self,
        server: ServerId,
        purpose: Purpose,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.server_name(server).map(str::to_owned) else {
            return;
        };
        let home = self
            .state
            .server_home_directory(server)
            .map(|home| home.to_string_lossy().into_owned());
        let ready = self.server_ready(server);
        let client = self.extensions.client(server);
        let (Some(home), true, true, Some(client)) = (home, ready, self.confirmed(server), client)
        else {
            if ready && self.extensions.client(server).is_none() {
                self.pending_remote =
                    Some(PendingRemote::new(server, RemoteIntent::Folders(purpose)));
                self.extension_client(server, cx);
            } else {
                self.connect_for(server, RemoteIntent::Folders(purpose), cx);
            }
            cx.notify();
            return;
        };
        self.pending_remote = None;
        let project = self.state.home_project(server).map(|project| project.id);
        let folders = RemoteFolders::through(client, name, project, &home);
        let paths = self.project_paths(server);
        let targets = match purpose {
            Purpose::AddProject => Registry::default(),
            Purpose::NewTab => targets::registry(self),
        };
        let picker = cx.new(|cx| {
            ProjectPicker::remote(
                purpose,
                folders,
                paths,
                self.theme.clone(),
                self.metrics,
                cx,
            )
        });
        picker.update(cx, |picker, _| picker.targets = targets);
        self.show_project_picker(server, picker, cx);
    }

    fn retry_remote_folders(
        &mut self,
        server: ServerId,
        picker: &Entity<ProjectPicker>,
        cx: &mut Context<Self>,
    ) {
        let project = self.state.home_project(server).map(|project| project.id);
        let client = self.extensions.client(server);
        if client.is_none() {
            self.extension_client(server, cx);
        }
        picker.update(cx, |picker, cx| {
            if let (Some(client), Some(folders)) = (client, &picker.remote) {
                picker.remote = Some(RemoteFolders::through(
                    client,
                    folders.name.clone(),
                    project,
                    &folders.home,
                ));
            }
            let input = picker.session.input.clone();
            picker.session.set_input(input);
            picker.reload(cx);
        });
    }

    fn project_paths(&self, server: ServerId) -> Vec<String> {
        self.state
            .projects()
            .iter()
            .filter(|project| project.server_id == server && self.project_shown(project))
            .map(|project| path_service::from_native(&project.directory.to_string_lossy()))
            .collect()
    }

    pub(crate) fn show_project_picker(
        &mut self,
        server: ServerId,
        picker: Entity<ProjectPicker>,
        cx: &mut Context<Self>,
    ) {
        picker.update(cx, |picker, cx| {
            picker.set_shortcuts(&self.settings.keymap);
            picker.reload(cx);
        });
        self.focus_owner.request(&picker.focus_handle(cx));
        let events = cx.subscribe(&picker, move |model, picker, event, cx| match event {
            PickerEvent::ConfirmTarget { target, secondary } => {
                model.confirm_project_target(&picker, *target, *secondary, cx);
            }
            PickerEvent::Confirm {
                path,
                create_if_missing,
                home_terminal,
            } if !server.is_local() => {
                model.confirm_remote_project_path(
                    server,
                    picker,
                    path,
                    *create_if_missing,
                    *home_terminal,
                    cx,
                );
            }
            PickerEvent::Confirm {
                path,
                home_terminal: true,
                ..
            } => {
                model.open_terminal_at(
                    ServerId::local(),
                    Path::new(&path_service::to_native(&path_service::standardize(path))),
                    cx,
                );
            }
            PickerEvent::Confirm {
                path,
                create_if_missing,
                ..
            } => {
                model.confirm_project_path(path, *create_if_missing, cx);
            }
            PickerEvent::ChooseFolder { directory } => {
                model.choose_project_folder(PathBuf::from(path_service::to_native(directory)), cx);
            }
            PickerEvent::Retry => model.retry_remote_folders(server, &picker, cx),
            PickerEvent::Dismiss => model.dismiss_overlay(cx),
        });
        self.open_overlay(
            Overlay::Projects {
                picker,
                _events: events,
            },
            cx,
        );
        cx.notify();
    }

    fn confirm_project_target(
        &mut self,
        picker: &Entity<ProjectPicker>,
        target: Target,
        secondary: bool,
        cx: &mut Context<Self>,
    ) {
        if self.dialogs.is_open() {
            return;
        }
        match target {
            Target::Project(id) => self.open_tab_in_project(id, cx),
            Target::Server(server) => {
                let purpose = picker.read(cx).purpose();
                self.dismiss_overlay(cx);
                if secondary {
                    self.new_home_tab(server, cx);
                } else {
                    self.open_remote_folders(server, purpose, cx);
                }
            }
        }
    }

    fn open_tab_in_project(&mut self, id: muxy_app_core::ProjectId, cx: &mut Context<Self>) {
        self.open_project_tab(id, true, cx);
    }

    fn open_project_tab(
        &mut self,
        id: muxy_app_core::ProjectId,
        inherit_directory: bool,
        cx: &mut Context<Self>,
    ) {
        self.refresh_project_statuses(cx);
        if self
            .state
            .project(id)
            .is_none_or(|project| project.status() == ProjectStatus::Missing)
        {
            self.project_picker_error(
                tr!("Choose an existing folder for the terminal.").to_string(),
                cx,
            );
            return;
        }
        self.join_active_workspace(id, cx);
        if inherit_directory {
            self.new_tab_in(id, cx);
        } else {
            self.open_new_tab(id, None, cx);
        }
        self.dismiss_overlay(cx);
    }

    fn confirm_remote_project_path(
        &mut self,
        server: ServerId,
        picker: Entity<ProjectPicker>,
        path: &str,
        allow_create: bool,
        home_terminal: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(folders) = picker.read(cx).remote.clone() else {
            return;
        };
        let generation = picker.read(cx).generation;
        let path = path.to_owned();
        let checked_path = path.clone();
        let checking = folders.clone();
        let job = self.extensions.reserve_job();
        picker.read(cx).picker.clone().update(cx, |picker, cx| {
            picker.set_status(PickerStatus::Loading(tr!("Checking folder…")), cx);
        });
        let model = cx.weak_entity();
        let checked_picker = picker.clone();
        let created_path = path.clone();
        self.ask_dialog(
            self.window,
            async move |parent, cx| {
                let picker = checked_picker;
                let path = created_path;
                let mut result = cx
                    .background_executor()
                    .spawn(async move { checking.check(&checked_path, job).map(Some) })
                    .await;
                let current = |cx: &runtime::AsyncApp| {
                    model
                        .read_with(cx, |model, cx| {
                            current_picker(model, &picker, generation, cx)
                        })
                        .unwrap_or(false)
                };
                if current(cx)
                    && allow_create
                    && !home_terminal
                    && result == Ok(Some(TypedPathState::Missing))
                {
                    let message = tr!(
                        "Muxy will create \"%@\" on %@ and add it as a project.",
                        &path,
                        &folders.name
                    )
                    .to_string();
                    result = match create_prompt(parent, message, cx).await {
                        Ok(true) if current(cx) => {
                            let creating_path = path.clone();
                            cx.background_executor()
                                .spawn(async move {
                                    folders
                                        .create(&creating_path, job)
                                        .map(|()| Some(TypedPathState::Directory))
                                })
                                .await
                        }
                        Ok(_) => Ok(None),
                        Err(error) => Err(error),
                    };
                }
                result
            },
            move |model, result, cx| {
                if !current_picker(model, &picker, generation, cx) {
                    return;
                }
                match result {
                    Ok(Some(TypedPathState::Directory)) if home_terminal => {
                        model.open_terminal_at(
                            server,
                            Path::new(&path_service::standardize(&path)),
                            cx,
                        );
                    }
                    Ok(Some(TypedPathState::Directory)) => {
                        model.open_remote_project_path(server, &path, cx);
                    }
                    Ok(Some(TypedPathState::Missing | TypedPathState::NotDirectory))
                        if home_terminal =>
                    {
                        model.project_picker_error(
                            tr!("Choose an existing folder for the terminal.").to_string(),
                            cx,
                        );
                    }
                    Ok(Some(TypedPathState::Missing)) => model.project_picker_error(
                        tr!("Choose an existing folder, or use Create & Add Project.").to_string(),
                        cx,
                    ),
                    Ok(Some(TypedPathState::NotDirectory)) => model.project_picker_error(
                        tr!("This path is a file. Choose a folder for the project.").to_string(),
                        cx,
                    ),
                    Ok(None) => picker.update(cx, |picker, cx| picker.sync_picker(cx)),
                    Err(error) => model.project_picker_error(error, cx),
                }
            },
            cx,
        );
    }

    fn open_remote_project_path(&mut self, server: ServerId, path: &str, cx: &mut Context<Self>) {
        let path = path_service::standardize(path);
        if let Some(id) = self.project_at(server, &path) {
            self.open_tab_in_project(id, cx);
        } else if self
            .add_project_on(server, PathBuf::from(path), true, cx)
            .is_some()
        {
            self.dismiss_overlay(cx);
        } else if let Some(error) = self.error.clone() {
            self.project_picker_error(error, cx);
        }
    }

    fn open_terminal_at(&mut self, server: ServerId, path: &Path, cx: &mut Context<Self>) {
        if self.dialogs.is_open() {
            return;
        }
        if let Some(id) = self.project_at(server, &path.to_string_lossy()) {
            self.open_tab_in_project(id, cx);
            return;
        }
        if server.is_local() && !path.is_dir() {
            self.project_picker_error(
                tr!("Choose an existing folder for the terminal.").to_string(),
                cx,
            );
            return;
        }
        if self.new_home_tab_at(server, path, cx) {
            self.dismiss_overlay(cx);
        } else if let Some(error) = self.error.clone() {
            self.project_picker_error(error, cx);
        }
    }

    fn confirm_project_path(
        &mut self,
        path: &str,
        create_if_missing: bool,
        cx: &mut Context<Self>,
    ) {
        let path = PathBuf::from(path_service::to_native(&path_service::standardize(path)));
        if !path.exists() && create_if_missing {
            let message = tr!(
                "Muxy will create \"%@\" and add it as a project.",
                path.display().to_string()
            )
            .to_string();
            let created_path = path.clone();
            self.ask_dialog(
                self.window,
                async move |parent, cx| {
                    if !create_prompt(parent, message, cx).await? {
                        return Ok(None);
                    }
                    let created = cx
                        .background_executor()
                        .spawn(async move { std::fs::create_dir_all(created_path) })
                        .await;
                    Ok(Some(created))
                },
                move |model, response: Result<_, String>, cx| match response {
                    Ok(Some(Ok(()))) => model.open_project_path(path, true, cx),
                    Ok(Some(Err(error))) => model.project_picker_error(
                        tr!("Could not create folder: %@", error.to_string()).to_string(),
                        cx,
                    ),
                    Ok(None) => {}
                    Err(error) => model.project_picker_error(error, cx),
                },
                cx,
            );
        } else {
            self.open_project_path(path, true, cx);
        }
    }

    fn choose_project_folder(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if self.dialogs.is_open() {
            return;
        }
        self.dismiss_overlay(cx);
        self.ask_dialog(
            self.window,
            async move |_, cx| folder_prompt(directory, cx).await,
            |model, response, cx| match response {
                Ok(Some(path)) => model.open_project_path(path, true, cx),
                Ok(None) => {}
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
    }

    pub(crate) fn open_urls_from(
        opened: async_channel::Receiver<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        each(cx, opened, move |model, urls, cx| {
            model.raise_window(cx);
            if let Some(link) = urls.iter().rev().find_map(|url| SessionLink::parse(url)) {
                model.open_session_link(link, cx);
            }
            if let Some(link) = urls.iter().rev().find_map(|url| ExtensionLink::parse(url)) {
                model.open_extension_link(link.name, cx);
            }
            let folders = urls.iter().filter_map(|url| folder_from_url(url));
            model.queue_folders(folders.map(PendingFolder::tab), cx);
        })
        .detach();
    }

    pub(crate) fn open_services_from(
        requests: async_channel::Receiver<muxy_ui::services::Request>,
        cx: &mut Context<Self>,
    ) {
        each(cx, requests, |_, request, cx| {
            cx.activate(true);
            let folders = cx
                .background_executor()
                .spawn(async move { check_folders(request) });
            cx.spawn(async move |model, cx| {
                let folders = folders.await;
                let _ = model.update(cx, |model, cx| {
                    if folders
                        .iter()
                        .any(|folder| !folder.own_window || folder.unreadable.is_some())
                    {
                        model.raise_main_window(cx);
                    }
                    model.queue_folders(folders, cx);
                });
            })
            .detach();
        })
        .detach();
    }

    fn queue_folders(
        &mut self,
        folders: impl IntoIterator<Item = PendingFolder>,
        cx: &mut Context<Self>,
    ) {
        self.pending_folders.extend(folders);
        if self.can_open_local_folders() {
            self.resume_folders(ServerId::local(), cx);
        }
    }

    pub(crate) fn resume_folders(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if server.is_local() {
            for folder in std::mem::take(&mut self.pending_folders) {
                if let Some(error) = folder.unreadable {
                    let path = folder.path.display().to_string();
                    let message = tr!("Could not open %@: %@", path, error).to_string();
                    self.fail_detail(message, "", cx);
                } else if folder.own_window {
                    self.open_folder_in_window(folder.path, cx);
                } else {
                    self.open_folder(folder.path, cx);
                }
            }
        }
    }

    fn open_folder_in_window(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let tabs = |model: &Self| {
            let projects = model.state.projects().iter();
            projects
                .flat_map(|project| project.tabs.iter().map(|tab| tab.id))
                .collect::<Vec<_>>()
        };
        let before = tabs(self);
        self.open_folder(folder, cx);
        let opened = tabs(self).into_iter().find(|tab| !before.contains(tab));
        if let Some(tab) = opened {
            let bounds = self.cascaded_window_bounds(cx);
            self.move_tab_to_window(tab, None, bounds, cx);
        }
        if !opened
            .and_then(|tab| self.tab(tab))
            .is_some_and(muxy_app_core::Tab::detached)
        {
            self.raise_main_window(cx);
        }
    }

    fn open_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let canonical = muxy_core::files::canonicalize(&folder).ok();
        let existing = self
            .state
            .projects()
            .iter()
            .find(|project| {
                project.server_id.is_local()
                    && canonical.is_some()
                    && muxy_core::files::canonicalize(&project.directory).ok() == canonical
            })
            .map(|project| project.id);
        match existing {
            Some(id) => self.open_project_tab(id, false, cx),
            None => self.open_project_path(folder, true, cx),
        }
    }

    fn open_project_path(&mut self, path: PathBuf, initial_terminal: bool, cx: &mut Context<Self>) {
        if !path.is_dir() {
            let message = tr!("Choose an existing folder, or use Create & Add Project.");
            self.project_picker_error(message.to_string(), cx);
            return;
        }
        let existing = self.project_at(ServerId::local(), &path.to_string_lossy());
        if let Some(id) = existing.filter(|_| initial_terminal) {
            self.open_tab_in_project(id, cx);
        } else if let Some(id) = existing {
            self.show_project(id, cx);
        } else if self
            .add_project_on(ServerId::local(), path, initial_terminal, cx)
            .is_some()
        {
            self.dismiss_overlay(cx);
        } else if let Some(error) = self.error.clone() {
            self.project_picker_error(error, cx);
        }
    }

    fn project_at(&self, server: ServerId, path: &str) -> Option<muxy_app_core::ProjectId> {
        let key = |path: &str| {
            let path = path_service::standardize(&path_service::from_native(path));
            if cfg!(windows) && server == ServerId::local() {
                path.to_lowercase()
            } else {
                path
            }
        };
        let projects = || {
            self.state
                .projects()
                .iter()
                .filter(move |project| project.server_id == server)
        };
        let wanted = key(path);
        if let Some(project) =
            projects().find(|project| key(&project.directory.to_string_lossy()) == wanted)
        {
            return Some(project.id);
        }
        if !server.is_local() {
            return None;
        }
        let canonical = muxy_core::files::canonicalize(Path::new(path)).ok()?;
        projects()
            .find(|project| {
                muxy_core::files::canonicalize(&project.directory)
                    .ok()
                    .as_ref()
                    == Some(&canonical)
            })
            .map(|project| project.id)
    }

    fn show_project(&mut self, id: muxy_app_core::ProjectId, cx: &mut Context<Self>) {
        self.refresh_project_statuses(cx);
        self.join_active_workspace(id, cx);
        self.select_project(id, cx);
        self.dismiss_overlay(cx);
    }

    fn project_picker_error(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(Overlay::Projects { picker, .. }) = &self.overlay {
            picker.update(cx, |picker, cx| {
                picker.picker.update(cx, |picker, cx| {
                    picker.set_status(PickerStatus::Error(error.into()), cx);
                });
            });
        } else {
            self.fail(error, cx);
        }
    }
}

pub(super) fn confirmation_shortcut(keymap: &Keymap, id: ShortcutId) -> Option<String> {
    let keys = keymap.keys(id.name(), Some(muxy_ui::picker::KEY_CONTEXT));
    let preferred = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-shift-enter"
    };
    keys.iter()
        .find(|key| key.as_str() == preferred)
        .or_else(|| keys.first())
        .map(|key| super::command_palette::chord_label(key))
}

fn current_picker(
    model: &AppModel,
    picker: &Entity<ProjectPicker>,
    generation: usize,
    cx: &App,
) -> bool {
    matches!(&model.overlay, Some(Overlay::Projects { picker: current, .. }) if current == picker)
        && picker.read(cx).generation == generation
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct PendingFolder {
    pub(crate) path: PathBuf,
    own_window: bool,
    unreadable: Option<String>,
}

impl PendingFolder {
    fn tab(path: PathBuf) -> Self {
        Self {
            path,
            own_window: false,
            unreadable: None,
        }
    }
}

fn check_folders(request: muxy_ui::services::Request) -> Vec<PendingFolder> {
    let own_window = request.own_window;
    request
        .folders
        .into_iter()
        .map(|folder| PendingFolder {
            unreadable: std::fs::read_dir(&folder)
                .err()
                .map(|error| error.to_string()),
            path: folder.components().collect(),
            own_window,
        })
        .collect()
}

fn folder_from_url(url: &str) -> Option<PathBuf> {
    let url = reqwest::Url::parse(url).ok()?;
    if url.scheme() != "file" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.to_file_path().ok()?;
    path.is_dir().then(|| path.components().collect())
}

async fn create_prompt(
    parent: &muxy_ui::dialog::Parent,
    message: String,
    cx: &mut runtime::AsyncApp,
) -> Result<bool, String> {
    let question = muxy_ui::dialog::Question::Confirm {
        title: &tr!("Create Project Folder?"),
        message: &message,
        confirm: &tr!("Create & Add"),
        checkbox: None,
        role: muxy_ui::dialog::ConfirmRole::Normal,
    };
    let answer = muxy_ui::dialog::ask(parent, question, cx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(answer.is_some())
}

#[cfg(not(test))]
async fn folder_prompt(
    directory: PathBuf,
    cx: &mut runtime::AsyncApp,
) -> Result<Option<PathBuf>, String> {
    let (sender, receiver) = async_channel::bounded(1);
    let _dialog = cx
        .update(|cx| {
            muxy_ui::dialog::choose_folder(
                cx,
                &tr!("Select a project folder"),
                &directory,
                move |path| {
                    let _ = sender.try_send(path);
                },
            )
        })
        .map_err(|error| error.to_string())?;
    match receiver.recv().await {
        Ok(answer) => answer.map_err(|error| error.to_string()),
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static CHOSEN_FOLDER: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
    pub(crate) static ASKED_FOLDER: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
async fn folder_prompt(
    directory: PathBuf,
    _: &mut runtime::AsyncApp,
) -> Result<Option<PathBuf>, String> {
    ASKED_FOLDER.set(Some(directory));
    std::future::ready(Ok(CHOSEN_FOLDER.take())).await
}

fn placeholder(purpose: Purpose, remote: Option<&str>, computer: Option<&str>) -> String {
    match (remote, computer, purpose) {
        (Some(remote), ..) => tr!("Enter a path on %@…", remote),
        (None, Some(computer), Purpose::AddProject) => {
            tr!("Search folders on %@ or enter a path…", computer)
        }
        (None, Some(computer), Purpose::NewTab) => {
            tr!("Search projects, or folders on %@…", computer)
        }
        (None, None, Purpose::AddProject) => tr!("Search folders or enter a path…"),
        (None, None, Purpose::NewTab) => tr!("Search projects, folders or enter a path…"),
    }
    .to_string()
}

pub(crate) fn display_path(path: &Path) -> String {
    match muxy_core::paths::home_dir() {
        Ok(home) => muxy_core::paths::shorten_home(path, &home)
            .to_string_lossy()
            .into_owned(),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_names_the_computer_whose_folders_it_searches() {
        assert_eq!(
            placeholder(Purpose::NewTab, Some("devbox"), Some("This Mac")),
            "Enter a path on devbox…"
        );
        assert_eq!(
            placeholder(Purpose::NewTab, None, Some("This Mac")),
            "Search projects, or folders on This Mac…"
        );
        assert_eq!(
            placeholder(Purpose::AddProject, None, Some("This Computer")),
            "Search folders on This Computer or enter a path…"
        );
        assert_eq!(
            placeholder(Purpose::AddProject, None, None),
            "Search folders or enter a path…"
        );
    }

    #[test]
    fn confirmation_shortcut_hints_follow_active_aliases_and_overrides() {
        let keymap = Keymap::default();
        let secondary = ShortcutId::PopoverSecondaryConfirm;
        let preferred = if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-shift-enter"
        };
        let displayed = |key| {
            Some(
                runtime::Keystroke::parse_with_os(key, crate::OS)
                    .expect("keystroke")
                    .display(crate::OS)
                    .to_string(),
            )
        };
        assert_eq!(
            confirmation_shortcut(&keymap, secondary),
            displayed(preferred)
        );
        let remapped = keymap
            .with_binding(
                secondary.name(),
                Some("ctrl-alt-enter".parse().expect("chord")),
            )
            .expect("remapped secondary confirmation");
        assert_eq!(
            confirmation_shortcut(&remapped, secondary),
            displayed("ctrl-alt-enter")
        );
        let claimed = keymap
            .with_binding(
                ShortcutId::PopoverConfirm.name(),
                Some(preferred.parse().expect("chord")),
            )
            .expect("reassigned alias");
        assert_eq!(
            confirmation_shortcut(&claimed, secondary),
            displayed("alt-enter")
        );
        assert_eq!(
            confirmation_shortcut(&claimed, ShortcutId::PopoverConfirm),
            displayed(preferred)
        );
    }
}
