use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use muxy_core::{l10n::translate, shortcuts::ShortcutSettings};
use muxy_desktop_core::{
    opener::browse_label,
    picker::{
        path_service::{self, DirectoryItem, TypedPathState},
        remote::RemoteFolders,
        search::Snapshot,
        session::{InputMode, LoadState, Session},
    },
};
use muxy_ui_next::{
    Button, ButtonKind, ContentState, PickerTab, Size, State, Text, theme::Metrics,
};
use rune::{El, row};

use super::{
    CommandPalette, Desktop, Effect, Effects, Icon, Id, Kit, Msg, Page, PickerEvent, PickerRow,
    ProjectCmd, ProjectId, ProjectStatus, S, ServerId, TabCmd, Win, dispatch, tr,
};
use crate::state::{Epoch, RemoteIntent, projects::Prompt, timers::TimerKey};

const ACTIONS: [Id; 2] = [Id::PopoverConfirm, Id::PopoverSecondaryConfirm];
type Token = Arc<AtomicBool>;
type Listing = Result<Vec<DirectoryItem>, String>;

pub(crate) enum FolderReply {
    Connected(Result<RemoteFolders, String>),
    Results(Snapshot),
    Listed(Listing),
    Checked(PathBuf, bool, Result<TypedPathState, String>),
}

pub(super) struct Folders {
    tab: bool,
    epoch: Epoch,
    session: Session,
    remote: Option<RemoteFolders>,
    cache: VecDeque<(String, Vec<DirectoryItem>)>,
    token: Token,
    error: Option<String>,
}

impl Drop for Folders {
    fn drop(&mut self) {
        self.token.store(true, Ordering::Relaxed);
    }
}

impl Folders {
    fn renew(&mut self) -> Token {
        self.token.store(true, Ordering::Relaxed);
        self.token = Token::default();
        self.token.clone()
    }
    fn directory(&self) -> String {
        match self.session.input_mode() {
            InputMode::FolderSearch => self.session.search_root_path.clone(),
            InputMode::Path => self.session.path_state().directory_path,
        }
    }

    fn rows(&self, s: &S) -> Vec<PickerRow> {
        let mut rows = Vec::new();
        let session = &self.session;
        let query = session.search_query();
        if self.tab
            && (session.input_mode() == InputMode::FolderSearch
                || !query.is_empty() && !query.starts_with('~') && !query.contains('/'))
        {
            for server in s.known_servers() {
                let badge = if let Some(entry) = s.settings.server(server) {
                    let mut r = PickerRow::new(format!("server-{server}"), &entry.name);
                    entry.destination().clone_into(&mut r.keywords);
                    r.detail = Some(String::new());
                    r.badge = tr!("Server").into_owned();
                    rows.push(r);
                    entry.name.clone()
                } else {
                    tr!("Local Server").into_owned()
                };
                rows.extend(s.parents(server).into_iter().map(|p| {
                    let mut r = PickerRow::new(p.id.to_string(), &p.name);
                    r.keywords = p.directory.to_string_lossy().into_owned();
                    r.disabled = p.status() == ProjectStatus::Missing;
                    r.detail = Some(String::new());
                    r.badge.clone_from(&badge);
                    r
                }));
            }
        }
        let mut path = |i: usize, title: String, detail: Option<String>, icon| {
            let mut r = PickerRow::new(format!("path-{i}"), title);
            r.detail = detail;
            r.icon = Some(icon);
            r.filter = Some(super::PickerFilter::External);
            rows.push(r);
        };
        for (i, item) in session.rows.iter().enumerate() {
            if item.is_parent() {
                path(
                    i,
                    tr!("Parent Directory").into_owned(),
                    None,
                    Icon::ChevronLeft,
                );
            } else {
                path(i, item.name().to_owned(), None, Icon::Folder);
            }
        }
        for (i, item) in session.search_results.iter().enumerate() {
            path(
                i,
                item.name.clone(),
                Some(item.display_path.clone()),
                Icon::Folder,
            );
        }
        let hint = match session.load_state {
            LoadState::Loading {
                shows_message: true,
            } => Some(tr!("Loading folders…").into_owned()),
            LoadState::Failed => Some(
                self.error
                    .clone()
                    .unwrap_or_else(|| tr!("Could not read this folder").into_owned()),
            ),
            _ if !session.rows.is_empty() && session.shows_unavailable_state() => Some(
                if session.path_state().leaf_filter.is_empty() {
                    tr!("Folder is empty")
                } else {
                    tr!("No matching folders")
                }
                .into_owned(),
            ),
            _ => None,
        };
        if let Some(hint) = hint {
            let mut r = PickerRow::new("notice", hint);
            r.filter = Some(super::PickerFilter::External);
            r.disabled = true;
            rows.push(r);
        }
        rows
    }
}

