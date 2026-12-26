use super::{Catalog, ServerError, State, bad, expiry, unknown};
use muxy_protocol::{OperationId, ProjectDescriptor, ProjectId, ProjectKind, WorktreeAction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

const DAY_MILLIS: u64 = 24 * 60 * 60 * 1000;
const TABS_MILLIS: u64 = 30 * DAY_MILLIS;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct TabReport {
    pub(super) worktrees: BTreeSet<ProjectId>,
    pub(super) seen: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct WorktreeRoot {
    pub(crate) project: ProjectId,
    pub(crate) directory: PathBuf,
    pub(crate) color: String,
    pub(crate) children: BTreeMap<ProjectId, WorktreeChild>,
    pub(crate) preparing: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub(crate) struct WorktreeChild {
    pub(crate) directory: PathBuf,
    pub(crate) kept: bool,
}

#[derive(Debug, Default)]
pub(crate) struct WorktreeUse {
    pub(crate) open: HashSet<ProjectId>,
    pub(crate) replaced: Option<ProjectId>,
}

impl WorktreeRoot {
    fn matches(&self, other: &Self) -> bool {
        self.directory == other.directory
            && self.preparing == other.preparing
            && self.children.len() == other.children.len()
            && self
                .children
                .iter()
                .zip(&other.children)
                .all(|((id, child), (other_id, other))| {
                    id == other_id && child.directory == other.directory
                })
    }
}

impl TabReport {
    fn current(&self, now: u64) -> bool {
        now.saturating_sub(self.seen) < TABS_MILLIS
    }
}

impl State {
    fn worktree_roots(
        &self,
        open: Option<&HashSet<ProjectId>>,
    ) -> BTreeMap<ProjectId, WorktreeRoot> {
        let placeholder = self.placeholder();
        let mut roots: BTreeMap<_, _> = self
            .projects
            .values()
            .filter(|project| {
                project.parent_id.is_none()
                    && project.kind.is_none()
                    && placeholder != Some(project.id)
                    && !self.deleting.contains(&project.id)
            })
            .map(|project| {
                let root = WorktreeRoot {
                    project: project.id,
                    directory: project.directory.as_path().to_path_buf(),
                    color: project.color.clone(),
                    children: BTreeMap::new(),
                    preparing: Vec::new(),
                };
                (project.id, root)
            })
            .collect();
        let used = self.used_projects(open);
        for project in self.projects.values() {
            if let Some(root) = project.parent_id.and_then(|parent| roots.get_mut(&parent)) {
                let child = WorktreeChild {
                    directory: project.directory.as_path().to_path_buf(),
                    kept: project.kind != Some(ProjectKind::Worktree)
                        || self.deleting.contains(&project.id)
                        || used.as_ref().is_none_or(|used| used.contains(&project.id)),
                };
                root.children.insert(project.id, child);
            }
        }
        for receipt in self.git.values().filter(|receipt| {
            receipt.reply.is_none()
                && receipt.failed.is_none()
                && !matches!(receipt.intent.action, WorktreeAction::Remove { .. })
        }) {
            if let Some(root) = roots.get_mut(&receipt.owner) {
                root.preparing
                    .push(receipt.project.directory.as_path().to_path_buf());
            }
        }
        roots
    }

    pub(super) fn used_projects(
        &self,
        open: Option<&HashSet<ProjectId>>,
    ) -> Option<HashSet<ProjectId>> {
        let now = expiry::now_millis();
        let mut used = open?.clone();
        used.extend(self.sessions.values().map(|session| session.info.project));
        used.extend(
            self.worktree_tabs
                .values()
                .filter(|report| report.current(now))
                .flat_map(|report| &report.worktrees),
        );
        Some(used)
    }

    pub(super) fn expire_worktree_tabs(&mut self, now: u64) {
        let projects = &self.projects;
        self.worktree_tabs.retain(|_, report| {
            report.worktrees.retain(|id| projects.contains_key(id));
            !report.worktrees.is_empty() && report.current(now)
        });
    }
}

impl Catalog {
    pub(crate) fn worktree_roots(&self, open: Option<&HashSet<ProjectId>>) -> Vec<WorktreeRoot> {
        self.lock().worktree_roots(open).into_values().collect()
    }

    pub(crate) fn sync_worktrees(
        &self,
        root: &WorktreeRoot,
        added: &[ProjectDescriptor],
        gone: &[ProjectId],
        open: Option<&HashSet<ProjectId>>,
    ) -> Result<bool, ServerError> {
        let removable = {
            let roots = self.lock().worktree_roots(open);
            let Some(current) = roots
                .get(&root.project)
                .filter(|current| current.matches(root))
            else {
                return Ok(false);
            };
            gone.iter()
                .filter(|id| current.children.get(id).is_some_and(|child| !child.kept))
                .copied()
                .collect::<Vec<_>>()
        };
        if added.is_empty() && removable.is_empty() {
            return Ok(true);
        }
        self.update(|state| {
            for id in &removable {
                state.projects.remove(id);
            }
            for project in added {
                state.check_project_capacity(project.parent_id, false)?;
                state.projects.insert(project.id, project.clone());
            }
            Ok(true)
        })
    }

    pub(crate) fn set_worktree_hidden(
        &self,
        id: ProjectId,
        hidden: bool,
    ) -> Result<(), ServerError> {
        if self.worktree(id)?.hidden == hidden {
            return self.ensure_durable();
        }
        self.update(|state| {
            let project = state.projects.get_mut(&id).ok_or_else(unknown)?;
            project.hidden = hidden;
            Ok(())
        })
    }

    pub(crate) fn worktree(&self, id: ProjectId) -> Result<ProjectDescriptor, ServerError> {
        let project = self.project(id)?;
        if project.kind != Some(ProjectKind::Worktree) || project.parent_id.is_none() {
            return Err(bad("Only a worktree can be hidden, not a project"));
        }
        Ok(project)
    }

    pub(crate) fn worktree_unused(&self, id: ProjectId, open: &HashSet<ProjectId>) -> bool {
        let state = self.lock();
        state
            .projects
            .get(&id)
            .is_some_and(|project| project.kind == Some(ProjectKind::Worktree))
            && state
                .used_projects(Some(open))
                .is_some_and(|used| !used.contains(&id))
    }

    pub(crate) fn save_worktree_tabs(
        &self,
        app: OperationId,
        worktrees: &BTreeSet<ProjectId>,
    ) -> Result<(), ServerError> {
        let now = expiry::now_millis();
        let (known, current) = {
            let state = self.lock();
            let known: BTreeSet<_> = worktrees
                .iter()
                .filter(|id| state.projects.contains_key(id))
                .copied()
                .collect();
            let current = match state.worktree_tabs.get(&app) {
                Some(report) => {
                    report.worktrees == known && now.saturating_sub(report.seen) < DAY_MILLIS
                }
                None => known.is_empty(),
            };
            (known, current)
        };
        if current {
            return self.ensure_durable();
        }
        self.update(|state| {
            let report = TabReport {
                worktrees: known,
                seen: now,
            };
            state.worktree_tabs.insert(app, report);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[cfg(unix)]
    #[test]
    fn a_retried_tab_report_finishes_a_save_that_did_not_reach_the_disk() {
        use std::fs::{Permissions, set_permissions};
        use std::os::unix::fs::PermissionsExt;

        let folder = std::env::temp_dir().join(format!("muxy-catalog-{}", OperationId::new()));
        std::fs::create_dir(&folder).expect("folder");
        let path = folder.join(muxy_protocol::CATALOG_FILE);
        let catalog =
            Catalog::from_state(State::fresh(&folder), Some(path), std::sync::Arc::default());
        let (app, tabs) = (OperationId::new(), BTreeSet::from([catalog.lock().home]));
        set_permissions(&folder, Permissions::from_mode(0o300)).expect("unreadable");
        let saves = [(); 2].map(|()| catalog.save_worktree_tabs(app, &tabs).is_ok());
        let published = catalog.lock().worktree_tabs.contains_key(&app);
        set_permissions(&folder, Permissions::from_mode(0o700)).expect("readable");
        assert!(published, "the report replaced the file");
        assert!(catalog.save_worktree_tabs(app, &tabs).is_ok());
        std::fs::remove_dir_all(&folder).expect("removed");
        if !rustix::process::geteuid().is_root() {
            assert_eq!(saves, [false, false]);
        }
    }

    #[test]
    fn an_unchanged_tab_report_is_renewed_once_it_is_a_day_old() {
        let state = State::fresh(Path::new("/tmp"));
        let catalog = Catalog::from_state(state, None, std::sync::Arc::default());
        let (app, worktrees) = (OperationId::new(), BTreeSet::from([catalog.lock().home]));
        let now = expiry::now_millis();
        for (age, renewed) in [(DAY_MILLIS / 2, false), (DAY_MILLIS, true)] {
            let report = TabReport {
                worktrees: worktrees.clone(),
                seen: now - age,
            };
            catalog.lock().worktree_tabs.insert(app, report);
            catalog.save_worktree_tabs(app, &worktrees).expect("saved");
            assert_eq!(catalog.lock().worktree_tabs[&app].seen >= now, renewed);
        }
    }

    #[test]
    fn a_tab_report_lasts_thirty_days_and_only_names_registered_projects() {
        let mut state = State::fresh(Path::new("/tmp"));
        let (app, kept) = (OperationId::new(), state.home);
        state.worktree_tabs.insert(
            app,
            TabReport {
                worktrees: BTreeSet::from([kept, ProjectId::new()]),
                seen: 0,
            },
        );
        state.expire_worktree_tabs(TABS_MILLIS - 1);
        assert_eq!(state.worktree_tabs[&app].worktrees, BTreeSet::from([kept]));
        state.expire_worktree_tabs(TABS_MILLIS);
        assert!(state.worktree_tabs.is_empty());
    }

    #[test]
    fn a_tab_report_stops_counting_after_thirty_days_without_any_other_change() {
        let mut state = State::fresh(Path::new("/tmp"));
        let now = expiry::now_millis();
        for (seen, counts) in [(now, true), (now - TABS_MILLIS, false)] {
            let report = TabReport {
                worktrees: BTreeSet::from([state.home]),
                seen,
            };
            state.worktree_tabs = BTreeMap::from([(OperationId::new(), report)]);
            let used = state.used_projects(Some(&HashSet::new())).expect("known");
            assert_eq!(used.contains(&state.home), counts);
        }
    }
}
