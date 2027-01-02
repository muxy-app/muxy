use muxy_app_core::{Project, ServerId};
use muxy_client::ClientError;
use muxy_protocol::{Feature, ProjectId, ServerPath};
use muxy_ui::runtime::Context;

use super::{AppModel, Work};
use crate::l10n::tr;

impl AppModel {
    pub(crate) fn can_change_folder(&self, project: &Project) -> bool {
        !self.state.server_requires_project(project.id)
            && self.server_supports(project.server_id, Feature::PROJECT_DIRECTORY)
            && self.ready(project.server_id)
    }

    pub(crate) fn change_project_folder(
        &mut self,
        project: ProjectId,
        folder: &str,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        let Some(record) = self
            .state
            .project(project)
            .filter(|record| self.can_change_folder(record))
        else {
            return Err(tr!("The folder of this project cannot be changed right now.").to_string());
        };
        let server = record.server_id;
        let directory = ServerPath::from(folder);
        if !directory.is_absolute() {
            return Err(tr!("Enter the full path of the folder.").to_string());
        }
        self.folder_requests += 1;
        let token = self.folder_requests;
        self.send(
            server,
            Work::SetProjectDirectory {
                project,
                directory,
                token,
            },
            cx,
        );
        Ok(token)
    }

    pub(super) fn receive_project_folder(
        &mut self,
        server: ServerId,
        token: u64,
        result: Result<u64, ClientError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(revision) => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.catalog.dirty = runtime.catalog.dirty.max(revision);
                }
                self.finish_folder_editor(token, None, cx);
                self.refresh_catalog(server, cx);
            }
            Err(error) => {
                let message = self.server_message(server, &error.to_string());
                if !self.finish_folder_editor(token, Some(&message), cx) {
                    self.fail(message, cx);
                }
            }
        }
    }
}