impl CommandPalette {
    pub(in crate::state) fn browse_root(&self) -> Option<PathBuf> {
        let f = self.folder.as_ref()?;
        (!f.tab && f.epoch.server.is_local())
            .then(|| path_service::to_native(&f.directory()).into())
    }

    pub(super) fn folder_footer(&self, k: &Kit, s: &S, win: Win) -> El {
        let Some(f) = &self.folder else { return row() };
        let session = &f.session;
        let target = self.picker.active().filter(|r| r.filter.is_none());
        let add = translate(session.top_right_action_title());
        let titles = match target {
            Some(r) if r.id.starts_with("server-") => {
                vec![tr!("Browse Folders…"), tr!("Terminal in Home")]
            }
            Some(_) => vec![tr!("New Tab")],
            None if !f.tab => vec![add],
            None if session.is_existing_project() => vec![tr!("New Tab")],
            None => vec![tr!("Terminal in Home"), add],
        };
        let m = k.ext::<Metrics>();
        let mut footer = row()
            .w_full()
            .justify_end()
            .gap(k.ext::<Metrics>().space_4());
        for (i, title) in titles.into_iter().enumerate() {
            let keys = s.settings.keymap.keys(ACTIONS[i].name(), Some("Picker"));
            let preferred = if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-shift-enter"
            };
            let hint = keys
                .iter()
                .find(|k| k.as_str() == preferred)
                .or_else(|| keys.first());
            let hint = hint.map(|key| {
                Text::Caption
                    .truncated(k, key.as_str())
                    .font(m.caption())
                    .color(k.c.text_muted)
            });
            let event = [PickerEvent::Confirm, PickerEvent::SecondaryConfirm][i];
            let disabled = self.picker.status.is_some()
                || target.is_none() && session.confirmation_path().is_none();
            footer.push_child(
                Button::new(ButtonKind::Secondary, title)
                    .state(if disabled {
                        State::Disabled
                    } else {
                        State::Rest
                    })
                    .size(Size::Compact)
                    .build(k)
                    .px(m.space_6())
                    .gap(m.space_4())
                    .children(hint)
                    .key(ACTIONS[i].name())
                    .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(d, Msg::Palette(win, Some(event)), tx);
                    }),
            );
        }
        if self.browse_root().is_some() {
            footer.push_child(
                Button::new(ButtonKind::Secondary, browse_label())
                    .size(Size::Compact)
                    .build(k)
                    .px(m.space_6())
                    .key("browse-folders")
                    .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(d, Msg::Project(win, ProjectCmd::PickFolder), tx);
                    }),
            );
        }
        footer
    }
}

impl S {
    pub(super) fn folder_rows(&self, win: Win) -> Vec<PickerRow> {
        self.windows[&win]
            .palette
            .folder
            .as_ref()
            .map(|f| f.rows(self))
            .unwrap_or_default()
    }

