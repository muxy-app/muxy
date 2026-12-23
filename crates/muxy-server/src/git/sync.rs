use super::worktree::{worktree_name, worktree_project};
use super::{Result, error, git_path, path, read, run};
use crate::Registry;
use crate::catalog::WorktreeRoot;
use muxy_core::files::{FileId, canonicalize};
use muxy_core::paths::path_eq;
use muxy_core::sync::Unpoison;
use muxy_protocol::{ClientKind, GitWorktree, OperationId, ProjectDescriptor, ProjectId};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, thread};

#[cfg(test)]
mod tests;

const INTERVAL: Duration = Duration::from_secs(2);
const PATIENCE: Duration = Duration::from_millis(500);
const RETRY: Duration = Duration::from_secs(10);
const LONGEST_RETRY: Duration = Duration::from_hours(1);
const TABS_SAVED: Duration = Duration::from_hours(1);
const MAX_WORKERS: usize = 64;

#[derive(Debug, Default)]
pub(crate) struct Sync {
    state: Mutex<State>,
    emptied: Condvar,
}

#[derive(Debug, Default)]
struct State {
    queue: VecDeque<WorktreeRoot>,
    checking: HashSet<ProjectId>,
    taken: u64,
    memories: HashMap<ProjectId, Memory>,
    devices: HashMap<ProjectId, u64>,
    tabs_saved: Option<Instant>,
}

#[derive(Debug, Default)]
struct Memory {
    settled: Option<Scan>,
    failure: Option<Failure>,
}

#[derive(Debug)]
struct Failure {
    scan: Scan,
    delay: Duration,
    retry: Instant,
}

#[derive(Debug, Eq, PartialEq)]
struct Scan {
    common: PathBuf,
    entries: std::result::Result<Vec<Entry>, ErrorKind>,
    children: Vec<Child>,
    absent: Vec<(PathBuf, bool)>,
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Entry {
    name: OsString,
    linked: Option<SystemTime>,
    locked: bool,
}

#[derive(Debug, Eq, PartialEq)]
struct Child {
    project: ProjectId,
    directory: PathBuf,
    exists: Option<bool>,
    kept: bool,
}

#[derive(Default)]
struct Plan {
    added: Vec<ProjectDescriptor>,
    gone: Vec<ProjectId>,
    absent: Vec<(PathBuf, bool)>,
}

struct Check<'a> {
    sync: &'a Sync,
    root: WorktreeRoot,
    memory: Memory,
}

