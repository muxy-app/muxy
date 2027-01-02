use super::{Catalog, Receipt, ServerError, State, WorktreeUse, bad, unknown};
use muxy_protocol::{ProjectId, ProjectIntent, ProjectMutation, SessionId, SessionStatus};
use std::collections::{BTreeSet, HashSet};

impl Catalog {
    pub(crate) fn begin_mutation(&self, intent: &ProjectIntent) -> Result<bool, ServerError> {
        self.begin_mutation_among(intent, &WorktreeUse::default())
    }

    pub(crate) fn begin_mutation_among(
        &self,
        intent: &ProjectIntent,
        worktrees: &WorktreeUse,
    ) -> Result<bool, ServerError> {
        let receipt = self.lock().receipts.get(&intent.operation).cloned();
        if let Some(receipt) = receipt {
            self.ensure_durable()?;
            if receipt.intent != *intent {
                return Err(bad(
                    "operation token reused with different project mutation",
                ));
            }
            if let Some(error) = receipt.error {
                return Err(ServerError::new(error.code, error.message));
            }
            return Ok(receipt.complete);
        }
        intent
            .mutation
            .validate()
            .map_err(|_| bad("invalid project mutation"))?;
        let deletes = matches!(
            intent.mutation,
            ProjectMutation::Delete(_) | ProjectMutation::DeleteIfIdle(_)
        );
        let ended = if matches!(intent.mutation, ProjectMutation::DeleteIfIdle(_)) {
            self.ended_pending_exits()
        } else {
            BTreeSet::new()
        };
        self.update(|state| {
            if let ProjectMutation::Create(project) = &intent.mutation
                && state.replaces_placeholder(project)
                && state.reserved_worktree_parents().any(|id| id == state.home)
            {
                return Err(bad(
                    "Project has an active worktree operation; retry when it completes",
                ));
            }
            let replaced = worktrees.replaced.and_then(|id| state.projects.remove(&id));
            let result = state.apply_mutation(&intent.mutation, &ended, &worktrees.open);
            if let Some(replaced) = replaced {
                if result.is_err() {
                    state.projects.insert(replaced.id, replaced);
                } else if let ProjectMutation::Create(project) = &intent.mutation
                    && let Some(project) = state.projects.get_mut(&project.id)
                {
                    project.hidden |= replaced.hidden;
                }
            }
            state.receipts.insert(
                intent.operation,
                Receipt {
                    intent: intent.clone(),
                    error: result.as_ref().err().map(ServerError::to_reply),
                    complete: !deletes || result.is_err(),
                },
            );
            Ok(result)
        })??;
        Ok(!deletes)
    }

    pub(crate) fn set_project_directory(
        &self,
        id: ProjectId,
        directory: &muxy_protocol::ServerPath,
    ) -> Result<(), ServerError> {
        if !is_folder(directory) {
            return Err(ServerError::new(
                muxy_protocol::ErrorCode::BadPath,
                "project folder does not exist",
            ));
        }
        self.update(|state| {
            if state.deleting.contains(&id) {
                return Err(unknown());
            }
            let has_children = state
                .projects
                .values()
                .any(|child| child.parent_id == Some(id));
            let project = state.projects.get_mut(&id).ok_or_else(unknown)?;
            if project.home {
                return Err(bad("The Home project's folder cannot be changed"));
            }
            if project.kind == Some(muxy_protocol::ProjectKind::Worktree) {
                return Err(bad("A worktree's folder is managed by Git"));
            }
            if has_children {
                return Err(bad(
                    "Remove or move the project's worktrees before changing its folder",
                ));
            }
            project.directory = directory.clone();
            Ok(())
        })
    }

    pub(crate) fn deleting(&self) -> Vec<ProjectId> {
        self.lock().deleting.iter().copied().collect()
    }

    pub(crate) fn owned(&self, project: ProjectId) -> Vec<SessionId> {
        self.lock()
            .sessions
            .values()
            .filter(|record| record.info.project == project)
            .map(|record| record.info.id)
            .collect()
    }

