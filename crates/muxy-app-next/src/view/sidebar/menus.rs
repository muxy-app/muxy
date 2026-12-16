use super::{
    Action, Cursor, Desktop, El, Icon, MenuTarget, Msg, OverlayStack, ProjectCmd, ProjectOrder,
    ProjectStatus, S, ServerId, ServerStatus, Win, dispatch, parse_hex, tr,
};
use crate::state::{messages::ServerCmd, tabs::TabCmd};
use Msg::Sidebar;
use muxy_app_core::{PROJECT_COLORS, settings::HostFilter};
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_protocol::ProjectPatch;
use muxy_ui_next::{
    Menu,
    MenuEntry::{self, Item, Separator},
    MenuItem, MenuMark,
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
                .on_press(move |d: &mut Desktop| open(d, target, None))
        };
    }
    let mut actions = Actions(s, std::collections::HashMap::new());
    let entries = actions.entries(target);
    let actions = std::rc::Rc::new(std::cell::RefCell::new(actions.1));
    stack.menu(
        Menu {
            key: &key,
            name: &name,
            context,
            entries,
        },
        trigger,
        &s.sidebar.menu,
        |d| &mut d.model.sidebar.menu,
        move |d, key, tx| {
            if let Some(msg) = actions.borrow_mut().remove(key) {
                if matches!(msg, Sidebar(Action::Server(_))) {
                    open(d, target, None);
                }
                dispatch(d, msg, tx);
            }
        },
    )
}

struct Actions<'a>(&'a S, std::collections::HashMap<String, Msg>);

