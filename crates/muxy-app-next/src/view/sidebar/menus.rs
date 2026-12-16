use super::{
    Action, Cursor, Desktop, El, Icon, MenuTarget, Msg, OverlayStack, ProjectCmd, ProjectOrder,
    ProjectStatus, S, ServerId, ServerStatus, Win, dispatch, parse_hex, tr,
};
use crate::state::{messages::ServerCmd, tabs::TabCmd};
use muxy_app_core::PROJECT_COLORS;
use muxy_protocol::ProjectPatch;
use muxy_ui_next::{
    Menu,
    MenuEntry::{self, Item, Separator},
    MenuItem, MenuMark,
};

pub(super) fn open(d: &mut Desktop, target: MenuTarget, point: Option<rune::PointerPress>) {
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
    let mut actions = Actions::default();
    let entries = actions.entries(s, target);
    let actions = std::rc::Rc::new(std::cell::RefCell::new(actions.0));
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
                dispatch(d, msg, tx);
            }
        },
    )
}

#[derive(Default)]
struct Actions(std::collections::HashMap<String, Msg>);

impl Actions {
    fn item(&mut self, label: impl Into<String>, msg: Msg) -> MenuItem {
        let key = if matches!(msg, Msg::Tab(_, TabCmd::In(_))) {
            "new-terminal".into()
        } else {
            self.0.len().to_string()
        };
        self.0.insert(key.clone(), msg);
        MenuItem::new(key, label)
    }

    fn check(&mut self, name: impl Into<String>, action: Action, on: bool) -> MenuEntry {
        let mut item = self.item(name, Msg::Sidebar(action));
        item.mark = Some(MenuMark::Check(on));
        Item(item)
    }

    fn add(&mut self, s: &S, id: ServerId) -> Vec<MenuEntry> {
        let mut menu = vec![Item(self.item(
            tr!("Folder…"),
            if id.is_local() {
                project(ProjectCmd::PickFolder)
            } else {
                Msg::Sidebar(Action::Folder(id))
            },
        ))];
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
            menu.push(Item(removed));
        }
        menu
    }

    fn entries(&mut self, s: &S, target: MenuTarget) -> Vec<MenuEntry> {
        let a = &s.settings.appearance;
        let mut items = Vec::new();
        match target {
            MenuTarget::Extensions => {
                for (id, name) in [
                    (
                        muxy_core::shortcuts::ShortcutId::CreateExtension,
                        tr!("Create Extension…").into_owned(),
                    ),
                    (
                        muxy_core::shortcuts::ShortcutId::ManageExtensions,
                        super::updates(s, tr!("Manage Extensions")),
                    ),
                ] {
                    if let Some(cmd) = crate::commands::all().find(|c| c.shortcut == Some(id)) {
                        items.push(Item(self.item(name, cmd.message(Win::Main))));
                    }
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
            MenuTarget::Workspace => {
                let checked = |id| !a.sidebar_focus && s.state.window().workspace == id;
                items.push(self.check(tr!("All Projects"), Action::Workspace(None), checked(None)));
                for w in s.state.workspaces() {
                    items.push(self.check(
                        &w.name,
                        Action::Workspace(Some(w.id)),
                        checked(Some(w.id)),
                    ));
                }
                if let Some(p) = s.state.current_project() {
                    items.push(self.check(
                        tr!("Focus Current Project"),
                        Action::Focus(s.current_parent()),
                        a.sidebar_focus,
                    ));
                    if a.sidebar_focus {
                        let mut add = MenuItem::new("add", tr!("Add Project"));
                        add.submenu = self.add(s, p.server_id);
                        items.push(Item(add));
                    }
                }
            }
            MenuTarget::Server(id) => {
                items.push(Item(
                    self.item(tr!("New Tab"), Msg::Tab(Win::Main, TabCmd::Home(id, None))),
                ));
                items.extend(self.add(s, id));
                items.push(Separator);
                if s.server_status(id) == ServerStatus::Connected {
                    if s.settings.server(id).is_none_or(|e| e.paired.is_none()) {
                        items.push(Item(self.item(
                            tr!("Restart Server…"),
                            Msg::Sidebar(Action::ConfirmServer(id, true)),
                        )));
                    }
                    items.push(Item(self.item(
                        tr!("Stop Server…"),
                        Msg::Sidebar(Action::ConfirmServer(id, false)),
                    )));
                } else {
                    let mut connect =
                        self.item(tr!("Connect"), Msg::Server(ServerCmd::Connect(id)));
                    connect.disabled = s.server_status(id) != ServerStatus::Disconnected
                        || s.settings.server(id).is_some_and(|e| e.password_login);
                    items.push(Item(connect));
                }
            }
            MenuTarget::Project(id, child) => return self.project(s, id, child),
        }
        items
    }

    fn project(&mut self, s: &S, id: super::ProjectId, child: bool) -> Vec<MenuEntry> {
        let a = &s.settings.appearance;
        let mut items = Vec::new();
        let Some(p) = s.state.project(id) else {
            return items;
        };
        if p.status() == ProjectStatus::Available {
            items.push(Item(self.item(
                tr!("New Terminal Tab"),
                Msg::Tab(Win::Main, TabCmd::In(id)),
            )));
            items.push(Item(self.item(tr!("Apply Layout…"), Msg::Layouts(id))));
            if !child {
                let (name, focus) = if a.sidebar_focus {
                    (tr!("Show All Projects"), None)
                } else {
                    (tr!("Focus Project"), Some(id))
                };
                items.push(Item(self.item(name, Msg::Sidebar(Action::Focus(focus)))));
                items.push(Separator);
                items.push(Item(
                    self.item(tr!("Rename…"), Msg::Sidebar(Action::Rename(id))),
                ));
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
                items.push(Item(colors));
                if p.logo.is_some() {
                    items.push(Item(self.item(
                        tr!("Remove Logo"),
                        project(ProjectCmd::Edit(id, ProjectPatch::Logo(None))),
                    )));
                }
                if !s.state.workspaces().is_empty() {
                    let mut spaces = MenuItem::new("spaces", tr!("Workspaces"));
                    for w in s.state.workspaces() {
                        spaces.submenu.push(self.check(
                            &w.name,
                            Action::Member(w.id, id),
                            w.projects.contains(&id),
                        ));
                    }
                    items.push(Item(spaces));
                }
                if !s.state.server_requires_project(id) {
                    items.push(self.check(
                        tr!("Show Worktrees"),
                        Action::Worktrees(id),
                        s.trees_visible(id),
                    ));
                }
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
        if !child && !s.state.server_requires_project(id) {
            items.push(Item(
                self.item(tr!("Remove Project…"), project(ProjectCmd::Remove(id))),
            ));
        }
        items
    }
}
fn project(cmd: ProjectCmd) -> Msg {
    Msg::Project(Win::Main, cmd)
}
