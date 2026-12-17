use super::{
    Action as A, Cursor, Desktop, El, Icon, MenuTarget, Msg, OverlayStack, ProjectCmd,
    ProjectOrder, ProjectStatus, S, ServerId, ServerStatus, Win, dispatch, tr,
};
use crate::state::remotes::Action as Remote;
use crate::state::{messages::ServerCmd, tabs::TabCmd};
use Msg::Sidebar;
use muxy_app_core::{PROJECT_COLORS, settings::HostFilter};
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_protocol::ProjectPatch;
use muxy_ui_next::{
    Menu,
    MenuEntry::{self, Heading, Item, Separator},
    MenuItem, MenuMark,
    theme::Metrics,
};

pub(super) fn open(d: &mut Desktop, target: MenuTarget, point: Option<rune::PointerPress>) {
    let state = &d.model.state;
    if let MenuTarget::Project(id, child) = target
        && state.project(id).is_none_or(|p| {
            p.status() != ProjectStatus::Available
                && (state.server_requires_project(id) || child && p.parent_id.is_none())
        })
    {
        return;
    }
    d.model.sidebar.target = Some(target);
    d.model.sidebar.menu.open(point);
}

pub(super) fn attach(
    s: &S,
    stack: &mut OverlayStack<Desktop>,
    trigger: El,
    target: MenuTarget,
) -> El {
    let (key, name) = match target {
        MenuTarget::Project(id, child) => (format!("project-{id}-{child}"), tr!("Project")),
        MenuTarget::Extensions => ("sidebar-extensions".into(), tr!("Extensions")),
        MenuTarget::Workspace => ("workspace-filter".into(), tr!("Workspaces")),
        MenuTarget::Servers => ("remote-servers-section".into(), tr!("Servers")),
        MenuTarget::Hosts => ("server-filter".into(), tr!("Servers")),
        MenuTarget::Sort => ("project-sort".into(), tr!("Sort Projects")),
        MenuTarget::Server(id) => (format!("server-{id}"), tr!("Server")),
        MenuTarget::Add(id) => (format!("add-project-{id}"), tr!("Add Project")),
    };
    let trigger = match target {
        MenuTarget::Project(id, child) => {
            crate::view::move_drag::Zone::Project(id, child).watch(trigger)
        }
        _ => trigger,
    };
    let context = matches!(target, MenuTarget::Project(..));
    let trigger = trigger.key(&key).tab_always(true).press_on_return();
    if s.sidebar.target != Some(target) || !s.sidebar.menu.is_open() {
        let trigger =
            trigger.on_secondary_press(move |d: &mut Desktop, p, _| open(d, target, Some(p)));
        return if context {
            trigger
        } else {
            trigger
                .cursor(Cursor::Pointer)
                .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                    let point = match target {
                        MenuTarget::Sort | MenuTarget::Workspace | MenuTarget::Server(_) => {
                            tx.press_point().map(|p| p.window())
                        }
                        _ => None,
                    };
                    open(d, target, point);
                })
        };
    }
    let origin = s.sidebar.menu.origin();
    let mut actions = Actions(s, std::collections::HashMap::new());
    let entries = actions.entries(target);
    let actions = std::rc::Rc::new(std::cell::RefCell::new(actions.1));
    stack.menu_with_minimum(
        Menu {
            key: &key,
            name: &name,
            context: origin.is_some(),
            entries,
        },
        if target == MenuTarget::Servers {
            Metrics::servers_width
        } else {
            Metrics::menu_width
        },
        trigger,
        &s.sidebar.menu,
        |d| &mut d.model.sidebar.menu,
        move |d, key, tx| {
            if let Some(msg) = actions.borrow_mut().remove(key) {
                if matches!(msg, Sidebar(A::Server(_))) {
                    open(d, target, None);
                }
                let edit = matches!(
                    msg,
                    Sidebar(A::Rename(_) | A::RenameWorkspace(_) | A::NewWorkspace(_))
                );
                #[cfg(target_os = "macos")]
                let symbols = matches!(msg, Sidebar(A::Symbols(_)));
                dispatch(d, msg, tx);
                #[cfg(target_os = "macos")]
                if symbols {
                    d.model
                        .windows
                        .entry(Win::Main)
                        .or_default()
                        .position_symbols(origin);
                }
                if edit {
                    d.model
                        .windows
                        .entry(Win::Main)
                        .or_default()
                        .tab_dialog
                        .position_editor(origin);
                }
            }
        },
    )
}

