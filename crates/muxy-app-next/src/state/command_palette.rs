mod files;
pub(super) use files::FileChoice;
mod folders;
pub(super) use folders::FolderReply;
mod switchers;
pub(super) mod themes;

use std::borrow::Cow;

use muxy_app_core::{ProjectId, ProjectStatus, ServerId};
use muxy_core::{capability::Feature, shortcuts::ShortcutId as Id, tr};
use muxy_ui_next::{
    Icon, Kit, OverlayStack, Picker, PickerEvent, PickerFilter, PickerLayout, PickerRow,
    PickerState,
};

use super::{
    Changed, Effect, Effects, Msg, Quitting, S, Win, WindowUi,
    messages::{ProjectCmd, ServerCmd},
    remotes::Action as Remote,
    sidebar::Action,
    tabs::TabCmd,
    window::ServerStatus,
};
use crate::{
    commands::{self, Command, Palette},
    desktop::{Desktop, dispatch},
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    SettingsAgent,
    Sessions(ProjectId),
    Symbols(ProjectId),
    Worktrees(ProjectId),
    Folders,
    Files,
    Commands,
    Projects,
    Workspaces,
    Themes,
    Servers,
    Server(ServerId),
}

impl Page {
    fn for_command(command: Command) -> Option<Self> {
        Some(match command.shortcut? {
            Id::ToggleCommandPalette => Self::Commands,
            Id::SwitchProject => Self::Projects,
            Id::SwitchWorkspace => Self::Workspaces,
            Id::ToggleThemePicker => Self::Themes,
            Id::ShowServers => Self::Servers,
            _ => return None,
        })
    }

    fn rows(self, s: &S, win: Win) -> Vec<PickerRow> {
        match self {
            Self::SettingsAgent => {
                let last = s.settings.ai.providers.get("extensions");
                let mut providers = s.installed_ai.clone();
                providers.sort_by_key(|p| last.is_none_or(|id| id != p.id));
                providers
                    .iter()
                    .map(|p| {
                        let mut row = PickerRow::new(p.id, p.name);
                        row.icon = Some(super::git::provider_icon(p.id));
                        row
                    })
                    .collect()
            }
            Self::Sessions(id) => s.session_rows(id),
            Self::Symbols(id) => {
                let selected = s.state.project(id).and_then(|p| p.icon.as_deref());
                std::iter::once(PickerRow::new("default", tr!("Default")))
                    .chain(muxy_ui_next::symbols::SYMBOLS.iter().map(|symbol| {
                        let mut row = PickerRow::new(
                            format!("sf:{}", symbol.symbol),
                            muxy_core::l10n::translate(symbol.name),
                        );
                        row.keywords = format!("{} {}", symbol.name, symbol.symbol);
                        row.current = selected == Some(row.id.as_str());
                        row
                    }))
                    .collect()
            }
            Self::Worktrees(id) => s.worktree_rows(id),
            Self::Folders => s.folder_rows(win),
            Self::Files => s.file_rows(win),
            Self::Commands => commands(s, win),
            Self::Projects => projects(s),
            Self::Workspaces => {
                let mut all = PickerRow::new("all", tr!("All Projects"));
                all.keywords = "All Projects".into();
                std::iter::once(all)
                    .chain(
                        s.state
                            .workspaces()
                            .iter()
                            .map(|w| PickerRow::new(w.id.to_string(), &w.name)),
                    )
                    .collect()
            }
            Self::Themes => themes::rows(s, win == Win::Quick, s.system_dark.unwrap_or_default()),
            Self::Servers => servers(s),
            Self::Server(id) => server_actions(s, id),
        }
    }