    pub(in crate::state) fn open_folders(
        &mut self,
        win: Win,
        id: ServerId,
        tab: bool,
        out: &mut Effects,
    ) {
        let toggle = self
            .windows
            .get(&win)
            .and_then(|ui| ui.palette.folder.as_ref())
            .is_some_and(|f| f.tab == tab);
        self.preview_theme(win, None, out);
        self.windows.entry(win).or_default().palette = CommandPalette::default();
        out.push(Effect::RedrawShared);
        if !id.is_local() || !matches!(self.pending_remote, Some(RemoteIntent::HomeTab(_))) {
            self.pending_remote = None;
        }
        if toggle {
            crate::state::sync_pane_focus(self, &super::Changed::Focus, out);
            return;
        }
        let Some(server) = self.servers.get(&id) else {
            return;
        };
        let epoch = server.epoch(id);
        let home = self.state.server_home_directory(id);
        let paths = self
            .state
            .projects()
            .iter()
            .filter(|p| p.server_id == id && self.state.is_listed(p))
            .map(|p| path_service::from_native(&p.directory.to_string_lossy()))
            .collect();
        let token = Token::default();
        let (session, title) = if id.is_local() {
            let root = self
                .settings
                .projects
                .search_root
                .clone()
                .or(home)
                .unwrap_or_else(|| PathBuf::from("/"));
            let name = tr!("Local Server");
            let title = match (tab, self.settings.servers.is_empty()) {
                (true, true) => tr!("Search projects, folders or enter a path…"),
                (false, true) => tr!("Search folders or enter a path…"),
                (true, false) => tr!("Search projects, or folders on %@…", &name),
                (false, false) => tr!("Search folders on %@ or enter a path…", &name),
            };
            (Session::new(&root.to_string_lossy(), paths), title)
        } else {
            let Some(entry) = self.settings.server(id) else {
                return;
            };
            let Some(home) = home.filter(|_| server.ready()) else {
                self.pending_remote = Some(if tab {
                    RemoteIntent::NewTab(id)
                } else {
                    RemoteIntent::AddProject(id)
                });
                self.server_command(super::ServerCmd::Connect(id), out);
                return;
            };
            let home = home.display().to_string();
            let project = self.state.home_project(id).map(|p| p.id);
            let session = Session::remote(&home, paths);
            let name = entry.name.clone();
            let key = token.clone();
            out.push(Effect::Files(
                epoch,
                Box::new(move |client| {
                    let reply = FolderReply::Connected(
                        client.map(|c| RemoteFolders::through(c, name, project, &home)),
                    );
                    Some(Msg::Folders(win, key, Box::new(reply)))
                }),
            ));
            (session, tr!("Enter a path on %@…", &entry.name))
        };
        let palette = &mut self.windows.entry(win).or_default().palette;
        palette.show(Page::Folders, title.into_owned(), Vec::new());
        palette.picker.tab = PickerTab::Complete;
        palette.picker.confirm_actions = Some(ACTIONS.map(Id::name));
        palette.folder = Some(Box::new(Folders {
            tab,
            session,
            remote: None,
            cache: VecDeque::new(),
            epoch,
            token,
            error: None,
        }));
        out.push(Effect::FocusField("command-palette-query".into()));
        self.reload_folders(win, out);
    }

    fn sync_folders(&mut self, win: Win, out: &mut Effects) {
        let rows = self.folder_rows(win);
        let palette = &mut self.windows.entry(win).or_default().palette;
        let Some(f) = &palette.folder else { return };
        let picker = &mut palette.picker;
        picker.set_rows(rows);
        picker.can_go_back = f.session.input_mode() == InputMode::Path;
        if picker.active().is_some_and(|r| r.filter.is_some())
            && let Some(i) = f.session.highlighted_index
        {
            picker.highlight(&format!("path-{i}"));
        }
        out.push(Effect::RedrawShared);
    }

    fn reload_folders(&mut self, win: Win, out: &mut Effects) {
        let palette = &mut self.windows.entry(win).or_default().palette;
        let Some(f) = &mut palette.folder else { return };
        palette.picker.set_rows(Vec::new());
        if !f.epoch.server.is_local() && f.remote.is_none() {
            palette.picker.status = Some((
                ContentState::Loading,
                tr!("Loading folders…").into_owned(),
                String::new(),
            ));
            return;
        }
        let token = f.renew();
        f.error = None;
        out.push(Effect::Timer(TimerKey::Folders(win), None));
        let session = &mut f.session;
        if session.input_mode() == InputMode::FolderSearch {
            if session.search_query().is_empty() {
                session.apply_search_snapshot(Snapshot::default());
            } else {
                out.push(Effect::Timer(
                    TimerKey::Folders(win),
                    Some(Duration::from_millis(100)),
                ));
            }
        } else {
            let path = session.path_state();
            let dir = path.directory_path.clone();
            if let Some((_, items)) = f.cache.iter().find(|(d, _)| d == &dir) {
                session.apply_directory_snapshot(path.directory_items(items.clone()), false);
            } else {
                let remote = f.remote.clone();
                out.push(Effect::Background(Box::new(move || {
                    let listing = if let Some(remote) = remote {
                        remote.list(&dir)
                    } else {
                        path_service::directory_contents(&dir).map_err(|e| e.to_string())
                    };
                    Msg::Folders(win, token, Box::new(FolderReply::Listed(listing)))
                })));
            }
        }
        out.push(Effect::Timer(
            TimerKey::FolderLoading(win),
            Some(Duration::from_millis(500)),
        ));
        self.sync_folders(win, out);
    }

    pub(in crate::state) fn folder_loading(&mut self, win: Win, out: &mut Effects) {
        if let Some(p) = self.windows.get_mut(&win).map(|ui| &mut ui.palette)
            && p.picker.status.is_none()
            && let Some(f) = &mut p.folder
            && matches!(f.session.load_state, LoadState::Loading { .. })
        {
            f.session.show_loading_message();
            self.sync_folders(win, out);
        }
    }

