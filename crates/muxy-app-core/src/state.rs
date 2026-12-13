use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use muxy_protocol::SessionId;
use serde::{Deserialize, Serialize};

use crate::servers::ServerState;
use crate::set_aside::SetAsideView;
use crate::{
    AppError, Branch, Color, Direction, Pane, PaneContent, PaneId, Project, ProjectId, ProjectKind,
    ProjectStatus, RemovedProject, ServerId, Tab, TabId, WindowBounds, WindowState, Workspace,
};

pub(crate) const VERSION: u32 = 3;

const REMOVED_PROJECTS: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredState")]
pub struct AppState {
    pub(crate) servers: BTreeMap<ServerId, ServerState>,
    pub(crate) starting_directories: BTreeMap<PaneId, muxy_protocol::ServerPath>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) starting_proxies: BTreeMap<PaneId, bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) startup_commands: BTreeMap<PaneId, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) resume_sources: BTreeMap<PaneId, SessionId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) quick_terminal: Option<Pane>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) quick_terminal_project: Option<ProjectId>,
    pub(crate) version: u32,
    pub(crate) projects: Vec<Project>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) workspaces: Vec<Workspace>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) removed_projects: Vec<RemovedProject>,
    pub(crate) window: WindowState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) set_aside: Option<SetAsideView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) session_moves: Vec<crate::SessionMove>,
}

#[derive(Deserialize)]
struct StoredState {
    #[serde(default)]
    servers: BTreeMap<ServerId, ServerState>,
    #[serde(default)]
    starting_directories: BTreeMap<PaneId, muxy_protocol::ServerPath>,
    #[serde(default)]
    starting_proxies: BTreeMap<PaneId, bool>,
    #[serde(default)]
    startup_commands: BTreeMap<PaneId, String>,
    #[serde(default)]
    resume_sources: BTreeMap<PaneId, SessionId>,
    #[serde(default)]
    quick_terminal: Option<Pane>,
    #[serde(default)]
    quick_terminal_project: Option<ProjectId>,
    version: u32,
    projects: Vec<Project>,
    #[serde(default)]
    workspaces: Vec<Workspace>,
    #[serde(default)]
    removed_projects: Vec<RemovedProject>,
    window: WindowState,
    #[serde(default)]
    set_aside: Option<SetAsideView>,
    #[serde(default)]
    session_moves: Vec<crate::SessionMove>,
    #[serde(default)]
    catalog_server: Option<muxy_protocol::ServerIdentity>,
    #[serde(default)]
    catalog_revision: u64,
    #[serde(default)]
    project_intents: Vec<muxy_protocol::ProjectIntent>,
    #[serde(default)]
    pending_cancellations: Vec<muxy_protocol::OperationId>,
    #[serde(default)]
    pending_discards: Vec<SessionId>,
    #[serde(default)]
    close_operations: BTreeMap<SessionId, muxy_protocol::OperationId>,
}

impl TryFrom<StoredState> for AppState {
    type Error = AppError;

    fn try_from(stored: StoredState) -> Result<Self, Self::Error> {
        if !(1..=VERSION).contains(&stored.version) {
            return Err(AppError::UnsupportedVersion(stored.version));
        }
        let servers = if stored.version < 3 {
            BTreeMap::from([(
                ServerId::local(),
                ServerState {
                    identity: stored.catalog_server,
                    catalog_revision: stored.catalog_revision,
                    project_intents: stored.project_intents,
                    pending_cancellations: stored.pending_cancellations,
                    pending_discards: stored.pending_discards,
                    close_operations: stored.close_operations,
                    ..ServerState::default()
                },
            )])
        } else {
            stored.servers
        };
        let mut state = Self {
            servers,
            starting_directories: stored.starting_directories,
            starting_proxies: stored.starting_proxies,
            startup_commands: stored.startup_commands,
            resume_sources: stored.resume_sources,
            quick_terminal: stored.quick_terminal,
            quick_terminal_project: stored.quick_terminal_project,
            version: VERSION,
            projects: stored.projects,
            workspaces: stored.workspaces,
            removed_projects: stored.removed_projects,
            window: stored.window,
            set_aside: stored.set_aside,
            session_moves: stored.session_moves,
        };
        let detached: HashSet<_> = state
            .projects
            .iter_mut()
            .flat_map(|project| &mut project.tabs)
            .filter_map(|tab| {
                let layout = tab.layout.clone();
                tab.window.as_mut()?.retain_in(&layout);
                Some(tab.id)
            })
            .collect();
        state
            .window
            .selected_tab
            .retain(|_, tab| !detached.contains(tab));
        let previous_project = state.window.current_project;
        let previous_tab =
            previous_project.and_then(|project| state.window.selected_tab.get(&project).copied());
        state.normalize();
        state.retain_workspace_members();
        if state.window.current_project != previous_project
            || state
                .window
                .current_project
                .and_then(|project| state.window.selected_tab.get(&project).copied())
                != previous_tab
        {
            state.window.active_pane = None;
        }
        let selected = state
            .window
            .current_project
            .and_then(|project| state.window.selected_tab.get(&project).copied());
        for tab in state
            .projects
            .iter_mut()
            .flat_map(|project| &mut project.tabs)
        {
            let legacy = tab.legacy_active_pane.take();
            if let Some(pane) = legacy
                && !state.window.focus_history.contains(&pane)
            {
                state.window.focus_history.push(pane);
            }
            if state.window.active_pane.is_none() && Some(tab.id) == selected {
                state.window.active_pane = legacy.or_else(|| tab.layout.leaves().first().copied());
            }
        }
        let panes: HashSet<_> = state
            .projects
            .iter()
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| &tab.panes)
            .map(|pane| pane.id)
            .collect();
        state
            .window
            .focus_history
            .retain(|pane| panes.contains(pane));
        state.validate()?;
        state.retain_one_settings_pane()?;
        state.remove_saved_devices_panes()?;
        state.validate()?;
        Ok(state)
    }
}