    fn choose(self, s: &S, win: Win, row: &PickerRow) -> Option<Choice> {
        let key = row.id.as_str();
        let msg = match self {
            Self::SettingsAgent => {
                Msg::ChooseSettingsAgent(win, s.installed_ai.iter().find(|p| p.id == key)?.id)
            }
            Self::Folders => return None,
            Self::Files => return Some(Choice::File(row.id.clone())),
            Self::Sessions(project) => s.pick_session(project, key)?,
            Self::Symbols(id) => Msg::Project(
                win,
                ProjectCmd::Edit(
                    id,
                    muxy_protocol::ProjectPatch::Icon((key != "default").then(|| key.into())),
                ),
            ),
            Self::Worktrees(parent) => {
                let id = key.parse().ok()?;
                let p = s.state.project(id)?;
                if (id != parent && p.parent_id != Some(parent))
                    || s.worktree_pending(id, parent).is_some()
                    || p.status() != ProjectStatus::Available
                {
                    return None;
                }
                Msg::Project(Win::Main, ProjectCmd::Select(id))
            }
            Self::Commands => {
                if let Some(msg) = s.extension_key(key) {
                    msg
                } else if let Some(id) = key.strip_prefix("command.") {
                    Msg::CustomCommand(win, id.to_owned())
                } else {
                    let command = commands::all().find(|c| c.id() == key && c.available(s, win))?;
                    if let Some(page) = Self::for_command(command) {
                        return Some(Choice::Push(page));
                    }
                    command.message(win)
                }
            }
            Self::Projects => {
                let id = key.parse().ok()?;
                let project = s.state.project(id)?;
                if project.status() == ProjectStatus::Missing {
                    return None;
                }
                Msg::Project(Win::Main, ProjectCmd::Select(id))
            }
            Self::Workspaces => {
                let id = if key == "all" {
                    None
                } else {
                    Some(s.state.workspace(key.parse().ok()?)?.id)
                };
                Msg::Sidebar(Action::Workspace(id))
            }
            Self::Themes => return Some(Choice::Theme(row.id.clone())),
            Self::Servers => {
                if let Some(id) = key.strip_prefix("remote-").and_then(|v| v.parse().ok()) {
                    s.settings.server(id)?;
                    return Some(Choice::Push(Self::Server(id)));
                }
                match key {
                    "add" => Msg::Remote(Remote::Edit(None)),
                    "manage" => Msg::Remote(Remote::Manage),
                    "pair" => Msg::Remote(Remote::Pair(String::new())),
                    _ => Msg::Preference("clients-copy", String::new()),
                }
            }
            Self::Server(id) => {
                s.settings.server(id)?;
                s.server_items(id).into_iter().find(|r| r.0 == key)?.2
            }
        };
        Some(Choice::Run(Box::new(msg)))
    }
}

enum Choice {
    Push(Page),
    Run(Box<Msg>),
    File(String),
    Theme(String),
}

pub(super) fn commands(s: &S, win: Win) -> Vec<PickerRow> {
    let keys = &s.settings.keymap;
    let builtins = [Palette::Listed, Palette::Placed]
        .into_iter()
        .flat_map(|group| commands::all().filter(move |c| c.palette == group && c.visible(s)));
    let mut rows: Vec<_> = builtins
        .filter_map(|c| {
            let id = c.shortcut?;
            if (id == Id::SwitchWorkspace && s.state.workspaces().is_empty())
                || (id == Id::ShowServers && !s.capabilities.supports(Feature::SshRemotes))
            {
                return None;
            }
            let mut row = PickerRow::new(c.id(), c.title());
            row.keywords = c.keywords.into();
            row.disabled = !c.available(s, win);
            row.shortcut = shortcut(s, win, c, id);
            row.trailing = Page::for_command(c).map(|_| "›".into());
            Some(row)
        })
        .collect();
    if !cfg!(windows) {
        for e in s.extensions.active() {
            for c in &e.manifest.commands {
                if matches!(
                    c.action,
                    muxy_app_core::extensions::Action::OpenPopover { .. }
                ) {
                    continue;
                }
                let mut row = PickerRow::new(format!("extension.{}.{}", e.name, c.id), &c.title);
                row.keywords = format!("{} {}", e.name, c.subtitle.as_deref().unwrap_or_default());
                row.shortcut = s.extension_keys().find(|r| r.0 == row.id).and_then(|r| r.3);
                rows.push(row);
            }
        }
    }
    rows.extend(s.settings.commands.iter().map(|custom| {
        let mut row = PickerRow::new(custom.shortcut_id(), &custom.name);
        row.keywords = format!("custom command terminal {}", custom.command);
        row.shortcut = keys.binding(&row.id).map(ToString::to_string);
        row.disabled = s.custom_command_project().is_none() || custom.validate().is_err();
        row
    }));
    rows
}