struct Actions<'a>(&'a S, std::collections::HashMap<String, Msg>);

impl Actions<'_> {
    fn row(&mut self, label: impl Into<String>, msg: Msg) -> MenuEntry {
        Item(self.item(label, msg))
    }
    fn item(&mut self, label: impl Into<String>, msg: Msg) -> MenuItem {
        use ProjectCmd::{CopyPath, Remove, RevealPath};
        let s = self.0;
        let current = |id| s.state.current_project_id() == Some(id);
        let shortcut = match &msg {
            Msg::Command(_, cmd) => cmd.shortcut,
            Sidebar(A::Folder(id)) if current_server(s) == *id => Some(Id::AddProject),
            Sidebar(A::Focus(id)) if id.is_none() || *id == s.current_parent() => {
                Some(Id::ToggleProjectFocus)
            }
            Sidebar(A::NewWorkspace(None)) => Some(Id::NewWorkspace),
            Sidebar(A::Sessions(_)) => Some(Id::ExistingTerminals),
            Sidebar(A::Worktrees(id)) if Some(*id) == s.current_parent() => {
                Some(Id::ToggleWorktrees)
            }
            Sidebar(A::Rename(id)) if current(*id) => Some(Id::RenameProject),
            Msg::Layouts(id) if current(*id) => Some(Id::ApplyLayout),
            Msg::Tab(_, TabCmd::In(id)) if current(*id) => Some(Id::NewTab),
            Msg::Project(_, RevealPath(id)) if current(*id) => Some(Id::RevealProject),
            Msg::Project(_, CopyPath(id)) if current(*id) => Some(Id::CopyProjectPath),
            Msg::Project(_, Remove(id)) if current(*id) => Some(Id::RemoveProject),
            _ => None,
        };
        let key = match msg {
            Msg::Tab(_, TabCmd::In(_)) => "new-terminal".into(),
            Sidebar(A::Server(id)) => format!("host-{id}"),
            _ => shortcut.map_or_else(|| self.1.len().to_string(), |id| id.name().to_owned()),
        };
        self.1.insert(key.clone(), msg);
        let mut item = MenuItem::new(key, label);
        item.shortcut = shortcut
            .and_then(|id| s.settings.keymap.chord(id))
            .map(ToString::to_string);
        item
    }

    fn check(&mut self, name: impl Into<String>, action: A, on: bool) -> MenuEntry {
        let mut item = self.item(name, Sidebar(action));
        item.mark = Some(MenuMark::Check(on));
        Item(item)
    }

    fn add(&mut self, s: &S, id: ServerId) -> Vec<MenuEntry> {
        let mut menu = vec![self.row(tr!("Folder…"), Sidebar(A::Folder(id)))];
        let mut removed = MenuItem::new("removed", tr!("Recently Removed"));
        for (i, p) in s.state.removed_projects().iter().enumerate() {
            if p.server_id == id
                && (id.is_local() || s.state.server_identity(id).is_some())
                && !s
                    .state
                    .projects()
                    .iter()
                    .any(|q| q.server_id == id && p.directory == q.directory)
            {
                removed
                    .submenu
                    .push(self.row(&p.name, project(ProjectCmd::Restore(i))));
            }
        }
        if !removed.submenu.is_empty() {
            menu.extend([Separator, Item(removed)]);
        }
        menu
    }

    fn entries(&mut self, target: MenuTarget) -> Vec<MenuEntry> {
        let s = self.0;
        let a = &s.settings.appearance;
        let mut items = Vec::new();
        match target {
            MenuTarget::Extensions => {
                for (id, name) in [
                    (Id::CreateExtension, tr!("Create Extension…").into_owned()),
                    (
                        Id::ManageExtensions,
                        super::updates(s, tr!("Manage Extensions")),
                    ),
                ] {
                    if let Some(cmd) = crate::commands::all().find(|c| c.shortcut == Some(id)) {
                        items.push(self.row(name, cmd.message(Win::Main)));
                    }
                }
            }
            MenuTarget::Servers => {
                items.push(MenuEntry::Header(tr!("Servers").into_owned()));
                if s.settings.servers.is_empty() {
                    items.push(MenuEntry::Hint(tr!("No remote servers yet.").into_owned()));
                }
                let mut last = None;
                let servers = s.known_servers();
                for e in servers.iter().filter_map(|&id| s.settings.server(id)) {
                    let group = e.group.as_deref();
                    if last != group {
                        let name = group.map_or_else(|| tr!("Ungrouped"), Into::into);
                        items.push(Heading(name.into_owned()));
                        last = group;
                    }
                    let name = format!("{} · {}", e.name, s.remote_label(e.id));
                    let mut row = MenuItem::new(e.id.to_string(), name);
                    row.submenu = self.server(e.id);
                    items.push(Item(row));
                }
                items.push(Separator);
                for (name, icon) in [
                    (tr!("Add Server…"), Icon::Plus),
                    (tr!("Pair with Link…"), Icon::Globe),
                    (tr!("Copy My Pair Link"), Icon::Overlap),
                    (tr!("Manage Servers…"), Icon::Settings),
                ] {
                    let mut row = match icon {
                        Icon::Plus => self.item(name, Msg::Remote(Remote::Edit(None))),
                        Icon::Settings => self.item(name, Msg::Remote(Remote::Manage)),
                        _ => self.route(name),
                    };
                    row.icon = Some(icon);
                    items.push(Item(row));
                }
            }
            MenuTarget::Hosts => {
                for (id, name, icon) in [
                    (HostFilter::All, tr!("All Servers"), Icon::Layers),
                    (HostFilter::Online, tr!("Online Servers"), Icon::Activity),
                ] {
                    let mut row = self.item(name, Sidebar(A::Filter(id)));
                    row.mark = Some(MenuMark::TrailingCheck(a.sidebar_hosts == id));
                    row.icon = Some(icon);
                    items.push(Item(row));
                }
                items.push(Separator);
                for id in s.known_servers() {
                    let mut row = self.item(super::server_name(s, id), Sidebar(A::Server(id)));
                    row.mark = Some(MenuMark::Checkbox(s.server_shown(id)));
                    row.icon = Some(Icon::Server);
                    items.push(Item(row));
                }
            }
            MenuTarget::Sort => {
                for (name, order) in [
                    (tr!("Manual Order"), ProjectOrder::Manual),
                    (tr!("Name (A–Z)"), ProjectOrder::Name),
                    (tr!("Name (Z–A)"), ProjectOrder::NameDescending),
                    (tr!("Recently Active"), ProjectOrder::RecentlyActive),
                    (tr!("Date Added"), ProjectOrder::DateAdded),
                ] {
                    items.push(self.check(name, A::Sort(order), a.sidebar_project_order == order));
                }
            }
            MenuTarget::Add(id) => return self.add(s, id),
            MenuTarget::Workspace => return self.workspaces(s),
            MenuTarget::Server(id) => return self.server(id),
            MenuTarget::Project(id, child) => return self.project(s, id, child),
        }
        items
    }

    fn server(&mut self, id: ServerId) -> Vec<MenuEntry> {
        use ServerStatus::{Connected, Connecting, Disconnected};
        use muxy_client::RemoteReason::{Incompatible, NotInstalled};
        let s = self.0;
        let status = s.server_status(id);
        let (active, update) = s.server_controls(id);
        let control = active && status == Connected;
        let local = id.is_local();
        let mut add = self.item(tr!("Add Project…"), Sidebar(A::Folder(id)));
        if !local {
            add.shortcut = None;
        }
        let mut rows = vec![
            self.row(tr!("New Tab"), Msg::Tab(Win::Main, TabCmd::Home(id, None))),
            Item(add),
            Separator,
        ];
        let offline = status == Disconnected;
        if local && matches!(status, Disconnected | Connecting) {
            let mut item = self.item(tr!("Connect"), Msg::Server(ServerCmd::Connect(id)));
            item.disabled = !offline || !active;
            rows.push(Item(item));
            return rows;
        }
        let entry = s.settings.server(id);
        let paired = entry.is_some_and(|e| e.paired.is_some());
        if let Some(entry) = entry {
            let (label, cmd) = if offline {
                (tr!("Connect"), ServerCmd::Connect(id))
            } else {
                (tr!("Reconnect"), ServerCmd::Reconnect(id))
            };
            rows.push(self.row(label, Msg::Server(cmd)));
            if s.can_disconnect(id) {
                rows.push(self.row(tr!("Disconnect"), Msg::Server(ServerCmd::Disconnect(id))));
            }
            rows.push(self.row(tr!("Edit…"), Msg::Remote(Remote::Edit(Some(id)))));
            let mut groups = MenuItem::new("groups", tr!("Move to Group"));
            for name in s.settings.server_groups() {
                let mut row = self.route(name.into());
                row.mark = Some(MenuMark::Check(entry.group.as_deref() == Some(name)));
                groups.submenu.push(Item(row));
            }
            if !groups.submenu.is_empty() {
                groups.submenu.push(Separator);
            }
            let mut none = self.route(tr!("No Group"));
            none.mark = Some(MenuMark::Check(entry.group.is_none()));
            groups
                .submenu
                .extend([Item(none), Item(self.route(tr!("New Group…")))]);
            rows.push(Item(groups));
            if control {
                rows.push(Separator);
            }
        }
        if local || control {
            for (label, restart) in [(tr!("Restart Server…"), true), (tr!("Stop Server…"), false)]
            {
                if !restart || !paired {
                    let mut row = self.item(label, Sidebar(A::ConfirmServer(id, restart)));
                    row.disabled = !control;
                    rows.push(Item(row));
                }
            }
        }
        if !local {
            let released = !cfg!(debug_assertions) && env!("CARGO_PKG_VERSION") != "2.0.0-beta-0";
            let failure = s.server_failure(id);
            if released && failure == Some(NotInstalled) {
                rows.push(self.row(tr!("Install Muxy…"), Msg::Remote(Remote::Offer(id))));
            }
            if update && !paired {
                rows.push(self.row(tr!("Update Muxy…"), Msg::Remote(Remote::Offer(id))));
            }
            if released && failure == Some(Incompatible) {
                rows.push(self.row(tr!("Copy Update Command"), Msg::Remote(Remote::CopyCommand)));
            }
            rows.extend([Separator, Item(self.route(tr!("Remove…")))]);
        }
        rows
    }

    fn route(&mut self, name: std::borrow::Cow<'_, str>) -> MenuItem {
        self.item(name.clone(), Msg::Route(name.into_owned()))
    }

    fn workspaces(&mut self, s: &S) -> Vec<MenuEntry> {
        let a = &s.settings.appearance;
        let mut items = Vec::new();

        let checked = |id| !a.sidebar_focus && s.state.window().workspace == id;
        items.push(self.check(tr!("All Projects"), A::Workspace(None), checked(None)));
        for w in s.state.workspaces() {
            items.push(self.check(&w.name, A::Workspace(Some(w.id)), checked(Some(w.id))));
        }
        if s.current_parent().is_some() {
            items.push(Separator);
            items.push(self.check(
                tr!("Focus Current Project"),
                A::Focus(s.current_parent()),
                a.sidebar_focus,
            ));
        }
        if a.sidebar_focus {
            let mut add = MenuItem::new("add", tr!("Add Project"));
            add.submenu = self.add(s, current_server(s));
            items.extend([Separator, Item(add)]);
        }
        items.extend([
            Separator,
            self.row(tr!("New Workspace…"), Sidebar(A::NewWorkspace(None))),
        ]);
        if let Some(w) = s.state.active_workspace() {
            items.push(self.row(tr!("Rename Workspace…"), Sidebar(A::RenameWorkspace(w.id))));
            items.push(self.row(tr!("Delete Workspace…"), Sidebar(A::DeleteWorkspace(w.id))));
        }
        items
    }

    fn project(&mut self, s: &S, id: super::ProjectId, child: bool) -> Vec<MenuEntry> {
        let mut items = Vec::new();
        let Some(p) = s.state.project(id) else {
            return items;
        };
        let primary = child && p.parent_id.is_none();
        let available = p.status() == ProjectStatus::Available;
        if available {
            items.extend([
                self.row(tr!("New Terminal Tab"), Msg::Tab(Win::Main, TabCmd::In(id))),
                self.row(tr!("Existing Terminals…"), Sidebar(A::Sessions(id))),
                self.row(tr!("Apply Layout…"), Msg::Layouts(id)),
            ]);
            if !child {
                self.parent(s, p, &mut items);
            } else if !primary {
                items.extend([
                    Separator,
                    self.row(tr!("Rename Worktree…"), Sidebar(A::Rename(id))),
                ]);
            }
            items.push(Separator);
            if p.server_id.is_local() {
                items.push(self.row(
                    muxy_desktop_core::opener::reveal_label(),
                    project(ProjectCmd::RevealPath(id)),
                ));
            }
            items.push(self.row(tr!("Copy Path"), project(ProjectCmd::CopyPath(id))));
        }
        if !primary && !s.state.server_requires_project(id) {
            if available {
                items.push(Separator);
            }
            let remove = if !child {
                self.item(tr!("Remove Project…"), project(ProjectCmd::Remove(id)))
            } else if available {
                self.item(
                    tr!("Remove Worktree and Files…"),
                    Msg::Worktree(Win::Main, id, Id::RemoveProject),
                )
            } else {
                self.item(tr!("Remove Worktree…"), project(ProjectCmd::Remove(id)))
            };
            items.push(Item(remove));
        }
        items
    }

    fn parent(&mut self, s: &S, p: &muxy_app_core::Project, items: &mut Vec<MenuEntry>) {
        let id = p.id;
        let (name, focus) = if s.settings.appearance.sidebar_focus {
            (
                s.state
                    .active_workspace()
                    .map_or_else(|| tr!("Show All Projects"), |w| tr!("Show “%@”", &w.name)),
                None,
            )
        } else {
            (tr!("Focus Project"), Some(id))
        };
        items.extend([
            Separator,
            self.row(name, Sidebar(A::Focus(focus))),
            Separator,
            self.row(tr!("Rename…"), Sidebar(A::Rename(id))),
        ]);
        let mut icons = MenuItem::new("icons", tr!("Icon"));
        if muxy_ui_next::symbols::PROJECT_ICONS {
            icons
                .submenu
                .push(self.row(tr!("Choose Icon…"), Sidebar(A::Symbols(id))));
        }
        icons
            .submenu
            .push(self.row(tr!("Set Logo…"), project(ProjectCmd::PickLogo(id))));
        if p.logo.is_some() {
            icons.submenu.push(self.row(
                tr!("Remove Logo"),
                project(ProjectCmd::Edit(id, ProjectPatch::Logo(None))),
            ));
        }
        let mut colors = MenuItem::new("colors", tr!("Color"));
        for (name, hex) in PROJECT_COLORS {
            let item = self.item(
                muxy_core::l10n::translate(name),
                project(ProjectCmd::Edit(id, ProjectPatch::Color(hex.into()))),
            );
            colors.submenu.push(crate::view::tab_menu::swatch(
                item,
                hex,
                hex == p.color.as_str(),
            ));
        }
        let mut spaces = MenuItem::new("spaces", tr!("Workspaces"));
        for w in s.state.workspaces() {
            spaces
                .submenu
                .push(self.check(&w.name, A::Member(w.id, id), w.projects.contains(&id)));
        }
        if !spaces.submenu.is_empty() {
            spaces.submenu.push(Separator);
        }
        spaces
            .submenu
            .push(self.row(tr!("New Workspace…"), Sidebar(A::NewWorkspace(Some(id)))));
        items.extend([Item(icons), Item(colors), Item(spaces)]);
        if s.tracks_worktrees(id) {
            let mut trees = MenuItem::new("worktrees", tr!("Worktrees"));
            let on = s.trees_visible(id);
            trees
                .submenu
                .push(self.check(tr!("Show Worktrees"), A::Worktrees(id), on));
            if on {
                let new = Msg::Worktree(Win::Main, id, Id::NewWorktree);
                trees
                    .submenu
                    .extend([Separator, self.row(tr!("New Worktree…"), new)]);
            }
            items.extend([Separator, Item(trees)]);
        }
    }
}

fn current_server(s: &S) -> ServerId {
    s.state
        .current_project()
        .map_or_else(ServerId::local, |p| p.server_id)
}

fn project(cmd: ProjectCmd) -> Msg {
    Msg::Project(Win::Main, cmd)
}
