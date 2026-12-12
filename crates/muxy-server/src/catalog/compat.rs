use super::{ProjectDescriptor, ProjectId, State};
use std::path::Path;

const PLACEHOLDER_FILE: &str = "home-placeholder.json";

impl State {
    fn home_root(&self, project: &ProjectDescriptor) -> bool {
        project.directory == self.home_directory
            && project.parent_id.is_none()
            && project.kind.is_none()
            && !self.deleting.contains(&project.id)
    }

    fn has_children(&self, id: ProjectId) -> bool {
        self.projects
            .values()
            .any(|child| child.parent_id == Some(id))
    }

    fn can_be_v2_home(&self, project: &ProjectDescriptor) -> bool {
        self.home_root(project) && !self.has_children(project.id)
    }

    pub(super) fn placeholder(&self) -> Option<ProjectId> {
        self.home_placeholder.then_some(self.home)
    }

    pub(super) fn restore_placeholder(&mut self, path: &Path) {
        if !self.home_placeholder
            && let Some(project) = self.projects.get(&self.home)
            && let Ok(bytes) = std::fs::read(path.with_file_name(PLACEHOLDER_FILE))
            && let Ok(previous) = serde_json::from_slice::<ProjectDescriptor>(&bytes)
            && *project == previous
        {
            self.home_placeholder = true;
        }
    }

    pub(super) fn remember_placeholder(&self, path: &Path) -> std::io::Result<()> {
        let file = path.with_file_name(PLACEHOLDER_FILE);
        if let Some(project) = self.placeholder().and_then(|id| self.projects.get(&id)) {
            let bytes = serde_json::to_vec(project)?;
            muxy_core::fs::write_atomic(&file, &bytes, 0o600)?;
        } else {
            match std::fs::remove_file(file) {
                Ok(()) => muxy_core::fs::sync_parent(path)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(super) fn replaces_placeholder(&self, project: &ProjectDescriptor) -> bool {
        self.home_placeholder && self.home_parent.is_none() && self.can_be_v2_home(project)
    }

    pub(super) fn insert_project(&mut self, mut project: ProjectDescriptor) {
        if self.replaces_placeholder(&project) {
            self.projects.remove(&self.home);
            self.home = project.id;
            self.home_placeholder = false;
            project.home = true;
        }
        self.projects.insert(project.id, project);
    }

    pub(super) fn reconcile_v2_home(&mut self) {
        if self.home_placeholder {
            if self
                .sessions
                .values()
                .any(|entry| entry.info.project == self.home)
            {
                self.home_placeholder = false;
            } else if let Some(project) = self.projects.get_mut(&self.home) {
                project.directory.clone_from(&self.home_directory);
            }
        }
        if let Some(parent) = self.home_parent {
            if !self.home_placeholder
                || !self
                    .projects
                    .get(&parent)
                    .is_some_and(|p| self.home_root(p))
            {
                self.home_parent = None;
            } else if !self.has_children(parent) {
                self.projects.remove(&self.home);
                self.home = parent;
                self.home_parent = None;
                self.home_placeholder = false;
                if let Some(project) = self.projects.get_mut(&parent) {
                    project.home = true;
                }
            }
        }
        if let Some(project) = self.projects.get(&self.home) {
            if self.can_be_v2_home(project)
                || (self.projects.len() + self.reserved_worktree_parents().count()
                    >= muxy_protocol::MAX_PROJECTS
                    && !self.deleting.contains(&self.home)
                    && !self.has_children(self.home))
            {
                return;
            }
            self.home_parent = self.home_root(project).then_some(self.home);
        }
        if let Some(project) = self.projects.get_mut(&self.home) {
            project.home = false;
        } else if let Some(id) = self
            .projects
            .values()
            .find(|project| self.can_be_v2_home(project))
            .map(|project| project.id)
            && let Some(project) = self.projects.get_mut(&id)
        {
            self.home = id;
            self.home_placeholder = false;
            project.home = true;
            return;
        }
        if self.deleting.contains(&self.home) && !self.has_children(self.home) {
            self.projects.remove(&self.home);
            self.sessions.retain(|id, membership| {
                if membership.info.project != self.home {
                    return true;
                }
                self.discarding.insert(*id);
                false
            });
        }
        let home = ProjectDescriptor::home(self.home_directory.clone());
        self.home = home.id;
        self.home_placeholder = true;
        self.projects.insert(home.id, home);
    }
}