fn shortcut(s: &S, win: Win, command: Command, id: Id) -> Option<String> {
    if let Some(key) = s.settings.keymap.chord(id) {
        return Some(key.to_string());
    }
    let pane = s.state.pane(s.active(win)?)?;
    if !matches!(pane.content, muxy_app_core::PaneContent::Terminal { .. }) {
        return None;
    }
    s.terminal_shortcut(id, command.terminal_action().as_ref())
}

fn projects(s: &S) -> Vec<PickerRow> {
    s.state
        .projects()
        .iter()
        .filter_map(|p| {
            let title = p.parent_id.and_then(|id| s.state.project(id)).map_or_else(
                || p.name.clone(),
                |parent| format!("{} / {}", parent.name, p.name),
            );
            let mut row = PickerRow::new(p.id.to_string(), title);
            row.keywords = p.directory.to_string_lossy().into_owned();
            row.disabled = p.status() == ProjectStatus::Missing;
            if !p.server_id.is_local() {
                row.badge.clone_from(&s.settings.server(p.server_id)?.name);
            }
            Some(row)
        })
        .collect()
}

fn servers(s: &S) -> Vec<PickerRow> {
    let mut rows: Vec<_> = [
        ("add", tr!("Add Server…"), "Add Server"),
        ("pair", tr!("Pair with Link…"), "Pair with Link Computer"),
        (
            "copy",
            tr!("Copy My Pair Link"),
            "Copy My Pair Link Pairing Code Computer Phone",
        ),
        (
            "manage",
            tr!("Manage Servers…"),
            "Manage Servers Clients Pairing",
        ),
    ]
    .into_iter()
    .map(|(key, name, keywords)| {
        let mut row = PickerRow::new(key, name);
        row.keywords = keywords.into();
        row
    })
    .collect();
    rows.extend(s.settings.servers.iter().map(|entry| {
        let mut row = PickerRow::new(format!("remote-{}", entry.id), &entry.name);
        row.badge = s.remote_label(entry.id).into_owned();
        row.keywords = format!(
            "{} {}",
            entry.destination(),
            entry.group.as_deref().unwrap_or_default()
        );
        row.trailing = Some("›".into());
        row
    }));
    rows
}

type ServerAction = (&'static str, Cow<'static, str>, Msg);
fn server_actions(s: &S, id: ServerId) -> Vec<PickerRow> {
    s.server_items(id)
        .into_iter()
        .map(|(key, label, _)| PickerRow::new(key, label))
        .collect()
}

impl S {
    pub(crate) fn offline(&self, ids: &[ServerId]) -> bool {
        ids.iter()
            .any(|&id| self.server_status(id) == ServerStatus::Disconnected)
    }
    pub(crate) fn connect_choice(
        &self,
        ids: &[ServerId],
    ) -> (&'static str, Cow<'static, str>, fn(ServerId) -> ServerCmd) {
        if self.offline(ids) {
            ("connect", tr!("Connect"), ServerCmd::Connect)
        } else {
            ("reconnect", tr!("Reconnect"), ServerCmd::Reconnect)
        }
    }
    pub(crate) fn server_items(&self, id: ServerId) -> Vec<ServerAction> {
        use Msg::{Remote as Run, Server};
        use muxy_client::RemoteReason::{Incompatible, NotInstalled};
        let tab = Msg::Tab(Win::Main, TabCmd::Home(id, None));
        let add = Msg::Sidebar(Action::Folder(id));
        let mut rows = vec![
            ("new-tab", tr!("New Tab"), tab),
            ("add-project", tr!("Add Project…"), add),
        ];
        if self.settings.server(id).is_none() {
            return rows;
        }
        let (key, label, cmd) = self.connect_choice(&[id]);
        rows.push((key, label, Server(cmd(id))));
        if self.can_disconnect(id) {
            let msg = Server(ServerCmd::Disconnect(id));
            rows.push(("disconnect", tr!("Disconnect"), msg));
        }
        rows.push(("edit", tr!("Edit…"), Run(Remote::Edit(Some(id)))));
        let offer = Run(Remote::Offer(id));
        if self.server_controls(id).1 {
            rows.push(("update", tr!("Update Muxy…"), offer));
        } else if muxy_desktop_core::remote_servers::released_version().is_some() {
            match self.server_failure(id) {
                Some(NotInstalled) => rows.push(("install", tr!("Install Muxy…"), offer)),
                Some(Incompatible) => rows.push((
                    "copy-command",
                    tr!("Copy Update Command"),
                    Run(Remote::CopyCommand),
                )),
                _ => {}
            }
        }
        rows.push(("remove", tr!("Remove…"), Run(Remote::Forget(vec![id]))));
        rows
    }
}

