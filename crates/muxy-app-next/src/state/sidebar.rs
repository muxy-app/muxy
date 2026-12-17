use super::{projects::Prompt, sidebar_peek::Peek};
use muxy_app_core::settings::SidebarCollapsedStyle;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuTarget {
    Project(ProjectId, bool),
    Server(ServerId),
    Add(ServerId),
    Sort,
    Hosts,
    Servers,
    Remote(ServerId, bool),
    Extensions,
    Workspace,
}

use muxy_app_core::{
    Project, ProjectId, ProjectStatus, ServerId, WorkspaceId,
    settings::{HostFilter, ProjectOrder},
};
use muxy_desktop_core::{boot::Work, picker::path_service::natural_compare};

use super::{
    Effect, Effects, Msg, Quitting, S, Then, Win, messages::ProjectCmd, window::ServerStatus,
};

#[derive(Default)]
pub(crate) struct Sidebar {
    pub peek: Peek,
    pub menu: muxy_ui_next::MenuState,
    pub target: Option<MenuTarget>,
    pub selection: Vec<ServerId>,
    pub anchor: Option<ServerId>,
    pub dragging: bool,
    pub drop_target: Option<ProjectId>,
    pub resize: Option<f32>,
    pub expanded: HashSet<ProjectId>,
    last: Option<ProjectId>,
    started: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Hover(bool, bool),
    Dismiss,
    Folder(ServerId),
    ConfirmServer(ServerId, bool),
    Rename(ProjectId),
    Sessions(ProjectId),
    Symbols(ProjectId),
    NewWorkspace(Option<ProjectId>),
    RenameWorkspace(WorkspaceId),
    DeleteWorkspace(WorkspaceId),
    Toggle,
    Resize(f32),
    Filter(HostFilter),
    Server(ServerId),
    Sort(ProjectOrder),
    Focus(Option<ProjectId>),
    Workspace(Option<WorkspaceId>),
    Member(WorkspaceId, ProjectId),
    Worktrees(ProjectId),
    Expand(ProjectId),
}

