use super::{Catalog, ServerError, State, bad, unknown};
use muxy_core::sync::Unpoison;
use muxy_protocol::{GitReply, OperationId, ProjectDescriptor, ProjectId, WorktreeIntent};
use std::path::Path;

#[derive(Clone, Debug)]
pub(crate) struct GitReceipt {
    pub(crate) owner: ProjectId,
    pub(crate) intent: WorktreeIntent,
    pub(crate) project: ProjectDescriptor,
    pub(crate) device: u64,
    pub(crate) inode: u64,
    pub(crate) applied: bool,
    pub(crate) hooks_started: bool,
    pub(crate) hooks_finished: bool,
    pub(crate) hook_error: Option<String>,
    pub(crate) failed: Option<muxy_protocol::ErrorReply>,
    pub(crate) reply: Option<GitReply>,
    pub(crate) set_aside: Option<muxy_protocol::ServerPath>,
}

pub(crate) struct WorktreeSlot<'a> {
    catalog: &'a Catalog,
    parent: ProjectId,
}

impl Drop for WorktreeSlot<'_> {
    fn drop(&mut self) {
        let _write = self.catalog.write.lock().unpoison();
        self.catalog.lock().preparing_worktrees.remove(&self.parent);
    }
}

impl State {
    pub(super) fn reserved_worktree_parents(&self) -> impl Iterator<Item = ProjectId> {
        let pending = self.git.values().filter(|receipt| {
            receipt.reply.is_none()
                && receipt.failed.is_none()
                && !self.projects.contains_key(&receipt.project.id)
                && !matches!(
                    receipt.intent.action,
                    muxy_protocol::WorktreeAction::Remove { .. }
                )
        });
        self.preparing_worktrees
            .iter()
            .copied()
            .chain(pending.map(|receipt| receipt.owner))
    }

    pub(super) fn check_project_capacity(
        &self,
        parent: Option<ProjectId>,
        replaces_placeholder: bool,
    ) -> Result<(), ServerError> {
        let mut count = self.projects.len() + usize::from(!replaces_placeholder);
        let mut needs_placeholder = parent == Some(self.home);
        for reserved in self.reserved_worktree_parents() {
            count += 1;
            needs_placeholder |= reserved == self.home;
        }
        if count + usize::from(needs_placeholder) > muxy_protocol::MAX_PROJECTS {
            return Err(bad("Project catalog is full"));
        }
        Ok(())
    }
}

impl Catalog {
    pub(crate) fn reserve_worktree_slot(
        &self,
        parent: ProjectId,
    ) -> Result<WorktreeSlot<'_>, ServerError> {
        let _write = self.write.lock().unpoison();
        let mut state = self.lock();
        state.check_project_capacity(Some(parent), false)?;
        if !state.preparing_worktrees.insert(parent) {
            return Err(bad("A worktree is already being prepared for this project"));
        }
        Ok(WorktreeSlot {
            catalog: self,
            parent,
        })
    }

    pub(crate) fn project(&self, id: ProjectId) -> Result<ProjectDescriptor, ServerError> {
        let state = self.lock();
        if state.deleting.contains(&id) {
            return Err(unknown());
        }
        state.projects.get(&id).cloned().ok_or_else(unknown)
    }
    pub(crate) fn children(&self, parent: ProjectId) -> Vec<ProjectDescriptor> {
        let mut children: Vec<_> = self
            .lock()
            .projects
            .values()
            .filter(|project| project.parent_id == Some(parent))
            .cloned()
            .collect();
        children.sort_by_key(|project| project.id);
        children
    }

    pub(crate) fn child_at(&self, parent: ProjectId, path: &Path) -> Option<ProjectId> {
        let canonical = muxy_core::files::canonicalize(path).ok()?;
        let projects: Vec<_> = self
            .lock()
            .projects
            .values()
            .filter(|p| p.parent_id == Some(parent))
            .cloned()
            .collect();
        projects
            .iter()
            .find(|p| {
                muxy_core::files::canonicalize(p.directory.as_path())
                    .is_ok_and(|path| muxy_core::paths::path_eq(&path, &canonical))
            })
            .map(|p| p.id)
    }
    pub(crate) fn has_project_receipt(&self, operation: OperationId) -> bool {
        self.lock().receipts.contains_key(&operation)
    }
    pub(crate) fn git_receipt(&self, operation: OperationId) -> Option<GitReceipt> {
        self.lock().git.get(&operation).cloned()
    }
    pub(crate) fn pending_git(&self) -> Vec<GitReceipt> {
        self.lock()
            .git
            .values()
            .filter(|r| r.reply.is_none() && r.failed.is_none())
            .cloned()
            .collect()
    }
    pub(crate) fn save_git(&self, receipt: GitReceipt) -> Result<(), ServerError> {
        self.update(|state| {
            if !state.git.contains_key(&receipt.intent.operation)
                && !matches!(
                    receipt.intent.action,
                    muxy_protocol::WorktreeAction::Remove { .. }
                )
                && !state.preparing_worktrees.remove(&receipt.owner)
            {
                state.check_project_capacity(receipt.project.parent_id, false)?;
            }
            state.git.insert(receipt.intent.operation, receipt);
            Ok(())
        })
    }
    pub(crate) fn finish_git_project(&self, receipt: &GitReceipt) -> Result<(), ServerError> {
        self.update(|state| {
            if let Some(project) = state.projects.get(&receipt.project.id) {
                if project != &receipt.project {
                    return Err(bad("Worktree identity already exists"));
                }
            } else {
                state.validate_parent(&receipt.project)?;
                if state.projects.len() >= muxy_protocol::MAX_PROJECTS {
                    return Err(bad("Project catalog is full"));
                }
                state
                    .projects
                    .insert(receipt.project.id, receipt.project.clone());
            }
            let mut done = receipt.clone();
            done.reply = Some(receipt.hook_error.as_ref().map_or_else(
                || GitReply::Project(receipt.project.clone()),
                |message| GitReply::WorktreeSetupFailed {
                    project: receipt.project.clone(),
                    message: message.clone(),
                },
            ));
            state.git.insert(receipt.intent.operation, done);
            Ok(())
        })
    }
}
