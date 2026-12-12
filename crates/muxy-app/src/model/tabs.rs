use std::collections::{HashSet, VecDeque};
use std::path::Path;

use gpui::{Context, Pixels, Point, Window};
use muxy_app_core::{
    AppError, AppState, PaneId, ProjectId, ProjectStatus, ServerId, Tab, TabCloseScope, TabId,
    TabSide,
};

use super::dialogs::DialogId;
use super::{AppModel, ConnectionState, Quitting};
use crate::views::tab_strip::TabDrop;

enum EmptyRemoval {
    Sent(ProjectId),
    Prompt {
        project: ProjectId,
        dialog: DialogId,
    },
    BatchPrompt {
        dialog: DialogId,
    },
}

impl EmptyRemoval {
    fn project(&self) -> Option<ProjectId> {
        match *self {
            Self::Sent(project) | Self::Prompt { project, .. } => Some(project),
            Self::BatchPrompt { .. } => None,
        }
    }

    fn dialog(&self) -> Option<DialogId> {
        match *self {
            Self::Sent(_) => None,
            Self::Prompt { dialog, .. } | Self::BatchPrompt { dialog } => Some(dialog),
        }
    }
}

#[derive(Clone, Copy)]
struct QueuedRemoval {
    project: ProjectId,
    confirmed: bool,
}