impl Sync {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unpoison()
    }

    fn round(self: &Arc<Self>, registry: &Weak<Registry>) -> bool {
        let Some(roots) = registry.upgrade().and_then(|registry| {
            registry.keep_connected_worktree_tabs();
            registry.worktree_roots()
        }) else {
            return false;
        };
        self.begin(roots);
        self.add_worker(registry);
        let mut state = self.lock();
        loop {
            let taken = state.taken;
            let (next, waited) = self
                .emptied
                .wait_timeout_while(state, PATIENCE, |state| !state.queue.is_empty())
                .unpoison();
            if !waited.timed_out() {
                return true;
            }
            let stalled = next.taken == taken && next.checking.len() < MAX_WORKERS;
            drop(next);
            if stalled {
                self.add_worker(registry);
            }
            state = self.lock();
        }
    }

    fn begin(&self, roots: Vec<WorktreeRoot>) {
        let projects: HashSet<_> = roots.iter().map(|root| root.project).collect();
        let children: HashSet<_> = roots
            .iter()
            .flat_map(|root| root.children.keys().copied())
            .collect();
        let mut state = self.lock();
        let state = &mut *state;
        state.memories.retain(|id, _| projects.contains(id));
        state.devices.retain(|id, _| children.contains(id));
        state.queue = roots
            .into_iter()
            .filter(|root| !state.checking.contains(&root.project))
            .collect();
    }

    fn add_worker(self: &Arc<Self>, registry: &Weak<Registry>) {
        let sync = Arc::clone(self);
        let registry = Weak::clone(registry);
        if let Err(error) = thread::Builder::new()
            .name("worktree-check".into())
            .spawn(move || {
                while let Some(mut check) = sync.next() {
                    check.run(&registry);
                }
            })
        {
            log::error!("worktree check could not start: {error}");
        }
    }

    fn next(&self) -> Option<Check<'_>> {
        let mut state = self.lock();
        let root = state.queue.pop_front()?;
        state.checking.insert(root.project);
        state.taken += 1;
        let memory = state.memories.remove(&root.project).unwrap_or_default();
        if state.queue.is_empty() {
            self.emptied.notify_all();
        }
        Some(Check {
            sync: self,
            root,
            memory,
        })
    }

    fn remember_devices<'a>(&self, folders: impl Iterator<Item = (ProjectId, &'a Path)>) {
        let devices: Vec<_> = folders
            .filter_map(|(project, folder)| Some((project, containing_device(folder)?)))
            .collect();
        self.lock().devices.extend(devices);
    }

    fn plan(&self, root: &WorktreeRoot, worktrees: &[GitWorktree]) -> Result<Plan> {
        if worktrees.is_empty() {
            return Err(error("Git listed no worktrees"));
        }
        let mut taken: Vec<_> = root
            .children
            .values()
            .map(|child| &child.directory)
            .chain(&root.preparing)
            .chain([&root.directory])
            .map(|directory| resolved(directory))
            .collect();
        let mut plan = Plan::default();
        for worktree in worktrees
            .iter()
            .filter(|worktree| !worktree.primary && !worktree.bare)
        {
            let listed = path(&worktree.directory)?;
            let folder = (!worktree.prunable)
                .then(|| canonicalize(&listed).ok())
                .flatten();
            let Some(directory) = folder else {
                plan.absent.push(presence(listed.join(".git")));
                continue;
            };
            if taken.iter().any(|taken| path_eq(taken, &directory)) {
                continue;
            }
            let name = worktree_name(worktree, &directory);
            match worktree_project(
                ProjectId::new(),
                (root.project, &root.color),
                &directory,
                &name,
            ) {
                Ok(project) => plan.added.push(project),
                Err(error) => log::warn!("worktree {} skipped: {error}", directory.display()),
            }
            taken.push(directory);
        }
        for (project, child) in &root.children {
            if !child.kept
                && child.directory.try_exists().is_ok_and(|exists| !exists)
                && self.removed(*project, &child.directory, worktrees)
            {
                plan.gone.push(*project);
            }
        }
        Ok(plan)
    }

    fn removed(&self, project: ProjectId, directory: &Path, worktrees: &[GitWorktree]) -> bool {
        let folder = resolved(directory);
        let listed = worktrees.iter().find(|worktree| {
            path(&worktree.directory).is_ok_and(|listed| path_eq(&resolved(&listed), &folder))
        });
        let Some(listed) = listed else {
            return true;
        };
        if listed.locked {
            return false;
        }
        containing_device(directory).is_some_and(|device| {
            self.lock()
                .devices
                .get(&project)
                .is_none_or(|known| *known == device)
        })
    }
}

impl Check<'_> {
    fn run(&mut self, registry: &Weak<Registry>) {
        if registry.upgrade().is_none_or(|registry| {
            registry
                .git
                .operations
                .check_projects(&[self.root.project])
                .is_err()
        }) {
            return;
        }
        let absent = self
            .memory
            .settled
            .as_ref()
            .map_or(&[][..], |settled| &settled.absent);
        let Some(scan) = Scan::read(&self.root, absent) else {
            self.memory = Memory::default();
            return;
        };
        let now = Instant::now();
        if self.memory.settled.as_ref() == Some(&scan)
            || self
                .memory
                .failure
                .as_ref()
                .is_some_and(|failure| failure.scan == scan && now < failure.retry)
        {
            return;
        }
        self.sync.remember_devices(
            scan.children
                .iter()
                .filter(|child| child.exists == Some(true))
                .map(|child| (child.project, child.directory.as_path())),
        );
        let repeated = self
            .memory
            .failure
            .take()
            .filter(|failure| failure.scan == scan);
        match self.sync(registry, &scan) {
            Ok(Some(absent)) => {
                self.memory.settled = Some(Scan { absent, ..scan });
            }
            Ok(None) => {}
            Err(error) => {
                let delay = repeated.map_or(RETRY, |failure| {
                    failure.delay.saturating_mul(2).min(LONGEST_RETRY)
                });
                log::warn!(
                    "worktrees of {} not checked, trying again in {} seconds: {error}",
                    self.root.directory.display(),
                    delay.as_secs()
                );
                self.memory.failure = Some(Failure {
                    scan,
                    delay,
                    retry: now + delay,
                });
            }
        }
    }

    fn sync(&self, registry: &Weak<Registry>, scan: &Scan) -> Result<Option<Vec<(PathBuf, bool)>>> {
        scan.readable()?;
        let directory = &self.root.directory;
        if run(directory, &["rev-parse", "--is-inside-work-tree"])? != b"true\n" {
            return Ok(Some(Vec::new()));
        }
        let plan = self.sync.plan(&self.root, &read::worktrees(directory)?)?;
        let Some(registry) = registry.upgrade() else {
            return Ok(None);
        };
        Ok(registry
            .apply_worktree_plan(&self.root, &plan)?
            .then_some(plan.absent))
    }
}

