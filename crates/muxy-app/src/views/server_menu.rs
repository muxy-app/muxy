use muxy_app_core::ServerId;
use muxy_ui::runtime::{Context, Pixels, Point, SharedString, Window};

use super::menu::{Command, Item};
use super::overlays::Overlay;
use crate::l10n::tr;
use crate::model::{AppModel, RemoteServer, ServerStatus};
use muxy_client::forward::ForwardStatus;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Servers {
    One(ServerId),
    Selected,
    Group(Option<usize>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    NewTab,
    AddProject,
    Connect,
    Reconnect,
    Disconnect,
    Edit,
    MoveTo(Option<usize>),
    NewGroup,
    RenameGroup,
    DeleteGroup,
    Restart,
    Stop,
    Install,
    Update,
    CopyUpdateCommand,
    AddForward,
    OpenForward(u16),
    RemoveForward(u16),
    Remove,
}

fn item(label: SharedString, servers: Servers, action: Action) -> Item {
    Item::action(label, Command::RemoteServers(servers, action))
}

pub(crate) fn connect_choice(members: &[&RemoteServer]) -> (SharedString, Action) {
    let offline = members
        .iter()
        .filter(|server| server.status == ServerStatus::Disconnected)
        .count();
    let label = match (offline, members.len()) {
        (0, 1) => tr!("Reconnect"),
        (0, count) => tr!("Reconnect %lld Servers", count),
        (1, _) => tr!("Connect"),
        (count, _) => tr!("Connect %lld Servers", count),
    };
    let action = if offline == 0 {
        Action::Reconnect
    } else {
        Action::Connect
    };
    (label, action)
}

fn connection_items(model: &AppModel, servers: Servers, members: &[&RemoteServer]) -> Vec<Item> {
    let (label, action) = connect_choice(members);
    let mut items = vec![item(label, servers, action)];
    let count = members
        .iter()
        .filter(|server| model.can_disconnect_remote(server.entry.id))
        .count();
    if count > 0 {
        let label = if count == 1 {
            tr!("Disconnect")
        } else {
            tr!("Disconnect %lld Servers", count)
        };
        items.push(item(label, servers, Action::Disconnect));
    }
    items
}

fn remove_label(count: usize) -> SharedString {
    if count == 1 {
        tr!("Remove Server…")
    } else {
        tr!("Remove %lld Servers…", count)
    }
}

fn move_items(groups: &[&str], servers: Servers, members: &[&RemoteServer]) -> Vec<Item> {
    let shared = |group: Option<&str>| {
        members
            .iter()
            .all(|server| server.entry.group.as_deref() == group)
    };
    let mut items: Vec<_> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            item(
                (*group).to_owned().into(),
                servers,
                Action::MoveTo(Some(index)),
            )
            .checked_if(shared(Some(group)))
        })
        .collect();
    let none = item(tr!("No Group"), servers, Action::MoveTo(None)).checked_if(shared(None));
    items.push(none.separated_if(!items.is_empty()));
    items.push(item(tr!("New Group…"), servers, Action::NewGroup));
    items
}

pub(crate) fn forward_label(forward: &ForwardStatus) -> SharedString {
    match forward.local_port {
        Some(local) => format!("localhost:{local} → {}", forward.port).into(),
        None => tr!("%lld (waiting for a connection)", i64::from(forward.port)),
    }
}

fn forward_items(servers: Servers, forwards: &[ForwardStatus]) -> Vec<Item> {
    let mut items = vec![item(tr!("Forward a Port…"), servers, Action::AddForward)];
    for (index, forward) in forwards.iter().enumerate() {
        let open = item(
            tr!("Open in Browser Pane"),
            servers,
            Action::OpenForward(forward.port),
        )
        .enabled(forward.local_port.is_some());
        let row = Item::submenu(
            forward_label(forward),
            vec![
                open,
                item(
                    tr!("Stop Forwarding"),
                    servers,
                    Action::RemoveForward(forward.port),
                ),
            ],
        );
        items.push(row.separated_if(index == 0));
    }
    items
}