#[derive(Default)]
pub(super) struct CommandPalette {
    folder: Option<Box<folders::Folders>>,
    file: Option<Box<FileChoice>>,
    preview: Option<String>,
    page: Option<Page>,
    title: String,
    picker: PickerState,
    #[cfg(target_os = "macos")]
    origin: Option<rune::PointerPress>,
    parents: Vec<(Page, String, PickerState)>,
}

impl CommandPalette {
    pub(super) fn is_open(&self) -> bool {
        self.page.is_some()
    }

    fn show(&mut self, page: Page, title: String, rows: Vec<PickerRow>) {
        if let Some(parent) = self.page.replace(page) {
            self.parents.push((
                parent,
                std::mem::take(&mut self.title),
                std::mem::take(&mut self.picker),
            ));
        }
        self.title = title;
        let filter = match page {
            Page::SettingsAgent | Page::Sessions(_) | Page::Worktrees(_) => PickerFilter::Substring,
            _ => PickerFilter::Words,
        };
        self.picker = PickerState::new(filter, rows);
        self.picker.can_go_back = !self.parents.is_empty();
    }
}

impl WindowUi {
    #[cfg(target_os = "macos")]
    pub(crate) fn position_symbols(&mut self, origin: Option<rune::PointerPress>) {
        self.palette.origin = origin;
    }

    pub(crate) fn palette_dialog(
        &self,
        s: &S,
        win: Win,
        k: &Kit,
        stack: &mut OverlayStack<Desktop>,
    ) {
        if !self.palette.is_open() {
            return;
        }
        let name = &self.palette.title;
        let mut picker = Picker {
            key: "command-palette",
            max_rows: Some(10),
            compact_footer: self.palette.folder.is_some(),
            empty: Some(match self.palette.page {
                Some(Page::Sessions(_)) if self.palette.picker.query().is_empty() => {
                    tr!("No other terminals in this project")
                }
                Some(Page::Sessions(_)) => tr!("No matching terminals"),
                Some(Page::Folders) => tr!("No matching folders"),
                Some(Page::Worktrees(_)) => tr!("No matching worktrees"),
                _ => tr!("No matching commands"),
            }),
            name,
            ..Default::default()
        };
        #[cfg(target_os = "macos")]
        if let Some(Page::Symbols(id)) = self.palette.page {
            let m = k.ext::<muxy_ui_next::theme::Metrics>();
            let removable = s.state.project(id).is_some_and(|p| p.icon.is_some());
            let body = picker
                .symbol_grid(
                    k,
                    &self.palette.picker,
                    removable,
                    move |d: &mut Desktop| {
                        &mut d.model.windows.entry(win).or_default().palette.picker
                    },
                    move |d, event, tx| dispatch(d, Msg::Palette(win, Some(event)), tx),
                )
                .key_context("Picker")
                .unset_key_context("TerminalPane")
                .modal_tx(true, move |d, tx| dispatch(d, Msg::Palette(win, None), tx));
            stack.positioned(
                "project-symbol-picker",
                &tr!("Icon"),
                body,
                self.palette.origin,
                [m.symbol_width(), m.symbol_height()],
            );
            return;
        }
        if self.palette.page == Some(Page::Themes) {
            picker.trailing = Some(Box::new(themes::swatches(s.themes.clone(), false)));
        }
        if let Some(file) = &self.palette.file {
            picker.footer = Some(
                rune::row()
                    .w_full()
                    .justify_end()
                    .child(file.footer(k, win)),
            );
        }
        if self.palette.folder.is_some() {
            picker.footer = Some(self.palette.folder_footer(k, s, win));
        }
        self.palette.configure(&mut picker, s, win, k);
        let layout = PickerLayout {
            checkmarks: matches!(
                self.palette.page,
                Some(Page::Sessions(_) | Page::Worktrees(_) | Page::Files)
            ),
            ..Default::default()
        };
        let body = picker.build_with(
            layout,
            None,
            k,
            &self.palette.picker,
            move |d: &mut Desktop| &mut d.model.windows.entry(win).or_default().palette.picker,
            move |d, event, tx| dispatch(d, Msg::Palette(win, Some(event)), tx),
        );
        let pages = commands::all().filter(|c| {
            Page::for_command(*c).is_some()
                || matches!(
                    c.shortcut,
                    Some(
                        Id::ExistingTerminals
                            | Id::SwitchWorktree
                            | Id::AddProject
                            | Id::NewTabInProject
                    )
                )
        });
        let body = commands::keymap::bind_commands(body, win, pages);
        stack.picker_dialog("commands", name, body, move |d, tx| {
            dispatch(d, Msg::Palette(win, None), tx);
        });
    }
}

