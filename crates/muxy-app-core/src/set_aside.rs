use std::collections::{BTreeMap, HashSet};

use muxy_protocol::{CatalogPage, ServerIdentity};
use serde::{Deserialize, Serialize};

use crate::servers::ServerState;
use crate::{AppError, AppState, Project, ProjectId, ServerId, TabId, WorkspaceId};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SetAsideView {
    server: ServerState,
    projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    selected_tabs: BTreeMap<ProjectId, TabId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    workspaces: Vec<(WorkspaceId, ProjectId)>,
}

impl SetAsideView {
    pub(crate) fn projects_mut(&mut self) -> std::slice::IterMut<'_, Project> {
        self.projects.iter_mut()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalCatalog {
    Applied,
    Fresh,
    Restored,
}

impl AppState {
    pub fn apply_provisional_catalog(
        &mut self,
        server: ServerId,
        page: &CatalogPage,
    ) -> Result<(), AppError> {
        if self
            .set_aside
            .as_ref()
            .is_some_and(|view| view.server.identity == Some(page.server))
        {
            return Err(AppError::DuplicateServer {
                server,
                existing: ServerId::local(),
            });
        }
        self.apply_catalog(server, page)?;
        self.servers.entry(server).or_default().provisional = true;
        Ok(())
    }

    pub fn provisional_alias(&self, identity: ServerIdentity) -> Option<ServerId> {
        self.servers.iter().find_map(|(&id, state)| {
            (state.provisional && !id.is_local() && state.identity == Some(identity)).then_some(id)
        })
    }

    pub fn apply_local_catalog(
        &mut self,
        page: &CatalogPage,
        kept_catalog: bool,
    ) -> Result<LocalCatalog, AppError> {
        let local = ServerId::local();
        if self
            .server_identity(local)
            .is_none_or(|known| known == page.server)
        {
            self.confirm_local_catalog(page)?;
            if !kept_catalog {
                self.set_aside = None;
            }
            return Ok(LocalCatalog::Applied);
        }
        let mut next = self.clone();
        let previous = next.take_local_view();
        let outcome = match next.set_aside.take() {
            Some(view) if view.server.identity == Some(page.server) => {
                next.put_back(view);
                next.remove_saved_devices_panes()?;
                LocalCatalog::Restored
            }
            _ => {
                if let Some(alias) = next.provisional_alias(page.server) {
                    next.adopt_local_alias(alias);
                }
                LocalCatalog::Fresh
            }
        };
        next.set_aside = kept_catalog.then_some(previous);
        next.confirm_local_catalog(page)?;
        *self = next;
        Ok(outcome)
    }

    fn confirm_local_catalog(&mut self, page: &CatalogPage) -> Result<(), AppError> {
        self.apply_catalog(ServerId::local(), page)?;
        for server in self.servers.values_mut() {
            server.provisional = false;
        }
        Ok(())
    }

    fn adopt_local_alias(&mut self, alias: ServerId) {
        let local = ServerId::local();
        if let Some(server) = self.servers.remove(&alias) {
            self.servers.insert(local, server);
        }
        for project in &mut self.projects {
            if project.server_id == alias {
                project.server_id = local;
            }
        }
        for removed in &mut self.removed_projects {
            if removed.server_id == alias {
                removed.server_id = local;
            }
        }
        for moved in &mut self.session_moves {
            if moved.server == alias {
                moved.server = local;
            }
        }
    }

    fn take_local_view(&mut self) -> SetAsideView {
        let local = ServerId::local();
        let (projects, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.projects)
            .into_iter()
            .partition(|project| project.server_id == local);
        self.projects = kept;
        let ids: HashSet<_> = projects.iter().map(|project| project.id).collect();
        let selected_tabs = ids
            .iter()
            .filter_map(|id| Some((*id, self.window.selected_tab.remove(id)?)))
            .collect();
        let workspaces = self
            .workspaces
            .iter()
            .flat_map(|workspace| {
                workspace
                    .projects
                    .iter()
                    .filter(|project| ids.contains(project))
                    .map(|project| (workspace.id, *project))
            })
            .collect();
        SetAsideView {
            server: self.servers.remove(&local).unwrap_or_default(),
            projects,
            selected_tabs,
            workspaces,
        }
    }

    fn put_back(&mut self, view: SetAsideView) {
        self.projects.splice(0..0, view.projects);
        self.window.selected_tab.extend(view.selected_tabs);
        for (workspace, project) in view.workspaces {
            if let Some(workspace) = self
                .workspaces
                .iter_mut()
                .find(|candidate| candidate.id == workspace)
            {
                workspace.projects.insert(project);
            }
        }
        self.servers.insert(ServerId::local(), view.server);
    }
}
