use std::collections::{HashSet, VecDeque};
use std::path::Path;

use gpui::{Context, Pixels, Point, Window};
use muxy_app_core::{
    AppError, AppState, PaneId, ProjectId, ProjectStatus, ServerId, Tab, TabCloseScope, TabId,
    TabSide,
};

use super::{AppModel, ConnectionState, Quitting};
use crate::views::tab_strip::TabDrop;

#[derive(Default)]
pub(super) struct EmptyProjectCleanup {
    queued: VecDeque<ProjectId>,
    active: Option<ProjectId>,
}

pub(super) fn occupied_roots(state: &AppState) -> HashSet<ProjectId> {
    let mut roots: HashSet<ProjectId> = state
        .projects()
        .iter()
        .filter(|project| !project.tabs.is_empty())
        .map(|project| project.parent_id.unwrap_or(project.id))
        .collect();
    if let Some(project) = state
        .quick_terminal()
        .and_then(|pane| state.pane_project(pane.id))
    {
        roots.insert(project.parent_id.unwrap_or(project.id));
    }
    roots
}

impl EmptyProjectCleanup {
    pub(super) fn sending(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn drop_unsent(&mut self) {
        self.queued.clear();
    }

    pub(super) fn forget_reopened(&mut self, state: &AppState) -> bool {
        if self.queued.is_empty() {
            return false;
        }
        let occupied = occupied_roots(state);
        let queued = self.queued.len();
        self.queued.retain(|project| !occupied.contains(project));
        queued != self.queued.len()
    }
}

pub(crate) struct OpenTerminal<'a> {
    pub(crate) project: ProjectId,
    pub(crate) title: Option<&'a str>,
    pub(crate) command: Option<&'a str>,
    pub(crate) directory: Option<&'a Path>,
}

impl AppModel {
    pub(crate) fn open_terminal(
        &mut self,
        OpenTerminal {
            project,
            title,
            command,
            directory,
        }: OpenTerminal<'_>,
        cx: &mut Context<Self>,
    ) -> Result<Option<(TabId, PaneId)>, String> {
        if let Some(server) = self.state.project_server(project) {
            self.reveal_server(server, cx);
        }
        let opened = self.transact(
            |state| {
                let tab = state
                    .open_terminal_tab(project)
                    .map_err(|error| error.to_string())?;
                let pane = state
                    .window()
                    .active_pane
                    .ok_or_else(|| "could not create tab".to_owned())?;
                if let Some(title) = title {
                    state
                        .set_tab_title(tab, Some(title.into()))
                        .map_err(|error| error.to_string())?;
                }
                state.plan_creation(pane, directory, None);
                if let Some(command) = command {
                    state
                        .set_startup_command(pane, command)
                        .map_err(|error| error.to_string())?;
                }
                Ok::<_, String>((tab, pane))
            },
            cx,
        )?;
        if opened.is_some()
            && let Some(server) = self
                .state
                .current_project()
                .map(|project| project.server_id)
        {
            self.changed(cx);
            self.focus_owner.request_active_pane();
            if self.connection(server) == ConnectionState::Disconnected {
                self.connect_server(server, cx);
            }
        }
        Ok(opened)
    }

    pub(crate) fn apply_layout_drop(
        &mut self,
        intent: crate::views::splits::drag::DropIntent,
        cx: &mut Context<Self>,
    ) {
        if self.close_request.is_some() {
            return;
        }
        if self.edit_tab(
            |state| match intent.target {
                crate::views::splits::drag::DropTarget::Swap(target) => {
                    state.move_pane(intent.source, target, None)
                }
                crate::views::splits::drag::DropTarget::Dock { pane, edge, level } => {
                    state.dock_pane(intent.source, pane, edge, level)
                }
            },
            cx,
        ) {
            self.changed(cx);
            self.focus_owner.request_active_pane();
        }
    }

    pub(crate) fn drop_tab(
        &mut self,
        tab: TabId,
        drop: TabDrop,
        previous: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        if self.close_request.is_some() {
            return;
        }
        let Some(project) = self.tab_project(tab).map(|project| project.id) else {
            return;
        };
        if self.edit_tab(
            |state| {
                match drop {
                    TabDrop::Split { beside, edge } => {
                        state.split_tab(tab, beside, edge)?;
                    }
                    TabDrop::Into { group, before } => {
                        state.move_tab_to_group(tab, group, before)?;
                    }
                }
                if let Some(previous) = previous.filter(|previous| {
                    state
                        .project(project)
                        .is_some_and(|project| !project.group_tabs(tab).contains(previous))
                }) {
                    state.select_tab(project, previous)?;
                    state.select_tab(project, tab)?;
                }
                Ok(())
            },
            cx,
        ) {
            self.changed(cx);
            self.focus_owner.request_active_pane();
        }
    }