impl Action {
    pub(crate) fn command(self) -> (&'static str, &'static str) {
        match self {
            Self::NewTab => ("new-tab", "New Tab"),
            Self::AddProject => ("add-project", "Add Project"),
            Self::Connect => ("connect", "Connect"),
            Self::Reconnect => ("connect", "Reconnect"),
            Self::Disconnect => ("disconnect", "Disconnect"),
            Self::Edit => ("edit", "Edit"),
            Self::Install => ("install", "Install Muxy"),
            Self::Update => ("update", "Update Muxy"),
            Self::CopyUpdateCommand => ("copy-update-command", "Copy Update Command"),
            Self::Remove => ("remove", "Remove"),
            Self::MoveTo(_)
            | Self::NewGroup
            | Self::RenameGroup
            | Self::DeleteGroup
            | Self::Restart
            | Self::Stop
            | Self::AddForward
            | Self::OpenForward(_)
            | Self::RemoveForward(_) => unreachable!("menu-only server action"),
        }
    }
}

pub(crate) fn server_actions(
    model: &AppModel,
    server: &RemoteServer,
) -> Vec<(Action, SharedString)> {
    let (label, connect) = connect_choice(&[server]);
    let mut actions = vec![
        (Action::NewTab, tr!("New Tab")),
        (Action::AddProject, tr!("Add Project…")),
        (connect, label),
    ];
    if model.can_disconnect_remote(server.entry.id) {
        actions.push((Action::Disconnect, tr!("Disconnect")));
    }
    actions.push((Action::Edit, tr!("Edit…")));
    if server.missing && crate::model::released_version().is_some() {
        actions.push((Action::Install, tr!("Install Muxy…")));
    }
    if super::remote_servers::can_update(server) {
        actions.push((Action::Update, tr!("Update Muxy…")));
    }
    if server.incompatible && crate::model::released_version().is_some() {
        actions.push((Action::CopyUpdateCommand, tr!("Copy Update Command")));
    }
    actions.push((Action::Remove, tr!("Remove…")));
    actions
}

pub(crate) fn single_server_items(
    model: &AppModel,
    server: &RemoteServer,
    groups: &[&str],
) -> Vec<Item> {
    let servers = Servers::One(server.entry.id);
    let actions = server_actions(model, server);
    let mut items = Vec::with_capacity(actions.len() + 3);
    for (action, label) in actions {
        let separated = matches!(action, Action::Connect | Action::Reconnect | Action::Remove);
        let entry = item(label, servers, action).separated_if(separated);
        items.push(if matches!(action, Action::Remove) {
            entry.destructive()
        } else {
            entry
        });
        if matches!(action, Action::Edit) {
            items.push(Item::submenu(
                tr!("Forwarded Ports"),
                forward_items(servers, &model.server_forwards(server.entry.id)),
            ));
            items.push(Item::submenu(
                tr!("Move to Group"),
                move_items(groups, servers, &[server]),
            ));
            if model.control_enabled(server.entry.id) {
                let paired = server.entry.paired.is_some();
                if !paired {
                    items.push(
                        item(tr!("Restart Server…"), servers, Action::Restart).separated_if(true),
                    );
                }
                items.push(
                    item(tr!("Stop Server…"), servers, Action::Stop)
                        .destructive()
                        .separated_if(paired),
                );
            }
        }
    }
    items
}

impl AppModel {
    pub(crate) fn listed_servers(&self) -> Vec<ServerId> {
        crate::model::by_group(&self.settings.servers, |entry| entry)
            .into_iter()
            .flat_map(|(_, entries)| entries)
            .map(|entry| entry.id)
            .collect()
    }

    pub(crate) fn menu_servers(&self, servers: Servers) -> Vec<ServerId> {
        let group = match servers {
            Servers::One(id) => return vec![id],
            Servers::Selected => {
                let mut listed = self.listed_servers();
                listed.retain(|id| self.remote_selection.contains(id));
                return listed;
            }
            Servers::Group(None) => None,
            Servers::Group(Some(index)) => match self.settings.server_groups().get(index) {
                Some(group) => Some((*group).to_owned()),
                None => return Vec::new(),
            },
        };
        let mut listed = self.listed_servers();
        listed.retain(|id| {
            self.settings
                .server(*id)
                .is_some_and(|entry| entry.group == group)
        });
        listed
    }