    pub(crate) fn finish_deletions(&self) -> Result<(), ServerError> {
        self.update(|state| {
            for project in &state.deleting {
                if state
                    .sessions
                    .values()
                    .any(|session| session.info.project == *project)
                {
                    return Err(bad("project still owns session content"));
                }
                state.projects.remove(project);
            }
            for receipt in state.receipts.values_mut() {
                if let ProjectMutation::Delete(project) | ProjectMutation::DeleteIfIdle(project) =
                    receipt.intent.mutation
                    && state.deleting.contains(&project)
                {
                    receipt.complete = true;
                }
            }
            state.deleting.clear();
            Ok(())
        })
    }
}

impl State {
    fn apply_mutation(
        &mut self,
        mutation: &ProjectMutation,
        ended_pending: &BTreeSet<SessionId>,
        open: &HashSet<ProjectId>,
    ) -> Result<(), ServerError> {
        match mutation {
            ProjectMutation::Create(project) => {
                self.check_project_capacity(project.parent_id, self.replaces_placeholder(project))?;
                if self.projects.contains_key(&project.id) {
                    Err(bad("project identity already exists or catalog is full"))
                } else if !is_folder(&project.directory) {
                    Err(ServerError::new(
                        muxy_protocol::ErrorCode::BadPath,
                        "project folder does not exist",
                    ))
                } else {
                    self.validate_parent(project).and_then(|()| {
                        if project
                            .parent_id
                            .is_some_and(|id| self.deleting.contains(&id))
                        {
                            return Err(unknown());
                        }
                        self.insert_project(project.clone());
                        Ok(())
                    })
                }
            }
            ProjectMutation::Patch { project, patch } => {
                if self.deleting.contains(project) {
                    Err(unknown())
                } else if let Some(project) = self.projects.get_mut(project) {
                    patch.apply(project);
                    if project.id == self.home {
                        self.home_placeholder = false;
                    }
                    Ok(())
                } else {
                    Err(unknown())
                }
            }
            ProjectMutation::Delete(project) | ProjectMutation::DeleteIfIdle(project) => {
                if !self.projects.contains_key(project) {
                    Err(unknown())
                } else if matches!(mutation, ProjectMutation::DeleteIfIdle(_))
                    && self.has_running_sessions(*project, ended_pending)
                {
                    Err(bad(
                        "Project kept because it still has running terminal sessions",
                    ))
                } else {
                    self.deleting.insert(*project);
                    self.deleting.extend(
                        self.projects
                            .values()
                            .filter(|child| child.parent_id == Some(*project))
                            .map(|child| child.id),
                    );
                    Ok(())
                }
            }
            ProjectMutation::PruneWorktree(id) => {
                if self.can_prune_worktree(*id, open) {
                    self.projects.remove(id);
                }
                Ok(())
            }
        }
    }

    fn has_running_sessions(&self, root: ProjectId, ended_pending: &BTreeSet<SessionId>) -> bool {
        self.sessions.values().any(|session| {
            !ended_pending.contains(&session.info.id)
                && !matches!(
                    session.status,
                    SessionStatus::Ended | SessionStatus::Unavailable
                )
                && (session.info.project == root
                    || self
                        .projects
                        .get(&session.info.project)
                        .is_some_and(|p| p.parent_id == Some(root)))
        })
    }

    fn can_prune_worktree(&self, id: ProjectId, open: &HashSet<ProjectId>) -> bool {
        let Some(project) = self.projects.get(&id) else {
            return false;
        };
        project.kind == Some(muxy_protocol::ProjectKind::Worktree)
            && !self.deleting.contains(&id)
            && project
                .parent_id
                .and_then(|id| self.projects.get(&id))
                .is_some_and(|parent| is_folder(&parent.directory))
            && project
                .directory
                .as_path()
                .try_exists()
                .is_ok_and(|exists| !exists)
            && self
                .used_projects(Some(open))
                .is_some_and(|used| !used.contains(&id))
    }
}

fn is_folder(directory: &muxy_protocol::ServerPath) -> bool {
    let directory = directory.as_path();
    directory.is_absolute() && directory.is_dir()
}