impl Drop for Check<'_> {
    fn drop(&mut self) {
        let memory = std::mem::take(&mut self.memory);
        let mut state = self.sync.lock();
        state.checking.remove(&self.root.project);
        state.memories.insert(self.root.project, memory);
    }
}

impl Scan {
    fn read(root: &WorktreeRoot, absent: &[(PathBuf, bool)]) -> Option<Self> {
        let common = common_directory(&canonicalize(&root.directory).ok()?)?;
        let entries = entries(&common.join("worktrees")).map_err(|error| error.kind());
        Some(Self {
            common,
            entries,
            children: root
                .children
                .iter()
                .map(|(project, child)| {
                    let exists = child.directory.try_exists().ok();
                    Child {
                        project: *project,
                        directory: child.directory.clone(),
                        exists,
                        kept: child.kept && exists == Some(false),
                    }
                })
                .collect(),
            absent: absent
                .iter()
                .map(|(link, _)| presence(link.clone()))
                .collect(),
        })
    }

    fn readable(&self) -> Result<()> {
        match &self.entries {
            Ok(_) => Ok(()),
            Err(kind) => Err(error(format!("Git's worktree records: {kind}"))),
        }
    }
}

impl Registry {
    pub fn start_worktree_sync(self: &Arc<Self>) {
        let registry = Arc::downgrade(self);
        let sync = Arc::clone(&self.git.sync);
        if let Err(error) = thread::Builder::new()
            .name("worktree-sync".into())
            .spawn(move || {
                loop {
                    thread::sleep(INTERVAL);
                    if !sync.round(&registry) {
                        break;
                    }
                }
            })
        {
            log::error!("worktrees made outside Muxy will not appear: {error}");
        }
    }

    fn worktree_roots(&self) -> Option<Vec<WorktreeRoot>> {
        (!self.is_stopping()).then(|| {
            self.catalog
                .worktree_roots(self.open_worktree_tabs().as_ref())
        })
    }

    pub(super) fn worktree_root(&self, project: ProjectId) -> Option<WorktreeRoot> {
        self.worktree_roots()?
            .into_iter()
            .find(|root| root.project == project)
    }

    pub(super) fn sync_listed_worktrees(
        &self,
        root: &WorktreeRoot,
        worktrees: &[GitWorktree],
    ) -> Result<()> {
        if let Some(scan) = Scan::read(root, &[]) {
            scan.readable()?;
            self.apply_worktree_plan(root, &self.git.sync.plan(root, worktrees)?)?;
        }
        Ok(())
    }

    fn apply_worktree_plan(&self, root: &WorktreeRoot, plan: &Plan) -> Result<bool> {
        if plan.added.is_empty() && plan.gone.is_empty() {
            return Ok(true);
        }
        {
            let _operation = self.session_operation();
            if self.is_stopping()
                || self.git.operations.check_projects(&[root.project]).is_err()
                || !self.catalog.sync_worktrees(
                    root,
                    &plan.added,
                    &plan.gone,
                    self.open_worktree_tabs().as_ref(),
                )?
            {
                return Ok(false);
            }
        }
        self.git.sync.remember_devices(
            plan.added
                .iter()
                .map(|project| (project.id, project.directory.as_path())),
        );
        Ok(true)
    }