    pub(crate) fn menu_members(&self, servers: Servers) -> Vec<RemoteServer> {
        let ids = self.menu_servers(servers);
        let mut members: Vec<_> = self
            .remote_servers()
            .into_iter()
            .filter(|server| ids.contains(&server.entry.id))
            .collect();
        members.sort_by_key(|server| ids.iter().position(|id| *id == server.entry.id));
        members
    }

    fn open_server_items(
        &mut self,
        items: Vec<Item>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let over_popover = matches!(self.overlay, Some(Overlay::RemoteServers));
        self.open_menu(items, position, window, cx);
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.over_remote_servers = over_popover;
        }
    }

    pub(crate) fn open_server_menu(
        &mut self,
        id: ServerId,
        selection: bool,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let servers = if selection
            && self.remote_selection.len() > 1
            && self.remote_selection.contains(&id)
        {
            Servers::Selected
        } else {
            Servers::One(id)
        };
        let members = self.menu_members(servers);
        let members: Vec<_> = members.iter().collect();
        let groups = self.settings.server_groups();
        let items = match members.as_slice() {
            [] => return,
            [server] => single_server_items(self, server, &groups),
            several => {
                let mut items = connection_items(self, servers, several);
                items.push(Item::submenu(
                    tr!("Move to Group"),
                    move_items(&groups, servers, several),
                ));
                items.push(
                    item(remove_label(several.len()), servers, Action::Remove)
                        .destructive()
                        .separated_if(true),
                );
                items
            }
        };
        self.open_server_items(items, position, window, cx);
        cx.notify();
    }

    pub(crate) fn open_sidebar_server_menu(
        &mut self,
        server: ServerId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !server.is_local() {
            self.open_server_menu(server, false, position, window, cx);
            return;
        }
        let items = self.local_server_items();
        self.open_menu(items, position, window, cx);
        cx.notify();
    }

    fn local_server_items(&self) -> Vec<Item> {
        let server = ServerId::local();
        let servers = Servers::One(server);
        let mut items = vec![
            item(tr!("New Tab"), servers, Action::NewTab),
            Item::action(tr!("Add Project…"), Command::AddProject(server)),
        ];
        if matches!(
            self.status_of(server),
            ServerStatus::Disconnected | ServerStatus::Connecting
        ) {
            items.push(
                item(tr!("Connect"), servers, Action::Connect)
                    .enabled(self.connect_enabled(server))
                    .separated_if(true),
            );
        } else {
            let control = self.control_enabled(server);
            items.push(
                item(tr!("Restart Server…"), servers, Action::Restart)
                    .enabled(control)
                    .separated_if(true),
            );
            items.push(
                item(tr!("Stop Server…"), servers, Action::Stop)
                    .destructive()
                    .enabled(control),
            );
        }
        items
    }

    pub(crate) fn open_move_menu(
        &mut self,
        servers: Servers,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let members = self.menu_members(servers);
        if members.is_empty() {
            return;
        }
        let members: Vec<_> = members.iter().collect();
        let items = move_items(&self.settings.server_groups(), servers, &members);
        self.open_server_items(items, position, window, cx);
    }

    pub(crate) fn open_group_menu(
        &mut self,
        group: Option<&str>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(servers) = self.group_servers(group) else {
            return;
        };
        let named = matches!(servers, Servers::Group(Some(_)));
        let members = self.menu_members(servers);
        let members: Vec<_> = members.iter().collect();
        let mut items = connection_items(self, servers, &members);
        if named {
            items.push(item(tr!("Rename Group…"), servers, Action::RenameGroup).separated_if(true));
            items.push(item(tr!("Delete Group"), servers, Action::DeleteGroup));
        }
        items.push(
            item(remove_label(members.len()), servers, Action::Remove)
                .destructive()
                .separated_if(true),
        );
        self.open_server_items(items, position, window, cx);
    }

    pub(crate) fn group_servers(&self, group: Option<&str>) -> Option<Servers> {
        match group {
            Some(group) => self
                .settings
                .server_groups()
                .iter()
                .position(|listed| *listed == group)
                .map(|index| Servers::Group(Some(index))),
            None => Some(Servers::Group(None)),
        }
    }

    pub(crate) fn perform_server_menu(
        &mut self,
        servers: Servers,
        action: Action,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.menu_servers(servers);
        let Some(&first) = ids.first() else {
            return;
        };
        let leaves = matches!(
            action,
            Action::NewTab
                | Action::AddProject
                | Action::Restart
                | Action::Stop
                | Action::Install
                | Action::Update
                | Action::CopyUpdateCommand
        );
        if leaves && matches!(self.overlay, Some(Overlay::RemoteServers)) {
            self.dismiss_overlay(cx);
        }
        let group = match servers {
            Servers::Group(Some(index)) => self
                .settings
                .server_groups()
                .get(index)
                .map(|group| (*group).to_owned()),
            _ => None,
        };
        match action {
            Action::NewTab => self.new_home_tab(first, cx),
            Action::AddProject => self.open_remote_project_picker(first, cx),
            Action::Connect if first.is_local() => {
                if self.connect_enabled(first) {
                    self.connect_server(first, cx);
                }
            }
            Action::Connect => {
                let offline: Vec<_> = ids
                    .into_iter()
                    .filter(|id| self.status_of(*id) == ServerStatus::Disconnected)
                    .collect();
                self.reconnect_remote_servers(&offline, cx);
            }
            Action::Reconnect => self.reconnect_remote_servers(&ids, cx),
            Action::Disconnect => self.disconnect_remote_servers(&ids, cx),
            Action::Edit => self.open_server_form(Some(first), cx),
            Action::MoveTo(index) => {
                let group = match index {
                    Some(index) => match self.settings.server_groups().get(index) {
                        Some(group) => Some((*group).to_owned()),
                        None => return,
                    },
                    None => None,
                };
                if let Err(error) = self.move_remote_servers(&ids, group.as_deref(), cx) {
                    self.fail(error, cx);
                }
            }
            Action::NewGroup => self.open_server_group_editor(servers, position, window, cx),
            Action::RenameGroup => {
                if let Servers::Group(Some(index)) = servers {
                    self.open_group_rename_editor(index, position, window, cx);
                }
            }
            Action::DeleteGroup => {
                if group.is_some() {
                    self.delete_server_group(&ids, cx);
                }
            }
            Action::Restart | Action::Stop => {
                let restart = matches!(action, Action::Restart);
                self.confirm_server_control(first, restart, window.window_handle(), cx);
            }
            Action::AddForward => self.open_forward_editor(first, position, window, cx),
            Action::OpenForward(port) => self.open_server_forward(first, port, cx),
            Action::RemoveForward(port) => self.remove_server_forward(first, port, cx),
            Action::Install => self.confirm_install_server(first, window.window_handle(), cx),
            Action::Update => self.confirm_update_server(first, window.window_handle(), cx),
            Action::CopyUpdateCommand => self.copy_update_command(cx),
            Action::Remove => self.confirm_forget_servers(ids, window.window_handle(), cx),
        }
    }

    pub(crate) fn name_server_group(
        &mut self,
        servers: Servers,
        name: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if name.is_empty() {
            self.fail(tr!("Enter a group name").to_string(), cx);
            return false;
        }
        let ids = self.menu_servers(servers);
        let result = if matches!(servers, Servers::Group(Some(_))) {
            self.regroup_remote_servers(&ids, Some(name), cx)
        } else {
            self.move_remote_servers(&ids, Some(name), cx)
        };
        match result {
            Ok(()) => true,
            Err(error) => {
                self.fail(error, cx);
                false
            }
        }
    }
}
