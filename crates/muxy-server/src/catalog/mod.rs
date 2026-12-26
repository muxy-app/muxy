mod compat;
mod expiry;
mod git;
mod mutations;
pub(crate) use git::GitReceipt;
mod recovery;
pub(crate) mod retention;
mod sessions;
mod storage;
#[cfg(test)]
mod tests;
mod worktrees;
pub(crate) use worktrees::{WorktreeRoot, WorktreeUse};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::notifier::Notifier;
use crate::{ServerError, archive::Archive};
use muxy_core::sync::Unpoison;
use muxy_protocol::{
    CATALOG_PAGE_SIZE, ErrorCode, ErrorReply, MAX_PROJECTS, OperationId, ProjectDescriptor,
    ProjectId, ProjectIntent, ServerIdentity, ServerPath, SessionId, SessionInfo, SessionStatus,
    UnreadableFile, WireCatalogPage,
};

#[derive(Clone, Debug, Default)]
pub struct LegacyImport {
    pub projects: Vec<ProjectDescriptor>,
    pub sessions: BTreeMap<SessionId, ProjectId>,
}

#[derive(Clone, Debug)]
struct Creation {
    info: SessionInfo,
    error: Option<ErrorReply>,
}

#[derive(Clone, Debug)]
struct Membership {
    info: SessionInfo,
    status: SessionStatus,
    ended_at: Option<u64>,
    name: Option<String>,
}

#[derive(Clone, Debug)]
struct Receipt {
    intent: ProjectIntent,
    error: Option<ErrorReply>,
    complete: bool,
}

#[derive(Clone, Debug)]
struct State {
    git: BTreeMap<OperationId, GitReceipt>,
    preparing_worktrees: BTreeSet<ProjectId>,
    version: u32,
    server: ServerIdentity,
    home_directory: ServerPath,
    home: ProjectId,
    home_placeholder: bool,
    home_parent: Option<ProjectId>,
    legacy_home: Option<ProjectId>,
    revision: u64,
    projects: BTreeMap<ProjectId, ProjectDescriptor>,
    deleting: BTreeSet<ProjectId>,
    discarding: BTreeSet<SessionId>,
    cancelled: BTreeSet<OperationId>,
    sessions: BTreeMap<SessionId, Membership>,
    creations: BTreeMap<OperationId, Creation>,
    receipts: BTreeMap<OperationId, Receipt>,
    closes: BTreeMap<OperationId, (SessionId, bool)>,
    finished: expiry::Finished,
    worktree_tabs: BTreeMap<OperationId, worktrees::TabReport>,
}

#[derive(Debug)]
struct Writer {
    marker_pending: bool,
}