impl S {
    pub(super) fn palette_command(
        &mut self,
        win: Win,
        command: Command,
        out: &mut Effects,
    ) -> bool {
        let Some(ui) = self.windows.get(&win) else {
            return false;
        };
        if let Some(id @ (Id::AddProject | Id::NewTabInProject)) = command.shortcut {
            if self.quitting != Quitting::Idle || !command.available(self, win) {
                return false;
            }
            let tab = id == Id::NewTabInProject;
            let server = self
                .command_project(win)
                .map(|p| p.server_id)
                .filter(|&id| !tab || self.server_status(id) == ServerStatus::Connected)
                .unwrap_or_else(ServerId::local);
            self.open_folders(win, server, tab, out);
            return true;
        }
        let page = match command.shortcut {
            Some(Id::ExistingTerminals) => self.command_project(win).map(|p| Page::Sessions(p.id)),
            Some(Id::SwitchWorktree) => self.current_parent().map(Page::Worktrees),
            _ => Page::for_command(command),
        };
        let Some(page) = page else {
            return ui.palette.is_open();
        };
        if self.quitting != Quitting::Idle
            || !command.available(self, win)
            || (page == Page::Servers && !self.capabilities.supports(Feature::SshRemotes))
        {
            return false;
        }
        self.show_page(win, page, command.title(), out);
        true
    }

    pub(super) fn settings_agents(&mut self, win: Win, out: &mut Effects) {
        self.host.agent = None;
        self.agent_page(win, out);
    }
    pub(super) fn extension_agents(
        &mut self,
        win: Win,
        task: muxy_desktop_core::extensions::authoring::AgentTask,
        out: &mut Effects,
    ) {
        self.host.agent = Some(task);
        self.agent_page(win, out);
    }
    pub(super) fn agent_page(&mut self, win: Win, out: &mut Effects) {
        use muxy_desktop_core::extensions::authoring::{AgentTask, clone_name};
        let title = match self.host.agent.as_ref() {
            Some(AgentTask::Create) => tr!("Create an extension with…"),
            Some(AgentTask::Edit { name, .. }) => tr!("Edit %@ with…", name),
            Some(AgentTask::Clone { name, .. }) => {
                tr!("Clone %@ as %@ with…", name, clone_name(name))
            }
            Some(AgentTask::Publish { name, .. }) => tr!("Publish %@ with…", name),
            _ => tr!("Change settings with…"),
        };
        self.installed_ai = muxy_desktop_core::ai::Provider::installed();
        self.preferences.flush(out);
        self.windows.entry(win).or_default().palette = CommandPalette::default();
        self.show_page(win, Page::SettingsAgent, title, out);
    }

    pub(super) fn project_choices(&mut self, id: ProjectId, symbols: bool, out: &mut Effects) {
        let page = if symbols {
            Page::Symbols(id)
        } else {
            Page::Sessions(id)
        };
        self.show_page(Win::Main, page, tr!("Search symbols…"), out);
    }