    pub(crate) fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tab_project(id)?.tabs.iter().find(|tab| tab.id == id)
    }

    pub(crate) fn edit_tab(
        &mut self,
        edit: impl FnOnce(&mut AppState) -> Result<(), AppError>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.quitting != Quitting::Idle {
            return false;
        }
        match self.transact(edit, cx) {
            Ok(Some(())) => {}
            Ok(None) => return false,
            Err(error) => {
                self.fail(error.to_string(), cx);
                return false;
            }
        }
        cx.notify();
        true
    }

    pub(crate) fn new_tab_adjacent(
        &mut self,
        anchor: TabId,
        side: TabSide,
        cx: &mut Context<Self>,
    ) {
        let Some((project, project_server)) = self
            .tab_project(anchor)
            .map(|project| (project.id, project.server_id))
        else {
            return;
        };
        let directory = self.new_tab_directory(project, cx);
        if self.edit_tab(
            |state| {
                state.open_terminal_tab_adjacent(project, anchor, side)?;
                if let Some(pane) = state.window().active_pane {
                    state.plan_creation(pane, directory.as_deref(), None);
                }
                Ok(())
            },
            cx,
        ) {
            self.changed(cx);
            self.focus_owner.request_active_pane();
            if self.connection(project_server) == ConnectionState::Disconnected {
                self.connect_server(project_server, cx);
            }
        }
    }

    pub(crate) fn open_tab_menu(
        &mut self,
        id: TabId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self
            .tab_project(id)
            .filter(|project| project.status() == ProjectStatus::Available)
        else {
            return;
        };
        let destinations = self.move_destinations(project.id);
        let items = crate::views::tab_menu::items(project, id, &destinations);
        self.open_menu(items, position, window, cx);
    }

    pub(crate) fn move_destinations(
        &self,
        project: ProjectId,
    ) -> Vec<(ProjectId, gpui::SharedString)> {
        self.sidebar_projects()
            .into_iter()
            .chain(self.state.projects().iter())
            .filter(|candidate| {
                candidate.id != project
                    && candidate.status() == ProjectStatus::Available
                    && self.state.can_move_into(project, candidate.id)
            })
            .fold(Vec::new(), |mut found, candidate| {
                if !found.iter().any(|(id, _)| *id == candidate.id) {
                    found.push((candidate.id, candidate.name.clone().into()));
                }
                found
            })
    }

    pub(super) fn closing_last_tab(&self) -> Option<ProjectId> {
        let request = self.close_request.as_ref()?;
        if request.restart.is_some()
            || (request.behavior == muxy_app_core::settings::CloseBehavior::Detach
                && request.panes.iter().any(|pane| self.is_terminal(*pane)))
        {
            return None;
        }
        let project = self.tab_project(request.tab)?;
        let root = project.parent_id.unwrap_or(project.id);
        self.project_empty_after_closing(root, &request.panes)
            .then_some(root)
    }

    pub(super) fn project_emptied(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if self.project_empty_after_closing(project, &[]) {
            self.remove_empty_project(project, cx);
        }
    }

    pub(super) fn queued_for_removal(&self, server: ServerId, root: ProjectId) -> bool {
        self.servers
            .get(server)
            .is_some_and(|runtime| runtime.catalog.empty_cleanup.queued.contains(&root))
            && !self.has_pending_outbound_move(server, root)
            && self.state.empty_after_closing(root, &[])
    }

    fn can_remove_empty_projects(&self, server: ServerId) -> bool {
        self.appearance.layout == muxy_app_core::settings::AppLayout::TabFocused
            && !self.quitting()
            && self.servers.get(server).is_some_and(|runtime| {
                runtime.connection == ConnectionState::Ready
                    && runtime.catalog.identified
                    && runtime.catalog.restore.is_none()
            })
    }

    fn project_empty_after_closing(&self, root: ProjectId, closing: &[PaneId]) -> bool {
        self.state
            .project_server(root)
            .is_some_and(|server| self.can_remove_empty_projects(server))
            && self.state.empty_after_closing(root, closing)
    }

    pub(super) fn remove_empty_projects(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if !self.can_remove_empty_projects(server) {
            return;
        }
        let occupied = occupied_roots(&self.state);
        let empty: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|project| {
                project.server_id == server
                    && project.parent_id.is_none()
                    && !occupied.contains(&project.id)
            })
            .map(|project| project.id)
            .collect();
        if let Some(runtime) = self.servers.get_mut(server) {
            let queued = &mut runtime.catalog.empty_cleanup.queued;
            for project in empty {
                if !queued.contains(&project) {
                    queued.push_back(project);
                }
            }
        }
        self.resume_empty_project_cleanup(server, cx);
    }

    pub(super) fn cancel_empty_project_cleanup(&mut self, server: ServerId) {
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.catalog.empty_cleanup = EmptyProjectCleanup::default();
        }
    }

    pub(super) fn sync_removal_selection(&mut self, cx: &mut Context<Self>) {
        let previous = self.state.current_project_id();
        self.settle_selection(cx);
        if previous != self.state.current_project_id() {
            self.record_location();
            self.sync_visible(cx);
            self.focus_owner.request_active_pane();
        }
        self.quit_once_closed(cx);
        cx.notify();
    }

    pub(super) fn resume_empty_project_cleanup(
        &mut self,
        server: ServerId,
        cx: &mut Context<Self>,
    ) {
        self.advance_empty_project_cleanup(server, cx);
        self.sync_removal_selection(cx);
    }

    fn advance_empty_project_cleanup(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if !self.can_remove_empty_projects(server) || !self.state.project_intents(server).is_empty()
        {
            return;
        }
        loop {
            let Some(runtime) = self.servers.get(server) else {
                return;
            };
            if runtime.catalog.empty_cleanup.active.is_some() {
                return;
            }
            let ready = runtime
                .catalog
                .empty_cleanup
                .queued
                .iter()
                .position(|project| !self.has_pending_outbound_move(server, *project));
            let Some(project) = ready.and_then(|index| {
                self.servers
                    .get_mut(server)?
                    .catalog
                    .empty_cleanup
                    .queued
                    .remove(index)
            }) else {
                return;
            };
            if self.state.empty_after_closing(project, &[])
                && self.send_empty_project_removal(server, project, cx)
                && let Some(runtime) = self.servers.get_mut(server)
            {
                runtime.catalog.empty_cleanup.active = Some(project);
                return;
            }
        }
    }

    pub(super) fn retire_cleanup_candidate(&mut self, server: ServerId, project: ProjectId) {
        if let Some(runtime) = self.servers.get_mut(server) {
            let cleanup = &mut runtime.catalog.empty_cleanup;
            cleanup.queued.retain(|id| *id != project);
            cleanup.active.take_if(|active| *active == project);
        }
    }

    pub(super) fn finish_empty_project_cleanup(
        &mut self,
        server: ServerId,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) {
        self.retire_cleanup_candidate(server, project);
        self.resume_empty_project_cleanup(server, cx);
    }

    pub(super) fn remove_empty_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let Some(server) = self.state.project_server(project) else {
            return;
        };
        self.retire_cleanup_candidate(server, project);
        if self.can_remove_empty_projects(server)
            && let Some(runtime) = self.servers.get_mut(server)
        {
            runtime.catalog.empty_cleanup.queued.push_back(project);
        }
        self.resume_empty_project_cleanup(server, cx);
    }

    fn send_empty_project_removal(
        &mut self,
        server: ServerId,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.can_remove_empty_projects(server)
            && !self.has_pending_outbound_move(server, project)
            && let Some(intent) = self.state.begin_empty_project_removal(project)
        {
            let operation = intent.operation;
            if self.send(server, super::Work::MutateProject(intent), cx) {
                return true;
            }
            let _ = self
                .state
                .finish_empty_project_removal(server, operation, false);
        }
        false
    }

    pub(crate) fn close_tabs(
        &mut self,
        anchor: TabId,
        scope: TabCloseScope,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.tab_project(anchor) else {
            return;
        };
        let tabs = project.closable_tabs(anchor, scope);
        self.begin_close_tabs(tabs, None, None, cx);
    }
}