impl AppState {
    pub fn bootstrap() -> Result<Self, AppError> {
        Ok(Self {
            servers: BTreeMap::new(),
            starting_directories: BTreeMap::new(),
            starting_proxies: BTreeMap::new(),
            startup_commands: BTreeMap::new(),
            resume_sources: BTreeMap::new(),
            quick_terminal: None,
            quick_terminal_project: None,
            version: VERSION,
            projects: Vec::new(),
            workspaces: Vec::new(),
            removed_projects: Vec::new(),
            window: WindowState {
                active_pane: None,
                focus_history: Vec::new(),
                current_project: None,
                selected_tab: std::collections::HashMap::new(),
                bounds: None,
                workspace: None,
                floats_hidden: false,
            },
            set_aside: None,
            session_moves: Vec::new(),
        })
    }

    pub(crate) fn normalize(&mut self) {
        self.refresh_project_statuses();
        if self.quick_terminal.is_none()
            || self
                .quick_terminal_project
                .is_some_and(|id| self.project_server(id) != Some(ServerId::local()))
        {
            self.quick_terminal_project = None;
        }
        if self.quick_terminal.is_some() && self.needs_quick_terminal_project() {
            self.quick_terminal_project = self.available_local_project();
        }
        if self
            .window
            .current_project
            .is_none_or(|id| self.project(id).is_none())
        {
            self.window.current_project = self.projects.first().map(|project| project.id);
        }
        self.window.selected_tab.retain(|project, tab| {
            self.projects
                .iter()
                .find(|candidate| candidate.id == *project)
                .is_some_and(|project| project.listed_tabs().any(|candidate| candidate.id == *tab))
        });
        for project in &self.projects {
            if let Some(tab) = project.listed_tabs().next() {
                self.window.selected_tab.entry(project.id).or_insert(tab.id);
            }
        }
        for project in self
            .projects
            .iter()
            .map(|project| project.id)
            .collect::<Vec<_>>()
        {
            self.sync_groups(project);
        }
    }

    pub fn ensure_home_project(&mut self, server: ServerId) -> Result<ProjectId, AppError> {
        if let Some(project) = self.home_project(server) {
            return Ok(project.id);
        }
        let directory = self
            .server_home_directory(server)
            .ok_or(AppError::HomeDirectoryUnavailable)?;
        self.create_project(server, directory, |descriptor| {
            descriptor.name = "Home".into();
        })
    }

    pub fn add_named_home_project(&mut self, server: ServerId) -> Result<ProjectId, AppError> {
        let directory = self
            .server_home_directory(server)
            .ok_or(AppError::HomeDirectoryUnavailable)?;
        let name = crate::project_names::random(uuid::Uuid::new_v4().as_u128(), |name| {
            self.projects
                .iter()
                .any(|project| project.server_id == server && project.name == name)
        });
        self.create_project(server, directory, |descriptor| descriptor.name = name)
    }

    fn available_local_project(&self) -> Option<ProjectId> {
        self.home_project(ServerId::local())
            .filter(|project| project.status() == ProjectStatus::Available)
            .or_else(|| {
                self.projects.iter().find(|project| {
                    project.server_id.is_local() && project.status() == ProjectStatus::Available
                })
            })
            .map(|project| project.id)
    }

    pub fn ensure_local_project(&mut self) -> Result<ProjectId, AppError> {
        self.available_local_project()
            .map_or_else(|| self.ensure_home_project(ServerId::local()), Ok)
    }

    pub fn open_home_tab(&mut self, server: ServerId) -> Result<TabId, AppError> {
        let project = self.ensure_home_project(server)?;
        self.open_terminal_tab(project)
    }

    pub fn quick_terminal(&self) -> Option<&Pane> {
        self.quick_terminal.as_ref()
    }

    fn needs_quick_terminal_project(&self) -> bool {
        self.quick_terminal().is_none_or(|pane| {
            pane.session().is_none() && !self.starting_directories.contains_key(&pane.id)
        }) && self
            .quick_terminal_project
            .and_then(|id| self.project(id))
            .is_none_or(|project| project.status() != ProjectStatus::Available)
    }

    pub fn prepare_quick_terminal(&mut self) -> Result<PaneId, AppError> {
        if self.needs_quick_terminal_project() {
            let selection = self
                .window
                .current_project
                .map(|id| (id, self.window.active_pane));
            let project = self.ensure_local_project()?;
            if let Some((current, active)) = selection {
                self.window.current_project = Some(current);
                self.window.active_pane = active;
            }
            self.quick_terminal_project = Some(project);
        }
        Ok(self.ensure_quick_terminal())
    }

    pub fn ensure_quick_terminal(&mut self) -> PaneId {
        if self.needs_quick_terminal_project() {
            self.quick_terminal_project = self.available_local_project();
        }
        self.quick_terminal
            .get_or_insert_with(|| Pane {
                id: PaneId::new(),
                title: "Quick Terminal".into(),
                content: PaneContent::Terminal { session: None },
                proxy: false,
            })
            .id
    }

    pub(crate) fn reconcile_quick_terminal_project(&mut self) {
        if self
            .quick_terminal_project
            .is_none_or(|id| self.project_server(id) == Some(ServerId::local()))
        {
            return;
        }
        self.quick_terminal_project = None;
        if self.quick_terminal().and_then(Pane::session).is_none() {
            self.close_ended_quick_terminal();
        }
    }