    pub(in crate::state) fn folder_search(&self, win: Win, out: &mut Effects) {
        let Some(f) = self
            .windows
            .get(&win)
            .and_then(|ui| ui.palette.folder.as_ref())
        else {
            return;
        };
        let session = &f.session;
        let query = session.search_query().to_owned();
        if session.input_mode() != InputMode::FolderSearch || query.is_empty() {
            return;
        }
        let (root, token, mut paths) = (
            session.search_root_path.clone(),
            f.token.clone(),
            session.project_paths.clone(),
        );
        let search = self.folder_search.clone();
        let skipped = self.settings.projects.search_skip.clone();
        out.push(Effect::Background(Box::new(move || {
            search.set_skipped_paths(&skipped);
            paths.retain(|p| Path::new(&path_service::to_native(p)).is_dir());
            for path in &mut paths {
                path.push('/');
            }
            let mut snapshot = search.search(&query, &root, &paths, 50, &token);
            snapshot
                .results
                .retain(|p| Path::new(&path_service::to_native(&p.path)).is_dir());
            Msg::Folders(win, token, Box::new(FolderReply::Results(snapshot)))
        })));
    }

    pub(in crate::state) fn folder_reply(
        &mut self,
        win: Win,
        token: Token,
        reply: FolderReply,
        out: &mut Effects,
    ) {
        let Some(p) = self.windows.get_mut(&win).map(|ui| &mut ui.palette) else {
            return;
        };
        let Some(f) = p.folder.as_mut().filter(|f| Arc::ptr_eq(&f.token, &token)) else {
            return;
        };
        let id = f.epoch.server;
        if !id.is_local()
            && !self
                .servers
                .get(&id)
                .is_some_and(|s| s.ready() && s.epoch(id) == f.epoch)
        {
            p.picker.status = Some((
                ContentState::Error,
                tr!("Disconnected").into_owned(),
                String::new(),
            ));
            out.push(Effect::RedrawShared);
            return;
        }
        let session = &mut f.session;
        match reply {
            FolderReply::Connected(Ok(remote)) => {
                f.remote = Some(remote);
                return self.reload_folders(win, out);
            }
            FolderReply::Connected(Err(e)) | FolderReply::Checked(_, _, Err(e)) => {
                p.picker.status = Some((ContentState::Error, e, String::new()));
                out.push(Effect::RedrawShared);
                return;
            }
            FolderReply::Results(snapshot) => session.apply_search_snapshot(snapshot),
            FolderReply::Listed(result) => {
                let path = session.path_state();
                match result {
                    Ok(items) => {
                        if items.len() <= 50000 {
                            f.cache
                                .push_back((path.directory_path.clone(), items.clone()));
                            while f.cache.len() > 64
                                || f.cache.iter().map(|(_, i)| i.len()).sum::<usize>() > 50000
                            {
                                f.cache.pop_front();
                            }
                        }
                        session.apply_directory_snapshot(path.directory_items(items), false);
                    }
                    Err(e) => {
                        f.error = Some(e);
                        session.apply_directory_snapshot(path.directory_read_failure_items(), true);
                    }
                }
            }
            FolderReply::Checked(path, home, Ok(kind)) => {
                match kind {
                    TypedPathState::Directory => {
                        self.palette_event(win, None, out);
                        if home && self.project_at(id, &path).0.is_none() {
                            self.tab_command(win, TabCmd::Home(id, Some(path)), out);
                        } else {
                            self.open_folder(id, path, true, out);
                        }
                    }
                    TypedPathState::Missing if !home && session.input_mode() == InputMode::Path => {
                        self.ask(win, Prompt::CreatePicked(path, token));
                    }
                    _ => {
                        let error = if home {
                            tr!("Choose an existing folder for the terminal.")
                        } else if kind == TypedPathState::NotDirectory {
                            tr!("This path is a file. Choose a folder for the project.")
                        } else {
                            tr!("Choose an existing folder, or use Create & Add Project.")
                        };
                        p.picker.status =
                            Some((ContentState::Error, error.into_owned(), String::new()));
                    }
                }
                out.push(Effect::RedrawShared);
                return;
            }
        }
        self.sync_folders(win, out);
    }

    pub(in crate::state) fn create_picked(
        &mut self,
        win: Win,
        path: PathBuf,
        token: &Token,
        confirm: bool,
        out: &mut Effects,
    ) {
        if !self
            .windows
            .get(&win)
            .and_then(|ui| ui.palette.folder.as_ref())
            .is_some_and(|f| Arc::ptr_eq(token, &f.token))
        {
            return;
        }
        if confirm {
            self.check_folder(win, path, false, true, out);
        } else {
            self.sync_folders(win, out);
            out.push(Effect::FocusField("command-palette-query".into()));
        }
    }