    pub(super) fn open_worktree_tabs(&self) -> Option<HashSet<ProjectId>> {
        let mut open = HashSet::new();
        for connection in self.live_connections() {
            match connection.worktree_tabs() {
                Some((_, worktrees)) => open.extend(worktrees),
                None if connection.client().kind == ClientKind::Desktop => return None,
                None => {}
            }
        }
        Some(open)
    }

    pub(crate) fn reported_worktree_tabs(&self) -> HashSet<ProjectId> {
        self.live_connections()
            .iter()
            .filter_map(|connection| connection.worktree_tabs())
            .flat_map(|(_, worktrees)| worktrees)
            .collect()
    }

    pub(crate) fn report_worktree_tabs(
        &self,
        connection: &crate::connection::Connection,
        app: OperationId,
        worktrees: &BTreeSet<ProjectId>,
    ) -> Result<()> {
        let _operation = self.session_operation();
        for other in self.notifier.connections() {
            if other.worktree_tabs().is_some_and(|(known, _)| known == app) {
                other.report_worktree_tabs(app, worktrees.clone());
            }
        }
        connection.report_worktree_tabs(app, worktrees.clone());
        self.catalog.save_worktree_tabs(app, worktrees)
    }

    fn keep_connected_worktree_tabs(&self) {
        {
            let mut state = self.git.sync.lock();
            if state
                .tabs_saved
                .is_some_and(|saved| saved.elapsed() < TABS_SAVED)
            {
                return;
            }
            state.tabs_saved = Some(Instant::now());
        }
        let _operation = self.session_operation();
        for connection in self.live_connections() {
            self.keep_worktree_tabs(&connection);
        }
    }

    pub(crate) fn keep_worktree_tabs(&self, connection: &crate::connection::Connection) {
        if let Some((app, worktrees)) = connection.worktree_tabs()
            && let Err(error) = self.catalog.save_worktree_tabs(app, &worktrees)
        {
            log::error!("open worktree tabs could not be saved: {error}");
        }
    }
}

fn common_directory(directory: &Path) -> Option<PathBuf> {
    let (folder, marker, metadata) = directory.ancestors().find_map(|folder| {
        let marker = folder.join(".git");
        let metadata = fs::metadata(&marker).ok()?;
        Some((folder, marker, metadata))
    })?;
    if metadata.is_dir() {
        return Some(marker);
    }
    let link = fs::read(&marker).ok().filter(|_| metadata.is_file())?;
    let git = folder.join(git_path(link.strip_prefix(b"gitdir: ")?).ok()?);
    let common = fs::read(git.join("commondir"))
        .ok()
        .and_then(|common| git_path(&common).ok());
    Some(match common {
        Some(common) => git.join(common),
        None => git,
    })
}

fn entries(folder: &Path) -> io::Result<Vec<Entry>> {
    let listing = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        listing => listing?,
    };
    let mut entries = Vec::new();
    for entry in listing {
        let entry = entry?;
        let folder = entry.path();
        let linked = match fs::metadata(folder.join("gitdir")) {
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                None
            }
            metadata => Some(metadata?.modified()?),
        };
        entries.push(Entry {
            name: entry.file_name(),
            linked,
            locked: linked.is_some() && folder.join("locked").try_exists()?,
        });
    }
    entries.sort_unstable();
    Ok(entries)
}

fn resolved(directory: &Path) -> PathBuf {
    canonicalize(directory)
        .ok()
        .or_else(|| {
            Some(
                canonicalize(directory.parent()?)
                    .ok()?
                    .join(directory.file_name()?),
            )
        })
        .unwrap_or_else(|| directory.to_path_buf())
}

fn presence(link: PathBuf) -> (PathBuf, bool) {
    let exists = link.exists();
    (link, exists)
}

fn containing_device(directory: &Path) -> Option<u64> {
    FileId::of_path(directory.parent()?)
        .ok()
        .map(FileId::device)
}