    pub fn close_quick_terminal(&mut self) {
        if let Some(session) = self.take_quick_terminal() {
            self.discard_unreferenced(ServerId::local(), session);
        }
    }

    pub fn close_ended_quick_terminal(&mut self) {
        self.take_quick_terminal();
    }

    fn take_quick_terminal(&mut self) -> Option<SessionId> {
        self.quick_terminal_project = None;
        if let Some(pane) = &self.quick_terminal {
            self.cancel_pending_creation(pane.id);
        }
        self.quick_terminal.take()?.session()
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    pub fn window(&self) -> &WindowState {
        &self.window
    }

    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    pub fn current_project(&self) -> Option<&Project> {
        self.project(self.window.current_project?)
    }

    pub fn current_project_id(&self) -> Option<ProjectId> {
        self.current_project().map(|project| project.id)
    }

    pub fn refresh_project_statuses(&mut self) {
        for project in &mut self.projects {
            project.refresh_status();
        }
    }

    pub fn set_remote_project_status(
        &mut self,
        project: ProjectId,
        status: ProjectStatus,
    ) -> Result<(), AppError> {
        let project = self.project_mut(project)?;
        if project.server_id.is_local() {
            return Err(AppError::InvalidState(
                "this computer's projects are checked on disk".into(),
            ));
        }
        project.status = status;
        Ok(())
    }

    pub fn forget_remote_statuses(&mut self, server: ServerId) {
        if let Some(state) = self.servers.get_mut(&server) {
            state.removing_empty.clear();
        }
        for project in &mut self.projects {
            if project.server_id == server && !server.is_local() {
                project.status = ProjectStatus::Available;
            }
        }
    }

    pub fn clear_project_selection(&mut self) {
        self.window.current_project = None;
        self.window.activate(None);
    }

    pub fn select_project(&mut self, id: ProjectId) -> Result<(), AppError> {
        self.project_mut(id)?.require_available()?;
        self.window.current_project = Some(id);
        self.focus_selected_tab();
        Ok(())
    }

    pub fn add_project(
        &mut self,
        server: ServerId,
        directory: PathBuf,
    ) -> Result<ProjectId, AppError> {
        self.create_project(server, directory, |_| {})
    }

    pub fn removed_projects(&self) -> &[RemovedProject] {
        &self.removed_projects
    }

    pub fn restore_removed_project(&mut self, index: usize) -> Result<ProjectId, AppError> {
        let removed = self
            .removed_projects
            .get(index)
            .cloned()
            .ok_or_else(|| AppError::InvalidState("removed project is gone".into()))?;
        self.create_project(removed.server_id, removed.directory, |descriptor| {
            descriptor.name = removed.name;
            descriptor.icon = removed.icon;
            descriptor.logo = removed.logo;
            descriptor.color = removed.color.to_string();
        })
    }

    fn create_project(
        &mut self,
        server: ServerId,
        directory: PathBuf,
        customize: impl FnOnce(&mut muxy_protocol::ProjectDescriptor),
    ) -> Result<ProjectId, AppError> {
        if server.is_local() && !(directory.is_absolute() && directory.is_dir()) {
            return Err(AppError::InvalidState(
                "project path must be an existing absolute directory".into(),
            ));
        }
        let path = crate::catalog::checked_server_path(directory)?;
        if !path.is_absolute() {
            return Err(AppError::InvalidState(
                "project path must be absolute".into(),
            ));
        }
        if !server.is_local() && self.server_identity(server).is_none() {
            return Err(AppError::InvalidState(
                "connect to the server before adding projects to it".into(),
            ));
        }
        let mut descriptor = muxy_protocol::ProjectDescriptor::new(
            path,
            self.projects
                .iter()
                .filter(|project| project.server_id == server)
                .map(|project| project.color.as_str()),
        );
        customize(&mut descriptor);
        let project = Project::from_descriptor(server, &descriptor)?;
        let id = project.id;
        self.queue_project(server, muxy_protocol::ProjectMutation::Create(descriptor))?;
        self.projects.push(project);
        self.join_active_workspace(id);
        self.window.current_project = Some(id);
        self.window.active_pane = None;
        Ok(id)
    }

    pub fn rename_project(&mut self, id: ProjectId, name: &str) -> Result<(), AppError> {
        let project = self.project_mut(id)?;
        project.require_available()?;
        if name.trim().is_empty() {
            return Err(AppError::InvalidState(
                "project name cannot be empty".into(),
            ));
        }
        self.patch_project(id, muxy_protocol::ProjectPatch::Name(name.trim().into()))?;
        name.trim().clone_into(&mut self.project_mut(id)?.name);
        Ok(())
    }

    pub fn set_project_icon(
        &mut self,
        id: ProjectId,
        icon: Option<String>,
    ) -> Result<(), AppError> {
        let project = self.project_mut(id)?;
        project.require_available()?;
        self.patch_project(id, muxy_protocol::ProjectPatch::Icon(icon.clone()))?;
        self.project_mut(id)?.icon = icon;
        Ok(())
    }

    pub fn set_project_logo(
        &mut self,
        id: ProjectId,
        logo: Option<std::sync::Arc<[u8]>>,
    ) -> Result<(), AppError> {
        self.project_mut(id)?.require_available()?;
        self.patch_project(id, muxy_protocol::ProjectPatch::Logo(logo.clone()))?;
        self.project_mut(id)?.logo = logo;
        Ok(())
    }

    pub fn set_project_color(&mut self, id: ProjectId, color: Color) -> Result<(), AppError> {
        let project = self.project_mut(id)?;
        project.require_available()?;
        let patch = muxy_protocol::ProjectPatch::Color(color.to_string());
        self.patch_project(id, patch)?;
        self.project_mut(id)?.color = color;
        Ok(())
    }

    pub fn move_project(&mut self, id: ProjectId, to: usize) -> Result<(), AppError> {
        let project = self.project_mut(id)?;
        project.require_available()?;
        if to >= self.projects.len() {
            return Err(AppError::InvalidState(
                "project destination must be in range".into(),
            ));
        }
        let from = self
            .projects
            .iter()
            .position(|project| project.id == id)
            .ok_or(AppError::UnknownProject(id))?;
        let project = self.projects.remove(from);
        self.projects.insert(to, project);
        Ok(())
    }

    pub fn remove_project(&mut self, id: ProjectId) -> Result<Vec<SessionId>, AppError> {
        let removed = self
            .project(id)
            .filter(|project| {
                project.parent_id.is_none() && project.kind != Some(ProjectKind::Worktree)
            })
            .map(RemovedProject::from);
        let sessions =
            self.remove_project_with_mutation(id, muxy_protocol::ProjectMutation::Delete(id))?;
        if let Some(removed) = removed {
            self.remember_removed_project(removed);
        }
        Ok(sessions)
    }

    fn remember_removed_project(&mut self, removed: RemovedProject) {
        self.removed_projects.retain(|entry| {
            entry.server_id != removed.server_id || entry.directory != removed.directory
        });
        self.removed_projects.insert(0, removed);
        self.removed_projects.truncate(REMOVED_PROJECTS);
    }

    pub(crate) fn forget_empty_project(&mut self, root: ProjectId, removed: RemovedProject) {
        self.remember_removed_project(removed);
        self.forget_project_family(root);
    }

    fn forget_project_family(&mut self, root: ProjectId) -> Vec<SessionId> {
        let server = self.project_server(root);
        let mut removed_ids = HashSet::from([root]);
        let mut panes = HashSet::new();
        let mut sessions = Vec::new();
        for project in self.projects.extract_if(.., |project| {
            project.id == root || project.parent_id == Some(root)
        }) {
            removed_ids.insert(project.id);
            for pane in project.tabs.into_iter().flat_map(|tab| tab.panes) {
                panes.insert(pane.id);
                if let Some(session) = pane.session() {
                    sessions.push(session);
                }
            }
        }
        self.reconcile_quick_terminal_project();
        self.session_moves
            .retain(|pending| !removed_ids.contains(&pending.project));
        self.window.focus_history.retain(|id| !panes.contains(id));
        self.startup_commands.retain(|id, _| !panes.contains(id));
        self.resume_sources.retain(|id, _| !panes.contains(id));
        self.starting_directories
            .retain(|id, _| !panes.contains(id));
        self.starting_proxies.retain(|id, _| !panes.contains(id));
        self.window
            .selected_tab
            .retain(|id, _| !removed_ids.contains(id));
        self.retain_workspace_members();
        if self
            .window
            .current_project
            .is_none_or(|id| self.project(id).is_none())
        {
            self.window.current_project = self.projects.first().map(|project| project.id);
            self.focus_selected_tab();
        }
        let mut seen = HashSet::new();
        if !sessions.is_empty()
            && let Some(server) = server
        {
            seen.extend(self.session_references(server));
        }
        sessions.retain(|id| seen.insert(*id));
        sessions
    }

    pub(crate) fn remove_project_with_mutation(
        &mut self,
        id: ProjectId,
        mutation: muxy_protocol::ProjectMutation,
    ) -> Result<Vec<SessionId>, AppError> {
        let project = self.project(id).ok_or(AppError::UnknownProject(id))?;
        if project.server_required {
            return Err(AppError::InvalidState(
                "Update the server before removing its Home project".into(),
            ));
        }
        self.check_pending_removal(project)?;
        self.queue_project(project.server_id, mutation)?;
        Ok(self.forget_project_family(id))
    }

    pub fn open_terminal_tab(&mut self, project: ProjectId) -> Result<TabId, AppError> {
        let focused = self.window.selected_tab.get(&project).copied();
        self.open_terminal_tab_near(project, focused)
    }

    pub fn open_background_terminal_tab(&mut self, project: ProjectId) -> Result<PaneId, AppError> {
        let selected = self.window.selected_tab.get(&project).copied();
        let (id, pane) = self.push_terminal_tab(project, selected)?;
        self.window.selected_tab.entry(project).or_insert(id);
        self.sync_groups(project);
        Ok(pane)
    }

    fn open_terminal_tab_near(
        &mut self,
        project: ProjectId,
        near: Option<TabId>,
    ) -> Result<TabId, AppError> {
        let (id, pane) = self.push_terminal_tab(project, near)?;
        self.window.activate(Some(pane));
        self.window.selected_tab.insert(project, id);
        self.window.current_project = Some(project);
        self.sync_groups(project);
        Ok(id)
    }

    fn push_terminal_tab(
        &mut self,
        project: ProjectId,
        near: Option<TabId>,
    ) -> Result<(TabId, PaneId), AppError> {
        self.project_mut(project)?.require_available()?;
        let tab = Tab::terminal();
        let id = tab.id;
        let pane = tab
            .layout
            .leaves()
            .first()
            .copied()
            .ok_or_else(|| AppError::InvalidState("new terminal has no pane".into()))?;
        self.add_tab(project, tab, near)?;
        Ok((id, pane))
    }

    pub fn open_terminal_tab_adjacent(
        &mut self,
        project: ProjectId,
        anchor: TabId,
        side: crate::TabSide,
    ) -> Result<TabId, AppError> {
        let target = self
            .project(project)
            .ok_or(AppError::UnknownProject(project))?;
        target.require_available()?;
        let index =
            target
                .tabs
                .iter()
                .position(|tab| tab.id == anchor)
                .ok_or(AppError::UnknownTab {
                    project,
                    tab: anchor,
                })?;
        let boundary = target.tabs.iter().take_while(|tab| tab.pinned).count();
        let index = (index + usize::from(side == crate::TabSide::Right)).max(boundary);
        let id = self.open_terminal_tab_near(project, Some(anchor))?;
        let tabs = &mut self.project_mut(project)?.tabs;
        let tab = tabs
            .pop()
            .ok_or(AppError::UnknownTab { project, tab: id })?;
        tabs.insert(index, tab);
        self.sync_groups(project);
        Ok(id)
    }

    pub fn set_tab_title(&mut self, tab: TabId, title: Option<String>) -> Result<(), AppError> {
        let tab = self.tab_mut(tab)?;
        tab.custom_title = title;
        tab.sanitize_titles();
        Ok(())
    }

    pub fn set_tab_color(&mut self, tab: TabId, color: Option<Color>) -> Result<(), AppError> {
        self.tab_mut(tab)?.color = color;
        Ok(())
    }

    pub fn toggle_tab_pin(&mut self, tab: TabId) -> Result<(), AppError> {
        let target = self.tab_mut(tab)?;
        target.pinned = !target.pinned;
        let project = self
            .projects
            .iter_mut()
            .find(|project| project.tabs.iter().any(|item| item.id == tab))
            .ok_or_else(|| AppError::InvalidState("unknown tab".into()))?;
        let index =
            project
                .tabs
                .iter()
                .position(|item| item.id == tab)
                .ok_or(AppError::UnknownTab {
                    project: project.id,
                    tab,
                })?;
        let tab = project.tabs.remove(index);
        let boundary = project.tabs.iter().take_while(|tab| tab.pinned).count();
        project.tabs.insert(boundary, tab);
        let project = project.id;
        self.sync_groups(project);
        Ok(())
    }

    pub fn close_tab(&mut self, project: ProjectId, tab: TabId) -> Result<(), AppError> {
        let panes: Vec<_> = self
            .project(project)
            .ok_or(AppError::UnknownProject(project))?
            .tabs
            .iter()
            .find(|candidate| candidate.id == tab)
            .ok_or(AppError::UnknownTab { project, tab })?
            .panes
            .iter()
            .map(|pane| pane.id)
            .collect();
        for pane in panes {
            self.cancel_pending_creation(pane);
        }
        self.drop_tab(project, tab)
    }

    pub(crate) fn drop_tab(&mut self, project: ProjectId, tab: TabId) -> Result<(), AppError> {
        self.unlist_tab(project, tab)?;
        let tabs = &mut self.project_mut(project)?.tabs;
        let index = tabs
            .iter()
            .position(|candidate| candidate.id == tab)
            .ok_or(AppError::UnknownTab { project, tab })?;
        let removed = tabs.remove(index);
        self.window
            .focus_history
            .retain(|pane| !removed.layout.contains(*pane));
        self.sync_groups(project);
        Ok(())
    }

    pub fn close_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        self.pane_tab_mut(pane)?;
        self.remove_pane(pane)
    }