    fn check_folder(
        &mut self,
        win: Win,
        path: PathBuf,
        home: bool,
        create: bool,
        out: &mut Effects,
    ) {
        static JOB: AtomicU64 = AtomicU64::new(1);
        let p = &mut self.windows.entry(win).or_default().palette;
        let Some(f) = &mut p.folder else { return };
        let id = f.epoch.server;
        if !id.is_local()
            && (f.remote.is_none()
                || !self
                    .servers
                    .get(&id)
                    .is_some_and(|s| s.ready() && s.epoch(id) == f.epoch))
        {
            return self.fail(tr!("Disconnected"), out);
        }
        let token = f.renew();
        let remote = f.remote.clone();
        p.picker.status = Some((
            ContentState::Loading,
            tr!("Checking folder…").into_owned(),
            String::new(),
        ));
        out.push(Effect::RedrawShared);
        out.push(Effect::Background(Box::new(move || {
            use TypedPathState::{Directory, Missing, NotDirectory};
            let kind = if let Some(remote) = remote {
                let job = JOB.fetch_add(1, Ordering::Relaxed);
                let path = path.to_string_lossy();
                if create {
                    remote.create(&path, job).map(|()| Directory)
                } else {
                    remote.check(&path, job)
                }
            } else if create {
                std::fs::create_dir_all(&path)
                    .map(|()| Directory)
                    .map_err(|e| e.to_string())
            } else if path.is_dir() {
                Ok(Directory)
            } else if path.symlink_metadata().is_ok() {
                Ok(NotDirectory)
            } else {
                Ok(Missing)
            };
            Msg::Folders(win, token, Box::new(FolderReply::Checked(path, home, kind)))
        })));
    }

    pub(super) fn folder_event(&mut self, win: Win, event: PickerEvent, out: &mut Effects) {
        use PickerEvent::{Back, Clicked, Complete, Confirm, QueryChanged, SecondaryConfirm};
        let p = &mut self.windows.entry(win).or_default().palette;
        let Some(f) = &mut p.folder else { return };
        let picker = &mut p.picker;
        let session = &mut f.session;
        let row = picker.active();
        let index = row.and_then(|r| r.id.strip_prefix("path-")?.parse::<usize>().ok());
        if let Some(i) = index {
            session.select_row(i);
        }
        match event {
            QueryChanged => session.set_input(picker.query()),
            Back => session.go_back(),
            Complete if index.is_some() => session.complete_highlighted(),
            Clicked if index.is_some() && session.input_mode() == InputMode::Path => {
                let Some(item) = index.and_then(|i| session.rows.get(i)).cloned() else {
                    return;
                };
                session.activate(&item);
            }
            Confirm | SecondaryConfirm | Clicked if picker.status.is_none() => {
                let secondary = event == SecondaryConfirm;
                if let Some(r) = row.filter(|r| r.filter.is_none()) {
                    if let Some(id) = r.id.strip_prefix("server-").and_then(|s| s.parse().ok()) {
                        if self.settings.server(id).is_none() {
                            return;
                        }
                        self.palette_event(win, None, out);
                        if secondary {
                            self.tab_command(win, TabCmd::Home(id, None), out);
                        } else {
                            self.open_folders(win, id, true, out);
                        }
                    } else if let Ok(id) = r.id.parse::<ProjectId>() {
                        self.state.refresh_project_statuses();
                        if self
                            .state
                            .project(id)
                            .is_none_or(|p| p.status() == ProjectStatus::Missing)
                        {
                            return self
                                .fail(tr!("Choose an existing folder for the terminal."), out);
                        }
                        self.palette_event(win, None, out);
                        self.tab_command(win, TabCmd::In(id), out);
                    }
                    return;
                }
                if !f.tab && secondary {
                    return;
                }
                let Some(path) = session.confirmation_path() else {
                    return;
                };
                let home = f.tab && !secondary;
                let path = if f.epoch.server.is_local() {
                    path_service::to_native(&path)
                } else {
                    path
                };
                return self.check_folder(win, path.into(), home, false, out);
            }
            _ => return,
        }
        if event != QueryChanged {
            picker.set_query(session.input.clone());
            out.push(Effect::FocusField("command-palette-query".into()));
        }
        self.reload_folders(win, out);
    }
}
