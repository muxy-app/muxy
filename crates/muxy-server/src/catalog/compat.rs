use super::{ProjectDescriptor, ProjectId, State};
use std::path::Path;

const PLACEHOLDER_FILE: &str = "home-placeholder.json";

impl State {
    fn can_be_v2_home(&self, project: &ProjectDescriptor) -> bool {
        project.directory == self.home_directory
            && project.parent_id.is_none()
            && project.kind.is_none()
            && !self.deleting.contains(&project.id)
            && !self
                .projects
                .values()
                .any(|child| child.parent_id == Some(project.id))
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
        } else if let Err(error) = std::fs::remove_file(file)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn replaces_placeholder(&self, project: &ProjectDescriptor) -> bool {
        self.home_placeholder && self.can_be_v2_home(project)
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
        if self
            .projects
            .get(&self.home)
            .is_some_and(|project| self.can_be_v2_home(project))
        {
            return;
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
        let home = ProjectDescriptor::home(self.home_directory.clone());
        self.home = home.id;
        self.home_placeholder = true;
        self.projects.insert(home.id, home);
    }
}