impl Writer {
    fn save_marker(&mut self, state: &State, path: &Path) -> Result<(), ServerError> {
        if self.marker_pending {
            state
                .remember_placeholder(path)
                .map_err(|error| storage_error(&error))?;
            self.marker_pending = false;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct Catalog {
    state: Mutex<State>,
    write: Mutex<Writer>,
    path: Option<PathBuf>,
    revision: AtomicU64,
    pending_exits: Mutex<recovery::PendingExits>,
    notifier: Arc<Notifier>,
    unreadable: Option<UnreadableFile>,
}

impl State {
    fn fresh(home: &Path) -> Self {
        let project = ProjectDescriptor::home(ServerPath::from(home));
        let id = project.id;
        Self {
            git: BTreeMap::new(),
            preparing_worktrees: BTreeSet::new(),
            version: 1,
            server: ServerIdentity::new(),
            home_directory: project.directory.clone(),
            home: id,
            home_placeholder: true,
            home_parent: None,
            legacy_home: None,
            revision: 0,
            projects: BTreeMap::from([(id, project)]),
            deleting: BTreeSet::new(),
            discarding: BTreeSet::new(),
            cancelled: BTreeSet::new(),
            sessions: BTreeMap::new(),
            creations: BTreeMap::new(),
            receipts: BTreeMap::new(),
            closes: BTreeMap::new(),
            finished: expiry::Finished::default(),
            worktree_tabs: BTreeMap::new(),
        }
    }

    fn validate(&self) -> Result<(), ServerError> {
        if self.version != 1
            || self.projects.len() > MAX_PROJECTS
            || muxy_protocol::validate_absolute_path(&self.home_directory).is_err()
        {
            return Err(bad(
                "invalid catalog identity, home directory, size or version",
            ));
        }
        for (id, project) in &self.projects {
            project
                .validate()
                .map_err(|_| bad("invalid project descriptor"))?;
            if *id != project.id || project.home != (*id == self.home) {
                return Err(bad("project key or Home marker disagrees with identity"));
            }
            self.validate_parent(project)?;
        }
        for (id, membership) in &self.sessions {
            if *id != membership.info.id || !self.projects.contains_key(&membership.info.project) {
                return Err(bad("session has no owning project"));
            }
        }
        Ok(())
    }

    fn validate_parent(&self, project: &ProjectDescriptor) -> Result<(), ServerError> {
        if let Some(parent) = project.parent_id {
            let parent = self
                .projects
                .get(&parent)
                .ok_or_else(|| bad("missing project parent"))?;
            if parent.parent_id.is_some()
                || parent.kind == Some(muxy_protocol::ProjectKind::Worktree)
            {
                return Err(bad("invalid project parent"));
            }
        }
        Ok(())
    }

    fn import(&mut self, legacy: LegacyImport, archive: &Archive) -> io::Result<()> {
        for project in legacy.projects {
            if project.home {
                if self.legacy_home.replace(project.id).is_some() {
                    return Err(io::Error::other(
                        "legacy snapshot has multiple Home projects",
                    ));
                }
                self.projects.remove(&self.home);
                self.home = project.id;
                self.home_placeholder = false;
            }
            if self.projects.insert(project.id, project).is_some() {
                return Err(io::Error::other("duplicate legacy project identity"));
            }
        }
        for id in archive
            .ids()?
            .into_iter()
            .chain(legacy.sessions.keys().copied())
            .collect::<BTreeSet<_>>()
        {
            let project = legacy.sessions.get(&id).copied().unwrap_or(self.home);
            let directory = self
                .projects
                .get(&project)
                .ok_or_else(|| io::Error::other("unknown legacy session owner"))?
                .directory
                .clone();
            self.sessions.insert(
                id,
                Membership {
                    info: SessionInfo {
                        id,
                        project,
                        directory,
                    },
                    ended_at: None,
                    name: None,
                    status: if archive.contains(id) {
                        SessionStatus::Ended
                    } else {
                        SessionStatus::Unavailable
                    },
                },
            );
        }
        self.validate().map_err(io::Error::other)
    }
}

impl Catalog {
    pub(crate) fn identity(&self) -> ServerIdentity {
        self.lock().server
    }

    pub(crate) fn memory(notifier: Arc<Notifier>) -> Self {
        Self::from_state(
            State::fresh(&std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"))),
            None,
            notifier,
        )
    }

    fn from_state(mut state: State, path: Option<PathBuf>, notifier: Arc<Notifier>) -> Self {
        state.reconcile_v2_home();
        Self {
            revision: AtomicU64::new(state.revision),
            state: Mutex::new(state),
            write: Mutex::new(Writer {
                marker_pending: true,
            }),
            path,
            pending_exits: Mutex::default(),
            notifier,
            unreadable: None,
        }
    }

    pub(crate) fn open(
        directory: &Path,
        archive: &Archive,
        legacy: LegacyImport,
        notifier: Arc<Notifier>,
    ) -> io::Result<Self> {
        let path = directory.join(muxy_protocol::CATALOG_FILE);
        let (mut state, unreadable) = match fs::read(&path) {
            Ok(bytes) => match parse(&bytes) {
                Ok(state) => (state, None),
                Err(error) => {
                    let state = fresh(LegacyImport::default(), archive)?;
                    (state, Some(crate::unreadable::set_aside(&path, &error)?))
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (fresh(legacy, archive)?, None)
            }
            Err(error) => return Err(error),
        };
        state.restore_placeholder(&path);
        let now = retention::now();
        for membership in state.sessions.values_mut() {
            membership.ended_at.get_or_insert(now);
            membership.status = if archive.contains(membership.info.id) {
                SessionStatus::Ended
            } else {
                SessionStatus::Unavailable
            };
        }
        let mut catalog = Self::from_state(state, Some(path), notifier);
        catalog.unreadable = unreadable;
        catalog.update(|_| Ok(())).map_err(io::Error::other)?;
        Ok(catalog)
    }

    pub(crate) fn unreadable(&self) -> Option<&UnreadableFile> {
        self.unreadable.as_ref()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unpoison()
    }

    fn update<T>(
        &self,
        edit: impl FnOnce(&mut State) -> Result<T, ServerError>,
    ) -> Result<T, ServerError> {
        let mut write = self.write.lock().unpoison();
        let mut next = self.lock().clone();
        let previous_placeholder = next.placeholder();
        let result = edit(&mut next)?;
        next.reconcile_v2_home();
        next.expire_records(expiry::now_millis());
        next.revision = next
            .revision
            .checked_add(1)
            .ok_or_else(|| bad("catalog revisions exhausted"))?;
        next.validate()?;
        let revision = next.revision;
        let saved = self.path.as_ref().map_or(Ok(()), |path| save(path, &next));
        let published = saved.as_ref().map_or_else(|error| error.renamed, |()| true);
        let mut marker = Ok(());
        if published {
            if let Some(path) = &self.path {
                write.marker_pending |= next.placeholder() != previous_placeholder;
                marker = write.save_marker(&next, path);
            }
            self.revision.store(revision, Ordering::Release);
            *self.lock() = next;
        }
        drop(write);
        if published {
            self.notifier.catalog_changed(revision);
        }
        saved.map_err(|error| storage_error(&error.error))?;
        marker?;
        Ok(result)
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub(crate) fn ensure_durable(&self) -> Result<(), ServerError> {
        let mut write = self.write.lock().unpoison();
        if let Some(path) = &self.path {
            muxy_core::fs::sync_parent(path).map_err(|error| storage_error(&error))?;
            write.save_marker(&self.lock(), path)?;
        }
        Ok(())
    }

    pub(crate) fn page(
        &self,
        after: Option<ProjectId>,
        revision: Option<u64>,
    ) -> Result<WireCatalogPage, ServerError> {
        self.retry_exits();
        let state = self.lock();
        check_revision(&state, revision)?;
        let home = state.home_parent.unwrap_or(state.home);
        let mut entries = state.projects.values().filter(|project| {
            !state.deleting.contains(&project.id)
                && (home == state.home || project.id != state.home)
                && after.is_none_or(|after| project.id > after)
        });
        let mut bytes = 0;
        let mut projects = Vec::new();
        let mut entries = entries.by_ref().peekable();
        while projects.len() < CATALOG_PAGE_SIZE {
            let Some(project) = entries.peek() else {
                break;
            };
            let size = project.logo.as_ref().map_or(0, |logo| logo.len()) + 8192;
            if bytes + size > 4 * 1024 * 1024 {
                break;
            }
            bytes += size;
            projects.push((*project).clone());
            entries.next();
        }
        let next = entries
            .next()
            .and_then(|_| projects.last().map(|project| project.id));
        let mut children = Vec::new();
        for project in &mut projects {
            project.home = project.id == home;
            if project.parent_id == Some(home) {
                children.push((project.id, project.kind.take()));
                project.parent_id = None;
            }
        }
        Ok(WireCatalogPage {
            server: state.server,
            home,
            legacy_home: state.legacy_home,
            home_placeholder: Some(state.placeholder() == Some(home)),
            home_children: (!children.is_empty()).then_some(children),
            home_directory: (state.projects[&home].directory != state.home_directory)
                .then(|| state.home_directory.clone()),
            revision: state.revision,
            projects,
            next,
        })
    }
}

fn bad(message: impl Into<String>) -> ServerError {
    ServerError::new(ErrorCode::BadRequest, message)
}
fn unknown() -> ServerError {
    ServerError::new(ErrorCode::UnknownProject, "project no longer exists")
}
fn check_revision(state: &State, revision: Option<u64>) -> Result<(), ServerError> {
    if revision.is_some_and(|revision| revision != state.revision) {
        Err(ServerError::new(
            ErrorCode::CatalogChanged,
            "catalog changed; restart the page fetch",
        ))
    } else {
        Ok(())
    }
}

fn parse(bytes: &[u8]) -> io::Result<State> {
    let state: State = serde_json::from_slice::<storage::StoredState>(bytes)?.into();
    state.validate().map_err(io::Error::other)?;
    Ok(state)
}

fn fresh(legacy: LegacyImport, archive: &Archive) -> io::Result<State> {
    let home =
        std::env::home_dir().ok_or_else(|| io::Error::other("home directory unavailable"))?;
    let mut state = State::fresh(&home);
    state.import(legacy, archive)?;
    Ok(state)
}

fn save(path: &Path, state: &State) -> Result<(), muxy_core::fs::WriteError> {
    let bytes =
        serde_json::to_vec(&storage::StoredState::try_from(state)?).map_err(io::Error::from)?;
    muxy_core::fs::write_atomic(path, &bytes, 0o600)
}

fn storage_error(error: &io::Error) -> ServerError {
    ServerError::new(
        ErrorCode::PersistenceFailed,
        format!("could not save project catalog: {error}"),
    )
}