    fn show_page(&mut self, win: Win, page: Page, title: Cow<'_, str>, out: &mut Effects) {
        let current = self.windows.entry(win).or_default().palette.page;
        self.preview_theme(win, None, out);
        let close = current == Some(page)
            || (page == Page::Commands && current.is_some_and(|p| p != Page::Themes));
        if win == Win::Main {
            self.layout(None, out);
        }
        let mut palette = CommandPalette::default();
        if !close {
            let title = match page {
                Page::Commands => tr!("Search commands…"),
                Page::Sessions(id) => {
                    self.session_command(win, super::messages::SessionCmd::Refresh(id), out);
                    tr!("Filter terminals or owners…")
                }
                Page::Worktrees(_) => tr!("Search worktrees…"),
                _ => title,
            };
            palette.show(page, title.into_owned(), page.rows(self, win));
            if let Page::Worktrees(_) = page
                && let Some(id) = self.state.current_project_id()
            {
                palette.picker.highlight(&id.to_string());
            }
            out.push(Effect::FocusField("command-palette-query".into()));
        }
        self.windows.entry(win).or_default().palette = palette;
        out.push(Effect::RedrawShared);
    }

    pub(super) fn refresh_palettes(&mut self) {
        for win in self.windows.keys().copied().collect::<Vec<_>>() {
            if let Some(page) = self.windows[&win].palette.page {
                let rows = page.rows(self, win);
                self.windows
                    .entry(win)
                    .or_default()
                    .palette
                    .picker
                    .set_rows(rows);
            }
        }
    }

    pub(super) fn palette_event(
        &mut self,
        win: Win,
        event: Option<PickerEvent>,
        out: &mut Effects,
    ) {
        let Some(palette) = self.windows.get(&win).map(|ui| &ui.palette) else {
            return;
        };
        let Some(page) = palette.page else { return };
        if page == Page::Folders
            && let Some(event) = event
        {
            return self.folder_event(win, event, out);
        }
        if page == Page::Themes
            && matches!(
                event,
                Some(PickerEvent::Highlighted | PickerEvent::QueryChanged)
            )
        {
            let name = palette.picker.active().map(|r| r.id.clone());
            self.preview_theme(win, name, out);
            return;
        }
        let run = match event {
            None | Some(PickerEvent::Back) => {
                self.preview_theme(win, None, out);
                let palette = &mut self.windows.entry(win).or_default().palette;
                if let Some((parent, title, picker)) = palette.parents.pop() {
                    palette.page = Some(parent);
                    palette.title = title;
                    palette.picker = picker;
                    self.refresh_palettes();
                    out.extend([
                        Effect::FocusField("command-palette-query".into()),
                        Effect::RedrawShared,
                    ]);
                    return;
                }
                if event.is_some() {
                    return;
                }
                None
            }
            Some(PickerEvent::Clicked | PickerEvent::Confirm) => {
                let Some(row) = palette.picker.active() else {
                    return;
                };
                match page.choose(self, win, row) {
                    Some(Choice::Push(next)) => {
                        let title = row.title.clone();
                        let rows = next.rows(self, win);
                        self.windows
                            .entry(win)
                            .or_default()
                            .palette
                            .show(next, title, rows);
                        out.extend([
                            Effect::FocusField("command-palette-query".into()),
                            Effect::RedrawShared,
                        ]);
                        return;
                    }
                    Some(Choice::File(id)) => {
                        let file = self.windows.entry(win).or_default().palette.file.take();
                        self.palette_event(win, None, out);
                        if let Some(file) = file {
                            self.route_file(*file, Some(id), out);
                        }
                        return;
                    }
                    Some(Choice::Theme(theme)) => {
                        self.accept_theme(win, theme, out);
                        return;
                    }
                    Some(Choice::Run(msg)) => Some(msg),
                    None => return,
                }
            }
            _ => return,
        };
        self.windows.entry(win).or_default().palette = CommandPalette::default();
        super::sync_pane_focus(self, &Changed::Focus, out);
        out.push(Effect::RedrawShared);
        out.extend(run.map(Effect::Dispatch));
    }
}