#[derive(Default)]
pub(super) struct EmptyProjectCleanup {
    sweep: VecDeque<ProjectId>,
    sweep_confirmed: bool,
    queued: VecDeque<QueuedRemoval>,
    active: Option<EmptyRemoval>,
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
    pub(super) fn forget_reopened(&mut self, state: &AppState) -> (bool, Option<DialogId>) {
        if self.queued.is_empty()
            && self.sweep.is_empty()
            && !matches!(self.active, Some(EmptyRemoval::Prompt { .. }))
        {
            return (false, None);
        }
        let occupied = occupied_roots(state);
        let queued = self.queued.len();
        let candidates = self.sweep.len();
        self.queued.retain(|item| !occupied.contains(&item.project));
        self.sweep.retain(|project| !occupied.contains(project));
        let sweep_changed = candidates != self.sweep.len();
        let dialog = self
            .active
            .take_if(|active| match active {
                EmptyRemoval::Sent(_) => false,
                EmptyRemoval::Prompt { project, .. } => occupied.contains(project),
                EmptyRemoval::BatchPrompt { .. } => sweep_changed,
            })
            .and_then(|active| active.dialog());
        let resume = sweep_changed || queued != self.queued.len() || dialog.is_some();
        (resume, dialog)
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
            self.reveal_server(server, cx);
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

    pub(super) fn closing_last_tab(&self) -> Option<(ProjectId, TabId)> {
        let request = self.close_request.as_ref()?;
        if !self.settings.projects.remove_on_last_tab
            || request.restart.is_some()
            || (request.behavior == muxy_app_core::settings::CloseBehavior::Detach
                && request.panes.iter().any(|pane| self.is_terminal(*pane)))
        {
            return None;
        }
        let project = self.tab_project(request.tab)?;
        let root = project.parent_id.unwrap_or(project.id);
        self.project_empty_after_closing(root, &request.panes)
            .then_some((root, request.tab))
    }

    pub(super) fn project_emptied(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if self.project_empty_after_closing(project, &[]) {
            self.remove_empty_project(project, None, cx);
        }
    }

    pub(super) fn queued_for_removal(&self, server: ServerId, root: ProjectId) -> bool {
        self.servers.get(server).is_some_and(|runtime| {
            runtime.catalog.empty_cleanup.queued.iter().any(|item| {
                item.project == root
                    && (item.confirmed || !self.settings.projects.confirm_empty_project_removal)
            })
        }) && !self.has_pending_outbound_move(server, root)
            && self.state.empty_after_closing(root, &[])
    }

    fn can_remove_empty_projects(&self, server: ServerId) -> bool {
        self.settings.projects.remove_on_last_tab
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

    pub(super) fn update_empty_project_cleanup(&mut self, cx: &mut Context<Self>) {
        let occupied = occupied_roots(&self.state);
        for server in self.servers.ids() {
            self.cancel_empty_project_cleanup(server, cx);
            if self.can_remove_empty_projects(server)
                && let Some(runtime) = self.servers.get_mut(server)
            {
                runtime.catalog.empty_cleanup.sweep = self
                    .state
                    .projects()
                    .iter()
                    .filter(|p| {
                        p.server_id == server && p.parent_id.is_none() && !occupied.contains(&p.id)
                    })
                    .map(|p| p.id)
                    .collect();
                runtime.catalog.empty_cleanup.sweep_confirmed = false;
                self.resume_empty_project_cleanup(server, cx);
            }
        }
    }

    pub(super) fn cancel_empty_project_cleanup(
        &mut self,
        server: ServerId,
        cx: &mut Context<Self>,
    ) {
        if let Some(runtime) = self.servers.get_mut(server)
            && let Some(dialog) = std::mem::take(&mut runtime.catalog.empty_cleanup)
                .active
                .and_then(|active| active.dialog())
        {
            self.dismiss_dialog(dialog, cx);
        }
        if self.close_request.as_ref().is_some_and(|request| {
            request.confirming_empty_project
                && self
                    .tab_project(request.tab)
                    .is_some_and(|project| project.server_id == server)
        }) && let Some(request) = self.close_request.take()
            && let Some(dialog) = request.dialog
        {
            self.dismiss_dialog(dialog, cx);
        }
    }

    pub(super) fn sync_removal_selection(&mut self, cx: &mut Context<Self>) {
        let previous = self.state.current_project_id();
        self.sync_configured_project();
        if previous != self.state.current_project_id() {
            self.record_location();
            self.sync_visible(cx);
            self.focus_owner.request_active_pane();
        }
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
            if self
                .servers
                .get(server)
                .is_none_or(|runtime| runtime.catalog.empty_cleanup.active.is_some())
            {
                return;
            }
            let ready = self.servers.get(server).and_then(|runtime| {
                runtime
                    .catalog
                    .empty_cleanup
                    .queued
                    .iter()
                    .position(|item| !self.has_pending_outbound_move(server, item.project))
            });
            if let Some(index) = ready
                && let Some(next) = self
                    .servers
                    .get_mut(server)
                    .and_then(|runtime| runtime.catalog.empty_cleanup.queued.remove(index))
            {
                if self.advance_queued_empty_removal(server, next, cx) {
                    return;
                }
                continue;
            }
            if !self.advance_sweep_empty_removal(server, cx) {
                return;
            }
        }
    }

    fn advance_queued_empty_removal(
        &mut self,
        server: ServerId,
        next: QueuedRemoval,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.state.empty_after_closing(next.project, &[]) {
            return false;
        }
        let removal = if next.confirmed || !self.settings.projects.confirm_empty_project_removal {
            self.send_empty_project_removal(server, next.project, cx)
                .then_some(EmptyRemoval::Sent(next.project))
        } else {
            self.prompt_single_empty_removal(server, next.project, cx)
                .map(|dialog| EmptyRemoval::Prompt {
                    project: next.project,
                    dialog,
                })
        };
        if let Some(removal) = removal
            && let Some(runtime) = self.servers.get_mut(server)
        {
            runtime.catalog.empty_cleanup.active = Some(removal);
            return true;
        }
        false
    }

    fn advance_sweep_empty_removal(&mut self, server: ServerId, cx: &mut Context<Self>) -> bool {
        let Some(runtime) = self.servers.get(server) else {
            return false;
        };
        let retained: VecDeque<_> = runtime
            .catalog
            .empty_cleanup
            .sweep
            .iter()
            .copied()
            .filter(|project| self.state.empty_after_closing(*project, &[]))
            .collect();
        let ready: Vec<_> = retained
            .iter()
            .copied()
            .filter(|project| !self.has_pending_outbound_move(server, *project))
            .collect();
        let Some(runtime) = self.servers.get_mut(server) else {
            return false;
        };
        runtime.catalog.empty_cleanup.sweep = retained;
        if runtime.catalog.empty_cleanup.sweep.is_empty() {
            runtime.catalog.empty_cleanup.sweep_confirmed = false;
            return false;
        }
        if ready.is_empty() {
            return false;
        }
        if self.settings.projects.confirm_empty_project_removal {
            let project = ready[0];
            runtime
                .catalog
                .empty_cleanup
                .sweep
                .retain(|id| *id != project);
            if let Some(dialog) = self.prompt_single_empty_removal(server, project, cx)
                && let Some(runtime) = self.servers.get_mut(server)
            {
                runtime.catalog.empty_cleanup.active =
                    Some(EmptyRemoval::Prompt { project, dialog });
                return false;
            }
            return true;
        }
        if !runtime.catalog.empty_cleanup.sweep_confirmed {
            if ready.len() == 1 && runtime.catalog.empty_cleanup.sweep.len() == 1 {
                let project = ready[0];
                runtime
                    .catalog
                    .empty_cleanup
                    .sweep
                    .retain(|id| *id != project);
                if let Some(dialog) = self.prompt_single_empty_removal(server, project, cx)
                    && let Some(runtime) = self.servers.get_mut(server)
                {
                    runtime.catalog.empty_cleanup.active =
                        Some(EmptyRemoval::Prompt { project, dialog });
                    return false;
                }
                return true;
            }
            if ready.len() < runtime.catalog.empty_cleanup.sweep.len() {
                return false;
            }
            let count = ready.len();
            let dialog = self.prompt_batch_empty_removal(server, count, cx);
            if let Some(runtime) = self.servers.get_mut(server) {
                runtime.catalog.empty_cleanup.active = Some(EmptyRemoval::BatchPrompt { dialog });
            }
            return false;
        }
        let project = ready[0];
        runtime
            .catalog
            .empty_cleanup
            .sweep
            .retain(|id| *id != project);
        if self.send_empty_project_removal(server, project, cx)
            && let Some(runtime) = self.servers.get_mut(server)
        {
            runtime.catalog.empty_cleanup.active = Some(EmptyRemoval::Sent(project));
            return false;
        }
        true
    }

    pub(super) fn retire_cleanup_candidate(
        &mut self,
        server: ServerId,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) {
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        let cleanup = &mut runtime.catalog.empty_cleanup;
        cleanup.sweep.retain(|id| *id != project);
        cleanup.queued.retain(|item| item.project != project);
        if let Some(dialog) = cleanup
            .active
            .take_if(|active| active.project() == Some(project))
            .and_then(|active| active.dialog())
        {
            self.dismiss_dialog(dialog, cx);
        }
    }

    pub(super) fn finish_empty_project_cleanup(
        &mut self,
        server: ServerId,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) {
        self.retire_cleanup_candidate(server, project, cx);
        self.resume_empty_project_cleanup(server, cx);
    }

    fn enqueue_empty_project_removal(
        &mut self,
        server: ServerId,
        project: ProjectId,
        confirmed: bool,
        cx: &mut Context<Self>,
    ) {
        self.retire_cleanup_candidate(server, project, cx);
        if self.can_remove_empty_projects(server)
            && let Some(runtime) = self.servers.get_mut(server)
        {
            runtime
                .catalog
                .empty_cleanup
                .queued
                .push_back(QueuedRemoval { project, confirmed });
        }
        self.resume_empty_project_cleanup(server, cx);
    }

    pub(super) fn remove_empty_project(
        &mut self,
        project: ProjectId,
        closing: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.state.project_server(project) else {
            return;
        };
        let Some(tab) = closing else {
            self.enqueue_empty_project_removal(server, project, false, cx);
            return;
        };
        if !self.settings.projects.confirm_empty_project_removal
            || self.has_pending_outbound_move(server, project)
        {
            self.close_confirmed(cx);
            self.enqueue_empty_project_removal(server, project, false, cx);
            return;
        }
        let Some(record) = self.state.project(project) else {
            return;
        };
        let generation = self.generation(server);
        let name = record.name.clone();
        let location = self.server_message(server, &self.project_path_label(record));
        let window = self.window_for_tab(tab);
        self.retire_cleanup_candidate(server, project, cx);
        self.dismiss_overlay(cx);
        let dialog = self.ask_dialog(
            window,
            async move |parent, cx| {
                crate::views::confirm::prompt_remove_empty_project(parent, &name, &location, cx)
                    .await
            },
            move |model, answer, cx| {
                let confirmed = answer.unwrap_or_else(|error| {
                    model.fail(
                        muxy_ui::tr!("Could not show confirmation: %@", error).to_string(),
                        cx,
                    );
                    false
                });
                let Some(request) = model
                    .close_request
                    .as_ref()
                    .filter(|request| request.tab == tab && request.confirming_empty_project)
                else {
                    return;
                };
                if !confirmed {
                    model.close_request = None;
                    model.resume_empty_project_cleanup(server, cx);
                    return;
                }
                let empties = model.state.empty_after_closing(project, &request.panes);
                model.close_confirmed(cx);
                if model.generation(server) == generation {
                    if empties {
                        model.enqueue_empty_project_removal(server, project, true, cx);
                    } else {
                        model.resume_empty_project_cleanup(server, cx);
                    }
                }
            },
            cx,
        );
        if let Some(request) = &mut self.close_request {
            request.dialog = Some(dialog);
            request.confirming_empty_project = true;
        }
    }

    fn prompt_single_empty_removal(
        &mut self,
        server: ServerId,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> Option<DialogId> {
        let record = self.state.project(project)?;
        let generation = self.generation(server);
        let name = record.name.clone();
        let location = self.server_message(server, &self.project_path_label(record));
        Some(self.ask_dialog(
            self.window,
            async move |parent, cx| {
                crate::views::confirm::prompt_remove_empty_project(parent, &name, &location, cx)
                    .await
            },
            move |model, answer, cx| {
                let confirmed = answer.unwrap_or_else(|error| {
                    model.fail(
                        muxy_ui::tr!("Could not show confirmation: %@", error).to_string(),
                        cx,
                    );
                    false
                });
                if model.generation(server) != generation {
                    return;
                }
                if confirmed && model.send_empty_project_removal(server, project, cx) {
                    if let Some(runtime) = model.servers.get_mut(server) {
                        runtime.catalog.empty_cleanup.active = Some(EmptyRemoval::Sent(project));
                    }
                    model.sync_removal_selection(cx);
                    return;
                }
                model.finish_empty_project_cleanup(server, project, cx);
            },
            cx,
        ))
    }

    fn prompt_batch_empty_removal(
        &mut self,
        server: ServerId,
        count: usize,
        cx: &mut Context<Self>,
    ) -> DialogId {
        let generation = self.generation(server);
        let server_name = self.server_name(server).map(str::to_owned);
        self.ask_dialog(
            self.window,
            async move |parent, cx| {
                crate::views::confirm::prompt_remove_empty_projects(
                    parent,
                    count,
                    server_name.as_deref(),
                    cx,
                )
                .await
            },
            move |model, answer, cx| {
                let confirmed = answer.unwrap_or_else(|error| {
                    model.fail(
                        muxy_ui::tr!("Could not show confirmation: %@", error).to_string(),
                        cx,
                    );
                    false
                });
                if model.generation(server) != generation {
                    return;
                }
                if let Some(runtime) = model.servers.get_mut(server) {
                    runtime.catalog.empty_cleanup.active = None;
                    if confirmed {
                        runtime.catalog.empty_cleanup.sweep_confirmed = true;
                    } else {
                        runtime.catalog.empty_cleanup.sweep.clear();
                        runtime.catalog.empty_cleanup.sweep_confirmed = false;
                    }
                }
                model.resume_empty_project_cleanup(server, cx);
            },
            cx,
        )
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