impl S {
    pub(crate) fn remote_label(&self, id: ServerId) -> std::borrow::Cow<'static, str> {
        if let Some(s) = self.servers.get(&id).filter(|s| s.installing) {
            if s.ready() {
                muxy_ui_next::tr!("Updating…")
            } else {
                muxy_ui_next::tr!("Installing…")
            }
        } else if self.servers.get(&id).is_some_and(|s| s.password_needed) {
            muxy_ui_next::tr!("Password needed")
        } else {
            self.server_status(id).label()
        }
    }

    pub(crate) fn server_error(&self, id: ServerId) -> Option<&str> {
        self.servers.get(&id)?.error.as_deref()
    }

    pub(crate) fn known_servers(&self) -> Vec<ServerId> {
        let entries = &self.settings.servers;
        let mut remotes: Vec<_> = entries.iter().collect();
        remotes.sort_by_cached_key(|e| {
            e.group
                .as_ref()
                .and_then(|_| entries.iter().position(|other| other.group == e.group))
                .unwrap_or(usize::MAX)
        });
        std::iter::once(ServerId::local())
            .chain(remotes.iter().map(|e| e.id))
            .collect()
    }

    pub(crate) fn server_shown(&self, id: ServerId) -> bool {
        if self.settings.servers.is_empty()
            || (!id.is_local() && self.settings.server(id).is_none())
        {
            return id.is_local();
        }
        let a = &self.settings.appearance;
        match a.sidebar_hosts {
            HostFilter::All => true,
            HostFilter::Online => self.server_status(id) != ServerStatus::Disconnected,
            HostFilter::Chosen => a.server_expanded(id),
        }
    }

    fn choose_host(&mut self, server: ServerId, shown: bool) {
        let mut hosts = self
            .known_servers()
            .into_iter()
            .map(|id| (id, self.server_shown(id)))
            .collect::<std::collections::BTreeMap<_, _>>();
        hosts.insert(server, shown);
        self.settings.appearance.sidebar_hosts = HostFilter::Chosen;
        self.settings.appearance.sidebar_servers_expanded = hosts;
    }

    pub(crate) fn parents(&self, server: ServerId) -> Vec<&Project> {
        self.agent_projects(server)
            .into_iter()
            .filter(|p| self.state.is_listed(p))
            .collect()
    }
    pub(super) fn agent_projects(&self, server: ServerId) -> Vec<&Project> {
        let a = &self.settings.appearance;
        let mut projects: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|p| p.server_id == server && p.parent_id.is_none())
            .collect();
        match a.sidebar_project_order {
            ProjectOrder::Manual => {}
            ProjectOrder::Name => projects.sort_by(|l, r| natural_compare(&l.name, &r.name)),
            ProjectOrder::NameDescending => {
                projects.sort_by(|l, r| natural_compare(&r.name, &l.name));
            }
            ProjectOrder::RecentlyActive => projects.sort_by_cached_key(|p| {
                a.project_recent
                    .iter()
                    .position(|id| *id == p.id)
                    .unwrap_or(usize::MAX)
            }),
            ProjectOrder::DateAdded => projects.sort_by_key(|p| p.created_at),
        }
        projects
    }

    pub(crate) fn navigation_projects(&self) -> Vec<ProjectId> {
        self.known_servers()
            .into_iter()
            .filter(|&id| self.server_shown(id))
            .flat_map(|id| self.parents(id))
            .filter(|p| p.status() == ProjectStatus::Available)
            .map(|p| p.id)
            .collect()
    }

    pub(crate) fn current_parent(&self) -> Option<ProjectId> {
        self.state
            .current_project()
            .map(|p| p.parent_id.unwrap_or(p.id))
    }

    pub(crate) fn trees_visible(&self, id: ProjectId) -> bool {
        !self.settings.appearance.hidden_worktrees.contains(&id)
            && !self.state.server_requires_project(id)
    }

    pub(crate) fn preferred_worktree(&self, parent: ProjectId) -> ProjectId {
        if self.trees_visible(parent)
            && let Some(id) = self
                .state
                .current_project_id()
                .into_iter()
                .chain(self.settings.appearance.worktree_recent.iter().copied())
                .find(|id| {
                    self.state.project(*id).is_some_and(|p| {
                        p.parent_id.unwrap_or(p.id) == parent
                            && p.status() == ProjectStatus::Available
                    })
                })
        {
            return id;
        }
        parent
    }

    pub(super) fn sidebar_action(&mut self, action: Action, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let previous = self.settings.appearance.clone();
        let select = |id| Msg::Project(Win::Main, ProjectCmd::Select(id)).dispatch();
        let mut ask = |prompt| {
            self.ask(Win::Main, prompt);
        };
        match action {
            Action::Hover(edge, inside) => return self.peek_hover(edge, inside, out),
            Action::Folder(id) => {
                self.open_folders(Win::Main, id, false, out);
            }
            Action::Sessions(id) | Action::Symbols(id) => {
                self.project_choices(id, matches!(action, Action::Symbols(_)), out);
            }
            Action::Rename(id) => ask(Prompt::ProjectName(id)),
            Action::ConfirmServer(id, restart) => ask(Prompt::Server(id, restart)),
            Action::NewWorkspace(project) => ask(Prompt::NewWorkspace(project)),
            Action::RenameWorkspace(id) => ask(Prompt::RenameWorkspace(id)),
            Action::DeleteWorkspace(id) => ask(Prompt::DeleteWorkspace(id)),
            Action::Dismiss => self.set_peek(Peek::Hidden, out),
            Action::Resize(width) => self.settings.appearance.sidebar_expanded_width = Some(width),
            Action::Toggle => {
                if previous.sidebar_auto_hide {
                    if previous.sidebar_collapsed_style == SidebarCollapsedStyle::Hidden {
                        self.settings.appearance.sidebar_expanded = true;
                    }
                    self.set_peek(
                        if self.sidebar.peek.open() {
                            Peek::Hidden
                        } else {
                            Peek::Pinned
                        },
                        out,
                    );
                } else {
                    self.settings.appearance.sidebar_expanded = !previous.sidebar_expanded;
                    out.push(Effect::AnimateLayout);
                }
                self.sidebar.menu.close();
            }
            Action::Filter(filter) => self.settings.appearance.sidebar_hosts = filter,
            Action::Server(id) => {
                let show = !self.server_shown(id);
                self.choose_host(id, show);
                if show {
                    self.server_command(super::messages::ServerCmd::Connect(id), out);
                }
            }
            Action::Focus(id) => {
                self.settings.appearance.sidebar_focus = id.is_some();
                if let Some(id) = id {
                    out.push(select(self.preferred_worktree(id)));
                }
            }
            Action::Workspace(id) => {
                self.settings.appearance.sidebar_focus = false;
                super::transact(out, Then::Changed, move |s| s.select_workspace(id));
            }
            Action::Member(space, id) => {
                super::transact(out, Then::Changed, move |s| {
                    let included = s.workspace(space).is_some_and(|w| w.projects.contains(&id));
                    s.set_workspace_member(space, id, !included)
                });
            }
            Action::Sort(order) => self.settings.appearance.sidebar_project_order = order,
            Action::Worktrees(id) => {
                if self.settings.appearance.hidden_worktrees.remove(&id) {
                    self.scan(id, out);
                } else {
                    self.settings.appearance.hidden_worktrees.insert(id);
                    self.sidebar.expanded.remove(&id);
                    if self
                        .state
                        .current_project()
                        .is_some_and(|p| p.parent_id == Some(id))
                    {
                        out.push(select(id));
                    }
                }
            }
            Action::Expand(id) if !previous.sidebar_expanded => {
                self.settings.appearance.sidebar_expanded = true;
                self.sidebar.expanded.insert(id);
                out.push(Effect::AnimateLayout);
            }
            Action::Expand(id) => {
                if !self.sidebar.expanded.remove(&id) {
                    self.sidebar.expanded.insert(id);
                }
            }
        }
        if previous != self.settings.appearance {
            out.push(Effect::Appearance(Box::new(previous)));
        }
        if matches!(action, Action::Filter(_) | Action::Server(_)) {
            self.sync_visible(out);
        }
        out.push(Effect::RedrawShared);
    }

    pub(super) fn settle_selection(&mut self, out: &mut Effects) {
        let selected = self.state.current_project_id();
        let starting = !self.sidebar.started;
        let switched = self.sidebar.last != selected;
        if !starting
            && !switched
            && self
                .state
                .current_project()
                .is_some_and(|p| self.server_shown(p.server_id) && self.state.is_listed(p))
        {
            return;
        }
        self.sidebar.started = true;
        let previous = self.settings.appearance.clone();
        if starting && !previous.sidebar_remote_servers {
            let a = &mut self.settings.appearance;
            if a.sidebar_hosts == HostFilter::All {
                a.sidebar_hosts = HostFilter::Chosen;
                a.sidebar_servers_expanded = [(ServerId::local(), true)].into();
            }
            a.sidebar_remote_servers = true;
        }
        if let Some(server) = self.state.current_project().map(|p| p.server_id)
            && !self.server_shown(server)
            && (server.is_local() || self.settings.server(server).is_some())
            && switched
            && (!starting || !previous.sidebar_servers_expanded.contains_key(&server))
            && self
                .sidebar
                .last
                .is_none_or(|id| self.state.project(id).is_some())
        {
            if previous.sidebar_hosts == HostFilter::Online {
                self.connect(server, Work::Connect, out);
            }
            if !self.server_shown(server) {
                self.choose_host(server, true);
            }
        }
        let available = |p: &Project| self.server_shown(p.server_id) && self.state.is_listed(p);
        if self.state.current_project().is_none_or(|p| !available(p)) {
            let target = self
                .history
                .recent()
                .map(|l| l.project)
                .chain(previous.worktree_recent.iter().copied())
                .find(|id| {
                    self.state.project(*id).is_some_and(|p| {
                        available(p)
                            && p.status() == ProjectStatus::Available
                            && p.parent_id.is_none_or(|parent| self.trees_visible(parent))
                    })
                })
                .or_else(|| self.navigation_projects().first().copied());
            if let Some(id) = target {
                let _ = self.state.select_project(id);
            } else {
                self.state.clear_project_selection();
            }
            if selected != target {
                out.push(Effect::save());
            }
        }
        let current = self.state.current_project_id();
        if current != self.sidebar.last
            && let Some(id) = current
            && let Some(parent) = self.current_parent()
        {
            let a = &mut self.settings.appearance;
            for (list, first) in [
                (&mut a.worktree_recent, id),
                (&mut a.project_recent, parent),
            ] {
                list.retain(|p| *p != first && self.state.project(*p).is_some());
                list.insert(0, first);
            }
            if a.auto_expand_worktrees && self.trees_visible(parent) {
                self.sidebar.expanded.insert(parent);
            }
            self.sidebar
                .expanded
                .retain(|p| self.state.project(*p).is_some());
        }
        self.sidebar.last = current;
        if previous != self.settings.appearance {
            out.push(Effect::Appearance(Box::new(previous)));
        }
    }
}