    pub fn detach_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        self.pane_tab_mut(pane)?;
        self.starting_directories.remove(&pane);
        self.remove_pane(pane)
    }

    pub fn close_ended_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        self.starting_directories.remove(&pane);
        self.remove_pane(pane)
    }

    pub fn close_session_panes(
        &mut self,
        server: ServerId,
        session: SessionId,
    ) -> Result<(), AppError> {
        let panes: Vec<_> = self.projects.iter().filter(|project| project.server_id == server)
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| &tab.panes)
            .filter(|pane| matches!(pane.content, PaneContent::Terminal { session: Some(id) } if id == session))
            .map(|pane| pane.id).collect();
        for pane in panes {
            self.remove_pane(pane)?;
        }
        Ok(())
    }

    pub fn close_session_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        let server = self.pane_server(pane).ok_or(AppError::UnknownPane(pane))?;
        let content = self.pane_mut(pane)?.content.clone();
        self.remove_pane(pane)?;
        if let PaneContent::Terminal {
            session: Some(session),
        } = content
        {
            self.discard_unreferenced(server, session);
        }
        Ok(())
    }

    pub fn clear_terminal_panes(&mut self, server: ServerId) -> Result<(), AppError> {
        if server.is_local() {
            self.close_quick_terminal();
        }
        let terminals: Vec<_> = self
            .projects
            .iter()
            .filter(|project| project.server_id == server)
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| &tab.panes)
            .filter(|pane| matches!(pane.content, PaneContent::Terminal { .. }))
            .map(|pane| pane.id)
            .collect();
        for pane in terminals {
            self.remove_pane(pane)?;
        }
        Ok(())
    }

    pub(crate) fn remove_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        self.cancel_pending_creation(pane);
        self.extract_pane(pane)
    }

    pub(crate) fn extract_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        let (project, tab) = self
            .projects
            .iter()
            .find_map(|project| {
                project.tabs.iter().find_map(|tab| {
                    tab.panes
                        .iter()
                        .any(|candidate| candidate.id == pane)
                        .then_some((project.id, tab.id))
                })
            })
            .ok_or(AppError::UnknownPane(pane))?;
        let history = self.window.focus_history.clone();
        let target = self
            .project_mut(project)?
            .tabs
            .iter_mut()
            .find(|item| item.id == tab)
            .ok_or(AppError::UnknownTab { project, tab })?;
        if target.panes.len() == 1 {
            return self.drop_tab(project, tab);
        }
        let history = target
            .window
            .as_ref()
            .map_or(history, |window| window.focus_history().to_vec());
        let neighbor = target.layout.nearest(pane);
        target.layout.remove(pane);
        target.panes.retain(|candidate| candidate.id != pane);
        if target.zoomed == Some(pane) {
            target.zoomed = None;
        }
        let fallback = history
            .iter()
            .rev()
            .copied()
            .find(|previous| *previous != pane && target.layout.contains(*previous))
            .or(neighbor)
            .or_else(|| target.layout.leaves().first().copied());
        if let Some(window) = &mut target.window {
            window.forget(pane);
            if window.active_pane() == Some(pane) {
                window.activate(fallback);
            }
        }
        self.window
            .focus_history
            .retain(|previous| *previous != pane);
        if self.window.active_pane == Some(pane) {
            self.window.activate(fallback);
        }
        Ok(())
    }

    pub fn split_pane(&mut self, pane: PaneId, edge: Direction) -> Result<PaneId, AppError> {
        let tab = self.pane_tab_mut(pane)?;
        let new = Pane {
            id: PaneId::new(),
            title: "Terminal".into(),
            content: PaneContent::Terminal { session: None },
            proxy: false,
        };
        tab.layout.split(pane, new.id, edge);
        let id = new.id;
        tab.zoomed = None;
        tab.panes.push(new);
        self.focus_pane(id)?;
        Ok(id)
    }

    pub fn restart_terminal(&mut self, pane: PaneId) -> Result<PaneId, AppError> {
        self.cancel_pending_creation(pane);
        let tab = self.pane_tab_mut(pane)?;
        let index = tab
            .panes
            .iter()
            .position(|candidate| candidate.id == pane)
            .ok_or(AppError::UnknownPane(pane))?;
        if !matches!(tab.panes[index].content, PaneContent::Terminal { .. }) {
            return Err(AppError::NotTerminal(pane));
        }
        let new = Pane {
            id: PaneId::new(),
            title: tab.panes[index].title.clone(),
            content: PaneContent::Terminal { session: None },
            proxy: false,
        };
        let id = new.id;
        tab.layout.replace(pane, id);
        tab.panes[index] = new;
        if tab.zoomed == Some(pane) {
            tab.zoomed = Some(id);
        }
        if let Some(window) = &mut tab.window {
            window.replace(pane, id);
        }
        for previous in &mut self.window.focus_history {
            if *previous == pane {
                *previous = id;
            }
        }
        if self.window.active_pane == Some(pane) {
            self.window.active_pane = Some(id);
        }
        Ok(id)
    }

    pub fn renew_ended_terminal(
        &mut self,
        pane: PaneId,
        usable: impl FnOnce(&std::path::Path) -> bool,
    ) -> Result<PaneId, AppError> {
        let directory = self
            .starting_directories
            .get(&pane)
            .filter(|directory| usable(directory.as_path()))
            .cloned();
        let proxy = self.pane(pane).map(|pane| pane.proxy);
        let command = self.startup_commands.get(&pane).cloned();
        let resume = self
            .pane_session(pane)
            .map(|(_, session)| session)
            .or_else(|| self.resume_sources.get(&pane).copied());
        let id = self.restart_terminal(pane)?;
        if let Some(command) = command {
            self.startup_commands.insert(id, command);
        }
        if let Some(session) = resume {
            self.resume_sources.insert(id, session);
        }
        if let Some(directory) = directory {
            self.starting_directories.insert(id, directory);
        }
        if let Some(proxy) = proxy {
            self.starting_proxies.insert(id, proxy);
        }
        Ok(id)
    }

    pub fn resume_source(&self, pane: PaneId) -> Option<SessionId> {
        self.resume_sources.get(&pane).copied()
    }

    pub fn starts_outside_project(&self, pane: PaneId) -> bool {
        self.starting_directories
            .get(&pane)
            .zip(self.pane_project(pane))
            .is_some_and(|(directory, project)| directory.as_path() != project.directory)
    }

    pub fn remember_directory(
        &mut self,
        pane: PaneId,
        directory: &muxy_protocol::ServerPath,
    ) -> bool {
        if !directory.is_absolute()
            || self.pane_tab(pane).is_none()
            || self.starting_directories.get(&pane) == Some(directory)
        {
            return false;
        }
        self.starting_directories.insert(pane, directory.clone());
        true
    }

    pub fn set_pane_proxy(&mut self, pane: PaneId, proxy: bool) -> Result<(), AppError> {
        self.pane_mut(pane)?.proxy = proxy;
        Ok(())
    }

    pub fn move_pane(
        &mut self,
        pane: PaneId,
        target: PaneId,
        edge: Option<Direction>,
    ) -> Result<(), AppError> {
        let tab = self.pane_tab_mut(pane)?;
        let layout = tab
            .layout
            .moved(pane, target, edge)
            .ok_or_else(|| AppError::InvalidState("invalid pane drop".into()))?;
        tab.layout = layout;
        tab.zoomed = None;
        self.focus_pane(pane)
    }

    pub fn dock_pane(
        &mut self,
        pane: PaneId,
        anchor: PaneId,
        edge: Direction,
        level: usize,
    ) -> Result<(), AppError> {
        let tab = self.pane_tab_mut(pane)?;
        let layout = tab
            .layout
            .docked(pane, anchor, edge, level)
            .ok_or_else(|| AppError::InvalidState("invalid pane dock".into()))?;
        tab.layout = layout;
        tab.zoomed = None;
        self.focus_pane(pane)
    }

    pub fn focus_pane(&mut self, pane: PaneId) -> Result<(), AppError> {
        let tab = self.pane_tab_mut(pane)?;
        if tab.zoomed.is_some() {
            tab.zoomed = Some(pane);
        }
        if let Some(window) = &mut tab.window {
            window.activate(Some(pane));
            return Ok(());
        }
        let tab = tab.id;
        let project = self
            .projects
            .iter()
            .find(|project| project.tabs.iter().any(|item| item.id == tab))
            .ok_or(AppError::UnknownPane(pane))?
            .id;
        self.window.current_project = Some(project);
        self.window.selected_tab.insert(project, tab);
        self.window.activate(Some(pane));
        self.sync_groups(project);
        Ok(())
    }

    pub fn toggle_zoom(&mut self, pane: PaneId) -> Result<(), AppError> {
        self.focus_pane(pane)?;
        let tab = self.pane_tab_mut(pane)?;
        tab.zoomed = if tab.zoomed == Some(pane) {
            None
        } else {
            Some(pane)
        };
        Ok(())
    }

    pub fn neighbor(&self, pane: PaneId, direction: Direction) -> Option<PaneId> {
        self.projects
            .iter()
            .flat_map(|project| &project.tabs)
            .find(|tab| tab.layout.contains(pane))?
            .layout
            .neighbor(pane, direction)
    }

    pub fn set_ratio(&mut self, tab: TabId, path: &[Branch], ratio: f32) -> Result<(), AppError> {
        self.tab_mut(tab)?.layout.set_ratio(path, ratio)
    }

    pub fn resize_pane(
        &mut self,
        pane: PaneId,
        direction: Direction,
        step: f32,
    ) -> Result<bool, AppError> {
        let tab = self.pane_tab_mut(pane)?;
        Ok(tab.zoomed.is_none() && tab.layout.resize(pane, direction, step))
    }

    pub fn can_resize_pane(&self, pane: PaneId, direction: Direction, step: f32) -> bool {
        self.projects
            .iter()
            .flat_map(|project| &project.tabs)
            .find(|tab| tab.layout.contains(pane))
            .is_some_and(|tab| {
                tab.zoomed.is_none() && tab.layout.clone().resize(pane, direction, step)
            })
    }

    pub fn equalize_splits(&mut self, pane: PaneId) -> Result<(), AppError> {
        let tab = self.pane_tab_mut(pane)?;
        tab.layout = tab
            .layout
            .equalized()
            .ok_or_else(|| AppError::InvalidState("layout has an empty split".into()))?;
        Ok(())
    }

    pub(crate) fn tab_mut(&mut self, id: TabId) -> Result<&mut Tab, AppError> {
        let project = self
            .projects
            .iter_mut()
            .find(|project| project.tabs.iter().any(|tab| tab.id == id))
            .ok_or_else(|| AppError::InvalidState("unknown tab".into()))?;
        project.require_available()?;
        project
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| AppError::InvalidState("unknown tab".into()))
    }

    pub(crate) fn pane_tab_mut(&mut self, id: PaneId) -> Result<&mut Tab, AppError> {
        let project = self
            .projects
            .iter_mut()
            .find(|project| project.tabs.iter().any(|tab| tab.layout.contains(id)))
            .ok_or(AppError::UnknownPane(id))?;
        project.require_available()?;
        project
            .tabs
            .iter_mut()
            .find(|tab| tab.layout.contains(id))
            .ok_or(AppError::UnknownPane(id))
    }

    pub fn select_tab(&mut self, project: ProjectId, tab: TabId) -> Result<(), AppError> {
        self.project_mut(project)?.require_available()?;
        let Some(target) = self
            .project_mut(project)?
            .tabs
            .iter()
            .find(|item| item.id == tab)
        else {
            return Err(AppError::UnknownTab { project, tab });
        };
        if target.detached() {
            return Err(AppError::InvalidState(
                "the tab shows in a window of its own".into(),
            ));
        }
        self.window.selected_tab.insert(project, tab);
        self.window.current_project = Some(project);
        self.focus_selected_tab();
        self.sync_groups(project);
        Ok(())
    }

    pub(crate) fn focus_selected_tab(&mut self) {
        let selected = self
            .window
            .current_project
            .and_then(|project| self.window.selected_tab.get(&project));
        let tab = self
            .current_project()
            .and_then(|project| project.tabs.iter().find(|tab| Some(&tab.id) == selected));
        let pane = tab.and_then(|tab| {
            self.window
                .active_pane
                .filter(|pane| tab.layout.contains(*pane))
                .or(tab.zoomed)
                .or_else(|| {
                    self.window
                        .focus_history
                        .iter()
                        .rev()
                        .copied()
                        .find(|pane| tab.layout.contains(*pane))
                })
                .or_else(|| tab.layout.leaves().first().copied())
        });
        self.window.activate(pane);
    }

    pub fn shown_pane(&self, tab: &Tab) -> Option<PaneId> {
        if let Some(pane) = tab
            .window
            .as_ref()
            .and_then(crate::TabWindow::active_pane)
            .filter(|pane| tab.layout.contains(*pane))
        {
            return Some(pane);
        }
        self.window
            .active_pane
            .into_iter()
            .chain(self.window.focus_history.iter().rev().copied())
            .find(|pane| tab.layout.contains(*pane))
    }

    pub fn move_tab(&mut self, project: ProjectId, from: usize, to: usize) -> Result<(), AppError> {
        self.project_mut(project)?.require_available()?;
        let tabs = &mut self.project_mut(project)?.tabs;
        for index in [from, to] {
            if index >= tabs.len() {
                return Err(AppError::InvalidTabIndex {
                    index,
                    len: tabs.len(),
                });
            }
        }
        let boundary = tabs.iter().take_while(|tab| tab.pinned).count();
        let to = if tabs[from].pinned {
            to.min(boundary.saturating_sub(1))
        } else {
            to.max(boundary)
        };
        let tab = tabs.remove(from);
        tabs.insert(to, tab);
        self.sync_groups(project);
        Ok(())
    }

    pub fn move_visible_tab(
        &mut self,
        project: ProjectId,
        from: TabId,
        to: TabId,
        visible: &[TabId],
    ) -> Result<(), AppError> {
        let id = project;
        let project = self.project_mut(project)?;
        project.require_available()?;
        let tabs = &mut project.tabs;
        let Some(pinned) = tabs.iter().find(|tab| tab.id == from).map(|tab| tab.pinned) else {
            return Ok(());
        };
        let indices: Vec<_> = tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.pinned == pinned && visible.contains(&tab.id))
            .map(|(index, _)| index)
            .collect();
        let positions = (
            indices.iter().position(|index| tabs[*index].id == from),
            indices.iter().position(|index| tabs[*index].id == to),
        );
        let (Some(from), Some(to)) = positions else {
            return Ok(());
        };
        if from < to {
            for pair in indices[from..=to].windows(2) {
                tabs.swap(pair[0], pair[1]);
            }
        } else {
            for pair in indices[to..=from].windows(2).rev() {
                tabs.swap(pair[0], pair[1]);
            }
        }
        self.sync_groups(id);
        Ok(())
    }

    pub fn set_pane_session(
        &mut self,
        pane: PaneId,
        session: Option<SessionId>,
    ) -> Result<(), AppError> {
        match &mut self.pane_mut(pane)?.content {
            PaneContent::Terminal { session: current } => {
                *current = session;
                if session.is_some() {
                    self.resume_sources.remove(&pane);
                }
                Ok(())
            }
            PaneContent::Settings
            | PaneContent::Webview(_)
            | PaneContent::Browser(_)
            | PaneContent::Servers => Err(AppError::NotTerminal(pane)),
        }
    }

    pub fn set_pane_title(
        &mut self,
        pane: PaneId,
        title: impl Into<String>,
    ) -> Result<(), AppError> {
        let pane = self.pane_mut(pane)?;
        let title = title.into();
        pane.title = if matches!(pane.content, PaneContent::Terminal { .. }) {
            crate::title::sanitize_or_default(&title)
        } else {
            title
        };
        Ok(())
    }

    pub fn set_window_bounds(&mut self, bounds: Option<WindowBounds>) -> Result<(), AppError> {
        if let Some(bounds) = bounds {
            bounds.validate()?;
        }
        self.window.bounds = bounds;
        Ok(())
    }

    pub(crate) fn project_mut(&mut self, id: ProjectId) -> Result<&mut Project, AppError> {
        self.projects
            .iter_mut()
            .find(|project| project.id == id)
            .ok_or(AppError::UnknownProject(id))
    }

    pub(crate) fn pane_mut(&mut self, id: PaneId) -> Result<&mut Pane, AppError> {
        self.projects
            .iter_mut()
            .flat_map(|project| &mut project.tabs)
            .flat_map(|tab| &mut tab.panes)
            .chain(self.quick_terminal.iter_mut())
            .find(|pane| pane.id == id)
            .ok_or(AppError::UnknownPane(id))
    }

    pub(crate) fn validate(&self) -> Result<(), AppError> {
        let mut projects = HashSet::new();
        for project in &self.projects {
            if !projects.insert(project.id) {
                return Err(AppError::InvalidState(format!(
                    "duplicate project ID {}",
                    project.id
                )));
            }
            project
                .descriptor()
                .validate()
                .map_err(|_| AppError::InvalidState("invalid project metadata".into()))?;
            if let Some(parent) = project.parent_id
                && self
                    .project(parent)
                    .is_none_or(|parent| parent.kind.is_some() || parent.parent_id.is_some())
            {
                return Err(AppError::InvalidState("invalid project parent".into()));
            }
        }
        let mut tabs = HashSet::new();
        let mut panes = HashSet::new();
        let mut windows = HashSet::new();
        for tab in self.projects.iter().flat_map(|project| &project.tabs) {
            if let Some(window) = &tab.window {
                if !windows.insert(window.id) {
                    return Err(AppError::InvalidState("duplicate tab window".into()));
                }
                if let Some(bounds) = window.bounds {
                    bounds.validate()?;
                }
            }
            if !tabs.insert(tab.id) {
                return Err(AppError::InvalidState(format!(
                    "duplicate tab ID {}",
                    tab.id
                )));
            }
            tab.validate()?;
            for pane in &tab.panes {
                if !panes.insert(pane.id) {
                    return Err(AppError::InvalidState(format!(
                        "duplicate pane ID {}",
                        pane.id
                    )));
                }
            }
        }

        for project in &self.projects {
            if let Some(selected) = self.window.selected_tab.get(&project.id)
                && project
                    .tabs
                    .iter()
                    .any(|tab| tab.id == *selected && tab.detached())
            {
                return Err(AppError::InvalidState(
                    "a tab in its own window can't be selected".into(),
                ));
            }
            if let Some(groups) = &project.groups {
                let order: Vec<_> = project.listed_tabs().map(|tab| tab.id).collect();
                groups.validate(&order, self.window.selected_tab.get(&project.id).copied())?;
            }
        }

        if let Some(pane) = &self.quick_terminal
            && (!panes.insert(pane.id) || !matches!(pane.content, PaneContent::Terminal { .. }))
        {
            return Err(AppError::InvalidState("invalid Quick Terminal pane".into()));
        }
        if let Some(active) = self.window.active_pane {
            let selected = self
                .window
                .current_project
                .and_then(|project| self.window.selected_tab.get(&project));
            if !self.current_project().is_some_and(|project| {
                project
                    .tabs
                    .iter()
                    .any(|tab| Some(&tab.id) == selected && tab.layout.contains(active))
            }) {
                return Err(AppError::InvalidState(
                    "window active pane must belong to the selected tab".into(),
                ));
            }
        }
        if let Some(bounds) = self.window.bounds {
            bounds.validate()?;
        }
        Ok(())
    }
}