impl Actions<'_> {
    fn item(&mut self, label: impl Into<String>, msg: Msg) -> MenuItem {
        let s = self.0;
        let current = s.state.current_project_id();
        let shortcut = match &msg {
            Msg::Command(_, cmd) => cmd.shortcut,
            Sidebar(Action::Folder(server))
                if s.state
                    .current_project()
                    .map_or_else(ServerId::local, |p| p.server_id)
                    == *server =>
            {
                Some(Id::AddProject)
            }
            Sidebar(Action::Focus(id)) if id.is_none() || *id == s.current_parent() => {
                Some(Id::ToggleProjectFocus)
            }
            Sidebar(Action::NewWorkspace(None)) => Some(Id::NewWorkspace),
            Sidebar(Action::Sessions(_)) => Some(Id::ExistingTerminals),
            Sidebar(Action::Worktrees(id)) if Some(*id) == s.current_parent() => {
                Some(Id::ToggleWorktrees)
            }
            Sidebar(Action::Rename(id)) if Some(*id) == current => Some(Id::RenameProject),
            Msg::Layouts(id) if Some(*id) == current => Some(Id::ApplyLayout),
            Msg::Tab(_, TabCmd::In(id)) if Some(*id) == current => Some(Id::NewTab),
            Msg::Project(_, ProjectCmd::RevealPath(id)) if Some(*id) == current => {
                Some(Id::RevealProject)
            }
            Msg::Project(_, ProjectCmd::CopyPath(id)) if Some(*id) == current => {
                Some(Id::CopyProjectPath)
            }
            Msg::Project(_, ProjectCmd::Remove(id)) if Some(*id) == current => {
                Some(Id::RemoveProject)
            }
            _ => None,
        };
        let key = match msg {
            Msg::Tab(_, TabCmd::In(_)) => "new-terminal".into(),
            Sidebar(Action::Server(id)) => format!("host-{id}"),
            _ => shortcut.map_or_else(|| self.1.len().to_string(), |id| id.name().to_owned()),
        };
        self.1.insert(key.clone(), msg);
        let mut item = MenuItem::new(key, label);
        item.shortcut = shortcut
            .and_then(|id| s.settings.keymap.chord(id))
            .map(ToString::to_string);
        item
    }

    fn check(&mut self, name: impl Into<String>, action: Action, on: bool) -> MenuEntry {
        let mut item = self.item(name, Sidebar(action));
        item.mark = Some(MenuMark::Check(on));
        Item(item)
    }

    fn add(&mut self, s: &S, id: ServerId) -> Vec<MenuEntry> {
        let mut menu = vec![Item(self.item(tr!("Folder…"), Sidebar(Action::Folder(id))))];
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
                    .push(Item(self.item(&p.name, project(ProjectCmd::Restore(i)))));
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
                        items.push(Item(self.item(name, cmd.message(Win::Main))));
                    }
                }
            }
            MenuTarget::Hosts => {
                for (id, name, icon) in [
                    (HostFilter::All, tr!("All Servers"), Icon::Layers),
                    (HostFilter::Online, tr!("Online Servers"), Icon::Activity),
                ] {
                    let mut row = self.item(name, Sidebar(Action::Filter(id)));
                    row.mark = Some(MenuMark::Check(a.sidebar_hosts == id));
                    row.icon = Some(icon);
                    items.push(Item(row));
                }
                items.push(Separator);
                for id in s.known_servers() {
                    let mut row = self.item(super::server_name(s, id), Sidebar(Action::Server(id)));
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
                    items.push(self.check(
                        name,
                        Action::Sort(order),
                        a.sidebar_project_order == order,
                    ));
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
        let mut add = self.item(tr!("Add Project…"), Sidebar(Action::Folder(id)));
        if !local {
            add.shortcut = None;
        }
        let mut rows = vec![
            Item(self.item(tr!("New Tab"), Msg::Tab(Win::Main, TabCmd::Home(id, None)))),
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
            rows.push(Item(self.item(label, Msg::Server(cmd))));
            if s.can_disconnect(id) {
                rows.push(Item(
                    self.item(tr!("Disconnect"), Msg::Server(ServerCmd::Disconnect(id))),
                ));
            }
            rows.push(Item(self.route(tr!("Edit…"))));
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
                    let mut row = self.item(label, Sidebar(Action::ConfirmServer(id, restart)));
                    row.disabled = !control;
                    rows.push(Item(row));
                }
            }
        }
        if !local {
            let released = !cfg!(debug_assertions) && env!("CARGO_PKG_VERSION") != "2.0.0-beta-0";
            let failure = s.server_failure(id);
            if released && failure == Some(NotInstalled) {
                rows.push(Item(self.route(tr!("Install Muxy…"))));
            }
            if update && !paired {
                rows.push(Item(self.route(tr!("Update Muxy…"))));
            }
            if released && failure == Some(Incompatible) {
                rows.push(Item(self.route(tr!("Copy Update Command"))));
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
        items.push(self.check(tr!("All Projects"), Action::Workspace(None), checked(None)));
        for w in s.state.workspaces() {
            items.push(self.check(&w.name, Action::Workspace(Some(w.id)), checked(Some(w.id))));
        }
        if s.current_parent().is_some() {
            items.push(Separator);
            items.push(self.check(
                tr!("Focus Current Project"),
                Action::Focus(s.current_parent()),
                a.sidebar_focus,
            ));
        }
        if a.sidebar_focus {
            let mut add = MenuItem::new("add", tr!("Add Project"));
            add.submenu = self.add(
                s,
                s.state
                    .current_project()
                    .map_or_else(ServerId::local, |p| p.server_id),
            );
            items.extend([Separator, Item(add)]);
        }
        items.extend([
            Separator,
            Item(self.item(tr!("New Workspace…"), Sidebar(Action::NewWorkspace(None)))),
        ]);
        if let Some(w) = s.state.active_workspace() {
            items.push(Item(self.item(
                tr!("Rename Workspace…"),
                Sidebar(Action::RenameWorkspace(w.id)),
            )));
            items.push(Item(self.item(
                tr!("Delete Workspace…"),
                Sidebar(Action::DeleteWorkspace(w.id)),
            )));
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
                Item(self.item(tr!("New Terminal Tab"), Msg::Tab(Win::Main, TabCmd::In(id)))),
                Item(self.item(tr!("Existing Terminals…"), Sidebar(Action::Sessions(id)))),
                Item(self.item(tr!("Apply Layout…"), Msg::Layouts(id))),
            ]);
            if !child {
                self.parent(s, p, &mut items);
            } else if !primary {
                items.extend([
                    Separator,
                    Item(self.item(tr!("Rename Worktree…"), Sidebar(Action::Rename(id)))),
                ]);
            }
            items.push(Separator);
            if p.server_id.is_local() {
                items.push(Item(self.item(
                    muxy_desktop_core::opener::reveal_label(),
                    project(ProjectCmd::RevealPath(id)),
                )));
            }
            items.push(Item(
                self.item(tr!("Copy Path"), project(ProjectCmd::CopyPath(id))),
            ));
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
            Item(self.item(name, Sidebar(Action::Focus(focus)))),
            Separator,
            Item(self.item(tr!("Rename…"), Sidebar(Action::Rename(id)))),
        ]);
        let mut icons = MenuItem::new("icons", tr!("Icon"));
        if muxy_ui_next::symbols::PROJECT_ICONS {
            icons.submenu.push(Item(
                self.item(tr!("Choose Icon…"), Sidebar(Action::Symbols(id))),
            ));
        }
        icons.submenu.push(Item(
            self.item(tr!("Set Logo…"), project(ProjectCmd::PickLogo(id))),
        ));
        if p.logo.is_some() {
            icons.submenu.push(Item(self.item(
                tr!("Remove Logo"),
                project(ProjectCmd::Edit(id, ProjectPatch::Logo(None))),
            )));
        }
        let mut colors = MenuItem::new("colors", tr!("Color"));
        for (name, hex) in PROJECT_COLORS {
            let mut item = self.item(
                muxy_core::l10n::translate(name),
                project(ProjectCmd::Edit(id, ProjectPatch::Color(hex.into()))),
            );
            item.mark = parse_hex(hex).map(MenuMark::Swatch);
            item.icon = (hex == p.color.as_str()).then_some(Icon::Check);
            colors.submenu.push(Item(item));
        }
        let mut spaces = MenuItem::new("spaces", tr!("Workspaces"));
        for w in s.state.workspaces() {
            spaces.submenu.push(self.check(
                &w.name,
                Action::Member(w.id, id),
                w.projects.contains(&id),
            ));
        }
        if !spaces.submenu.is_empty() {
            spaces.submenu.push(Separator);
        }
        spaces.submenu.push(Item(self.item(
            tr!("New Workspace…"),
            Sidebar(Action::NewWorkspace(Some(id))),
        )));
        items.extend([Item(icons), Item(colors), Item(spaces)]);
        if s.tracks_worktrees(id) {
            let mut trees = MenuItem::new("worktrees", tr!("Worktrees"));
            let on = s.trees_visible(id);
            trees
                .submenu
                .push(self.check(tr!("Show Worktrees"), Action::Worktrees(id), on));
            if on {
                trees.submenu.extend([
                    Separator,
                    Item(self.item(
                        tr!("New Worktree…"),
                        Msg::Worktree(Win::Main, id, Id::NewWorktree),
                    )),
                ]);
            }
            items.extend([Separator, Item(trees)]);
        }
    }
}

fn project(cmd: ProjectCmd) -> Msg {
    Msg::Project(Win::Main, cmd)
}
