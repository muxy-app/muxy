use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use muxy_app_core::{Branch, Direction, Layout, PaneId};
use muxy_protocol::{
    CatalogPage, ExitReason, OperationId, ProjectId, ServerIdentity, ServerPath, SessionId,
};
use serde::{Deserialize, Serialize};

pub(crate) type Result<T = ()> = std::result::Result<T, String>;
pub(crate) const MAX_PANES: usize = 256;
const MAX_TABS: usize = 64;
const MAX_SPLIT_PANES: usize = 16;
const MAX_TITLE_CHARS: usize = 64;
const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct State {
    version: u8,
    #[serde(default)]
    pub catalog_revision: u64,
    #[serde(default)]
    pub layout_id: Option<OperationId>,
    #[serde(default)]
    pub reference_revision: u64,
    pub server: ServerIdentity,
    #[serde(default)]
    pub active: Option<ProjectId>,
    pub projects: BTreeMap<ProjectId, Project>,
    pub discards: Vec<Discard>,
    #[serde(default)]
    pub close_operations: BTreeMap<SessionId, OperationId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Tab {
    pub layout: Layout,
    pub focus: PaneId,
    pub zoom: bool,
    pub panes: BTreeMap<PaneId, Pane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pane {
    pub session: Option<SessionId>,
    pub creation: Option<OperationId>,
    pub directory: ServerPath,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<ExitReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_from: Option<SessionId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Discard {
    Session(SessionId),
    Creation(OperationId),
}

impl State {
    pub(crate) fn new(catalog: &CatalogPage) -> Self {
        Self {
            version: 1,
            catalog_revision: 0,
            layout_id: Some(OperationId::new()),
            reference_revision: 0,
            server: catalog.server,
            active: catalog.projects.first().map(|project| project.id),
            projects: BTreeMap::new(),
            discards: Vec::new(),
            close_operations: BTreeMap::new(),
        }
    }

    pub(crate) fn reconcile(&mut self, catalog: &CatalogPage) -> Result {
        if self.server != catalog.server {
            return Err("This TUI layout belongs to a different server. Move tui-state.json aside to start a new layout.".into());
        }
        if catalog.revision < self.catalog_revision {
            return Ok(());
        }
        self.catalog_revision = catalog.revision;
        self.projects
            .retain(|id, _| catalog.projects.iter().any(|project| project.id == *id));
        if self
            .active
            .is_none_or(|active| !catalog.projects.iter().any(|project| project.id == active))
        {
            self.active = catalog
                .projects
                .iter()
                .find(|project| !project.hidden)
                .or_else(|| catalog.projects.first())
                .map(|project| project.id);
        }
        if let Some(active) = self.active {
            self.open(active, catalog)?;
        }
        Ok(())
    }

    pub(crate) fn open(&mut self, id: ProjectId, catalog: &CatalogPage) -> Result {
        let project = catalog
            .projects
            .iter()
            .find(|project| project.id == id)
            .ok_or("Project is no longer available")?;
        self.active = Some(id);
        if let std::collections::btree_map::Entry::Vacant(entry) = self.projects.entry(id) {
            entry.insert(Project::default());
            self.new_pane(None, project.directory.clone(), None)?;
        }
        Ok(())
    }

    pub(crate) fn active_project(&self) -> Option<&Project> {
        self.projects.get(&self.active?)
    }

    fn active_project_mut(&mut self) -> Option<&mut Project> {
        self.projects.get_mut(&self.active?)
    }

    pub(crate) fn tab(&self) -> Option<&Tab> {
        let project = self.active_project()?;
        project.tabs.get(project.active)
    }

    pub(crate) fn tab_mut(&mut self) -> Option<&mut Tab> {
        let project = self.active_project_mut()?;
        project.tabs.get_mut(project.active)
    }

    pub(crate) fn selection(&self) -> (Option<ProjectId>, Option<PaneId>) {
        (self.active, self.tab().map(|tab| tab.focus))
    }

    pub(crate) fn tab_selection(&self, index: usize) -> Option<(ProjectId, Option<PaneId>)> {
        let active = self.active?;
        Some((
            active,
            Some(self.projects.get(&active)?.tabs.get(index)?.focus),
        ))
    }

    pub(crate) fn cycle_selection(&self, forward: bool) -> Option<(ProjectId, Option<PaneId>)> {
        let project = self.active_project()?;
        let count = project.tabs.len();
        if count == 0 {
            return None;
        }
        self.tab_selection((project.active + if forward { 1 } else { count - 1 }) % count)
    }

    pub(crate) fn select(&mut self, (id, pane): (ProjectId, Option<PaneId>)) -> Result {
        let project = self
            .projects
            .get_mut(&id)
            .ok_or("Project is no longer available")?;
        if let Some(pane) = pane {
            let index = project
                .tabs
                .iter()
                .position(|tab| tab.panes.contains_key(&pane))
                .ok_or("Pane was closed in another instance")?;
            project.active = index;
            project.tabs[index].focus = pane;
        }
        self.active = Some(id);
        Ok(())
    }

    pub(crate) fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.projects
            .values()
            .flat_map(|project| &project.tabs)
            .find_map(|tab| tab.panes.get(&id))
    }

    pub(crate) fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.projects
            .values_mut()
            .flat_map(|project| &mut project.tabs)
            .find_map(|tab| tab.panes.get_mut(&id))
    }

    pub(crate) fn new_pane(
        &mut self,
        split: Option<Direction>,
        directory: ServerPath,
        session: Option<SessionId>,
    ) -> Result<PaneId> {
        if self
            .projects
            .values()
            .flat_map(|project| &project.tabs)
            .map(|tab| tab.panes.len())
            .sum::<usize>()
            >= MAX_PANES
        {
            return Err("TUI pane limit reached".into());
        }
        let id = PaneId::new();
        let pane = Pane {
            session,
            creation: session.is_none().then(|| id.creation_token()),
            directory,
            error: None,
            failure: None,
            resume_from: None,
        };
        let project = self.active_project_mut().ok_or("No active project")?;
        if let Some(direction) = split {
            let tab = project
                .tabs
                .get_mut(project.active)
                .ok_or("Create a tab before splitting")?;
            if tab.panes.len() >= MAX_SPLIT_PANES {
                return Err("Split pane limit reached".into());
            }
            tab.layout.split(tab.focus, id, direction);
            tab.panes.insert(id, pane);
            tab.focus = id;
            tab.zoom = false;
        } else {
            if project.tabs.len() >= MAX_TABS {
                return Err("Tab limit reached".into());
            }
            project.tabs.push(Tab {
                layout: Layout::Leaf(id),
                focus: id,
                zoom: false,
                panes: BTreeMap::from([(id, pane)]),
                title: None,
            });
            project.active = project.tabs.len() - 1;
        }
        Ok(id)
    }

    pub(crate) fn close(&mut self, id: PaneId) -> Result {
        if self.discards.len() >= MAX_PANES {
            return Err("Pending terminal closures must finish before closing another pane".into());
        }
        let tab = self
            .tab_mut()
            .filter(|tab| tab.panes.contains_key(&id))
            .ok_or("Pane is no longer active")?;
        let pane = tab.remove_pane(id).ok_or("Pane is no longer available")?;
        tab.zoom = false;
        if tab.panes.is_empty()
            && let Some(project) = self.active_project_mut()
        {
            project.tabs.remove(project.active);
            project.active = project.active.min(project.tabs.len().saturating_sub(1));
        }
        let discard = pane
            .session
            .map(Discard::Session)
            .or_else(|| pane.creation.map(Discard::Creation));
        if let Some(discard) = discard
            && !self.discards.contains(&discard)
            && !matches!(discard, Discard::Session(session) if self.session_references().contains(&session))
        {
            self.discards.push(discard);
        }
        Ok(())
    }

    pub(crate) fn close_tab(&mut self, pane: PaneId) -> Result {
        let index = self.tab_index(pane)?;
        let project = self.active_project_mut().ok_or("No active project")?;
        project.active = index;
        let panes: Vec<_> = project.tabs[index].panes.keys().copied().collect();
        for id in panes {
            self.close(id)?;
        }
        Ok(())
    }

    pub(crate) fn move_tab(&mut self, pane: PaneId, forward: bool) -> Result {
        let index = self.tab_index(pane)?;
        let project = self.active_project_mut().ok_or("No active project")?;
        let Some(other) = (if forward {
            index
                .checked_add(1)
                .filter(|other| *other < project.tabs.len())
        } else {
            index.checked_sub(1)
        }) else {
            return Ok(());
        };
        project.tabs.swap(index, other);
        if project.active == index {
            project.active = other;
        } else if project.active == other {
            project.active = index;
        }
        Ok(())
    }

    pub(crate) fn rename_tab(&mut self, pane: PaneId, title: Option<String>) -> Result {
        let index = self.tab_index(pane)?;
        let title = title
            .map(|title| {
                title
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(MAX_TITLE_CHARS)
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .filter(|title| !title.is_empty());
        if let Some(project) = self.active_project_mut() {
            project.tabs[index].title = title;
        }
        Ok(())
    }

    fn tab_index(&self, pane: PaneId) -> Result<usize> {
        self.active_project()
            .and_then(|project| {
                project
                    .tabs
                    .iter()
                    .position(|tab| tab.panes.contains_key(&pane))
            })
            .ok_or_else(|| "Tab was closed in another instance".into())
    }

    pub(crate) fn session_references(&self) -> Vec<SessionId> {
        self.projects
            .values()
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| tab.panes.values())
            .filter_map(|pane| pane.session)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(crate) fn close_sessions(&mut self, sessions: &BTreeSet<SessionId>) {
        for project in self.projects.values_mut() {
            for index in (0..project.tabs.len()).rev() {
                let tab = &mut project.tabs[index];
                let removed: Vec<_> = tab
                    .panes
                    .iter()
                    .filter(|(_, pane)| {
                        pane.failure.is_none()
                            && pane
                                .session
                                .is_some_and(|session| sessions.contains(&session))
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in removed {
                    tab.remove_pane(id);
                }
                if tab.panes.is_empty() {
                    project.tabs.remove(index);
                    if index < project.active {
                        project.active -= 1;
                    }
                }
            }
            project.active = project.active.min(project.tabs.len().saturating_sub(1));
        }
    }

    pub(crate) fn fail_sessions(&mut self, sessions: &BTreeMap<SessionId, ExitReason>) {
        let panes = self
            .projects
            .values_mut()
            .flat_map(|project| &mut project.tabs)
            .flat_map(|tab| tab.panes.values_mut());
        for pane in panes {
            if let Some(reason) = pane.session.and_then(|session| sessions.get(&session)) {
                pane.failure.get_or_insert(*reason);
            }
        }
    }

    pub(crate) fn renew_sessions(&mut self, sessions: &BTreeSet<SessionId>) {
        let panes = self
            .projects
            .values_mut()
            .flat_map(|project| &mut project.tabs)
            .flat_map(|tab| tab.panes.values_mut());
        for pane in panes {
            let ended = pane.failure.is_none()
                && pane
                    .session
                    .is_some_and(|session| sessions.contains(&session));
            let unstarted = pane.resume_from.is_some() && pane.error.is_some();
            if ended {
                pane.resume_from = pane.session.take();
            }
            if ended || unstarted {
                pane.error = None;
                pane.creation = Some(OperationId::new());
            }
        }
    }

    pub(crate) fn moved_folders(
        &self,
        folder: impl Fn(SessionId) -> Option<ServerPath>,
    ) -> BTreeMap<SessionId, ServerPath> {
        self.projects
            .values()
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| tab.panes.values())
            .filter_map(|pane| {
                let session = pane.session?;
                let directory = folder(session)?;
                (directory.is_absolute() && directory != pane.directory)
                    .then_some((session, directory))
            })
            .collect()
    }

    pub(crate) fn move_folders(&mut self, folders: &BTreeMap<SessionId, ServerPath>) {
        let panes = self
            .projects
            .values_mut()
            .flat_map(|project| &mut project.tabs)
            .flat_map(|tab| tab.panes.values_mut());
        for pane in panes {
            if let Some(directory) = pane.session.and_then(|session| folders.get(&session)) {
                pane.directory.clone_from(directory);
            }
        }
    }

    pub(crate) fn has_failed(&self, session: SessionId) -> bool {
        self.projects
            .values()
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| tab.panes.values())
            .any(|pane| pane.session == Some(session) && pane.failure.is_some())
    }

    fn prepare_closes(&mut self) {
        self.close_operations
            .retain(|session, _| self.discards.contains(&Discard::Session(*session)));
        for discard in &self.discards {
            if let Discard::Session(session) = discard {
                self.close_operations.entry(*session).or_default();
            }
        }
    }

    pub(crate) fn focus(&mut self, direction: Direction) {
        if let Some(tab) = self.tab_mut()
            && let Some(next) = tab.layout.neighbor(tab.focus, direction)
        {
            tab.focus = next;
        }
    }

    pub(crate) fn cycle_pane(&mut self, forward: bool) {
        if let Some(tab) = self.tab_mut() {
            let leaves = tab.layout.leaves();
            if let Some(index) = leaves.iter().position(|id| *id == tab.focus) {
                let count = leaves.len();
                tab.focus = leaves[(index + if forward { 1 } else { count - 1 }) % count];
            }
        }
    }

    pub(crate) fn resize(&mut self, direction: Direction) -> Result {
        let tab = self.tab_mut().ok_or("No pane to resize")?;
        tab.layout.resize(tab.focus, direction, 0.05);
        Ok(())
    }

    pub(crate) fn set_ratio(&mut self, first: PaneId, second: PaneId, ratio: f32) -> Result {
        let tab = self.tab_mut().ok_or("No pane to resize")?;
        let path = split_between(&tab.layout, first, second, &mut Vec::new())
            .ok_or("Split is no longer available")?;
        tab.layout
            .set_ratio(&path, ratio)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn validate(&self) -> Result {
        if self.version != 1
            || self.projects.len() > muxy_protocol::MAX_PROJECTS
            || self.discards.len() > MAX_PANES
        {
            return Err("Invalid TUI state version or size".into());
        }
        let mut ids = BTreeSet::new();
        let mut sessions = BTreeSet::new();
        let mut creations = BTreeSet::new();
        for project in self.projects.values() {
            if project.tabs.len() > MAX_TABS || project.active >= project.tabs.len().max(1) {
                return Err("Invalid TUI tabs".into());
            }
            for tab in &project.tabs {
                if tab.title.as_ref().is_some_and(|title| {
                    title.is_empty()
                        || title.chars().count() > MAX_TITLE_CHARS
                        || title.chars().any(char::is_control)
                }) {
                    return Err("Invalid TUI tab title".into());
                }
                let leaves = tab.layout.leaves();
                if leaves.len() > MAX_SPLIT_PANES
                    || tab.panes.len() != leaves.len()
                    || !tab.panes.contains_key(&tab.focus)
                    || !leaves
                        .iter()
                        .all(|id| ids.insert(*id) && tab.panes.contains_key(id))
                {
                    return Err("Invalid TUI pane layout".into());
                }
                tab.layout.validate().map_err(|error| error.to_string())?;
                for pane in tab.panes.values() {
                    sessions.extend(pane.session);
                    if pane.session.is_some() && pane.creation.is_some()
                        || pane.creation.is_some_and(|id| !creations.insert(id))
                        || (pane.session.is_none()
                            && pane.creation.is_none()
                            && pane.error.is_none())
                        || pane.error.as_ref().is_some_and(|error| error.len() > 4096)
                    {
                        return Err("Invalid TUI session reference".into());
                    }
                    muxy_protocol::validate_path(&pane.directory)
                        .map_err(|error| format!("Invalid TUI directory: {error:?}"))?;
                }
            }
        }
        if ids.len() > MAX_PANES {
            return Err("TUI pane limit exceeded".into());
        }
        for (index, discard) in self.discards.iter().enumerate() {
            let visible = match discard {
                Discard::Session(id) => sessions.contains(id),
                Discard::Creation(id) => creations.contains(id),
            };
            if visible || self.discards[..index].contains(discard) {
                return Err("Invalid pending TUI closure".into());
            }
        }
        Ok(())
    }
}

impl Tab {
    fn remove_pane(&mut self, id: PaneId) -> Option<Pane> {
        let pane = self.panes.remove(&id)?;
        let neighbor = self.layout.nearest(id);
        self.layout.remove(id);
        if self.focus == id {
            self.focus = neighbor
                .or_else(|| self.layout.leaves().first().copied())
                .unwrap_or(id);
            self.zoom = false;
        }
        Some(pane)
    }
}

fn split_between(
    layout: &Layout,
    first: PaneId,
    second: PaneId,
    path: &mut Vec<Branch>,
) -> Option<Vec<Branch>> {
    let Layout::Split {
        first: a,
        second: b,
        ..
    } = layout
    else {
        return None;
    };
    if a.contains(first) && b.contains(second) {
        return Some(path.clone());
    }
    let (branch, child) = if a.contains(first) {
        (Branch::First, a)
    } else {
        (Branch::Second, b)
    };
    path.push(branch);
    let found = split_between(child, first, second, path);
    path.pop();
    found
}

pub(crate) struct Store {
    path: PathBuf,
    pub state: State,
    blocked: bool,
    saved: bool,
}

impl Store {
    pub(crate) fn ready(&self) -> Result {
        if self.blocked {
            Err("TUI storage needs repair before further session actions".into())
        } else {
            Ok(())
        }
    }
    pub(crate) fn load(directory: &Path, catalog: &CatalogPage) -> Result<Self> {
        muxy_core::files::private_dir(directory)
            .map_err(|error| format!("Cannot create {}: {error}", directory.display()))?;
        let path = directory.join("tui-state.json");
        let _guard = state_lock(&path)?;
        let saved = read_state(&path)?;
        Ok(Self {
            path,
            saved: saved.is_some(),
            state: saved.unwrap_or_else(|| State::new(catalog)),
            blocked: false,
        })
    }

    fn read_latest(&mut self) -> Result {
        let latest = match read_state(&self.path) {
            Ok(Some(state)) => state,
            Ok(None) if !self.saved => return Ok(()),
            Ok(None) => {
                self.blocked = true;
                return Err(
                    "The shared TUI state disappeared; restore it before continuing".into(),
                );
            }
            Err(error) => {
                self.blocked = true;
                return Err(error);
            }
        };
        if latest.server != self.state.server {
            self.blocked = true;
            return Err("The shared TUI state belongs to another server".into());
        }
        self.state = latest;
        self.saved = true;
        Ok(())
    }

    pub(crate) fn start(
        &mut self,
        catalog: &mut CatalogPage,
        opening: Option<ProjectId>,
        create: impl FnOnce(muxy_protocol::ProjectDescriptor) -> Result<CatalogPage>,
    ) -> Result {
        self.change_with_saved(|state, saved| {
            if !saved {
                let project = if let Some(id) = opening {
                    id
                } else if let Some(home) = catalog.projects.iter().find(|project| {
                    project.parent_id.is_none() && project.directory == catalog.home_directory
                }) {
                    home.id
                } else {
                    let mut home =
                        muxy_protocol::ProjectDescriptor::new(catalog.home_directory.clone(), []);
                    home.name = "Home".into();
                    let id = home.id;
                    *catalog = create(home)?;
                    id
                };
                state.open(project, catalog)?;
            }
            state.reconcile(catalog)?;
            if saved && let Some(project) = opening {
                state.open(project, catalog)?;
            }
            Ok(())
        })
    }

    pub(crate) fn change<T>(&mut self, change: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        self.change_with_saved(|state, _| change(state))
    }

    fn change_with_saved<T>(
        &mut self,
        change: impl FnOnce(&mut State, bool) -> Result<T>,
    ) -> Result<T> {
        if self.blocked {
            return Err("TUI state could not be restored after a failed save. Detach and repair its storage before continuing.".into());
        }
        let _guard = state_lock(&self.path)?;
        self.read_latest()?;
        let mut next = self.state.clone();
        let result = change(&mut next, self.saved)?;
        next.layout_id.get_or_insert_default();
        if next.session_references() != self.state.session_references() {
            next.reference_revision = next
                .reference_revision
                .checked_add(1)
                .ok_or("TUI reference revisions exhausted")?;
        }
        next.prepare_closes();
        next.validate()?;
        if next != self.state || !self.path.exists() {
            if let Err(error) = persist(&self.path, &next) {
                if persist(&self.path, &self.state).is_err() {
                    self.blocked = true;
                }
                return Err(format!("Could not save TUI state: {error}"));
            }
            self.state = next;
            self.saved = true;
        }
        Ok(result)
    }
}

fn state_lock(path: &Path) -> Result<File> {
    let file = muxy_core::files::private_file()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_file_name("tui.lock"))
        .map_err(|error| error.to_string())?;
    muxy_core::file_lock::acquire_file(&file, std::time::Duration::from_secs(2))
        .map_err(|error| format!("Shared TUI state is busy: {error}"))?;
    Ok(file)
}

fn read_state(path: &Path) -> Result<Option<State>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("TUI state must be a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_STATE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err("TUI state file is too large".into());
    }
    let state: State = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Cannot read tui-state.json: {error}"))?;
    state.validate()?;
    Ok(Some(state))
}

fn persist(path: &Path, state: &State) -> io::Result<()> {
    let bytes = serde_json::to_vec(state)?;
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err(io::Error::other("TUI state file is too large"));
    }
    muxy_core::fs::write_atomic(path, &bytes, 0o600).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxy_protocol::ProjectDescriptor;

    fn catalog() -> CatalogPage {
        let project = ProjectId::new();
        CatalogPage {
            server: ServerIdentity::new(),
            home_directory: ServerPath(b"/tmp".to_vec()),
            revision: 0,
            next: None,
            projects: vec![ProjectDescriptor {
                id: project,
                home: false,
                name: "Alpha".into(),
                icon: None,
                logo: None,
                color: "#808080".into(),
                directory: ServerPath(b"/tmp".to_vec()),
                kind: None,
                parent_id: None,
                hidden: false,
            }],
        }
    }

    fn pending_pane() -> Pane {
        Pane {
            session: None,
            creation: Some(OperationId::new()),
            directory: ServerPath(b"/tmp".to_vec()),
            error: None,
            failure: None,
            resume_from: None,
        }
    }

    fn pane_id(number: u128) -> Result<PaneId> {
        format!("{number:032x}")
            .parse()
            .map_err(|error: <PaneId as std::str::FromStr>::Err| error.to_string())
    }

    #[test]
    fn losing_the_open_project_does_not_open_a_hidden_worktree() -> Result {
        let mut catalog = catalog();
        let mut state = State::new(&catalog);
        state.reconcile(&catalog)?;
        let mut hidden = catalog.projects.remove(0);
        let mut shown = hidden.clone();
        hidden.id = ProjectId::new();
        hidden.hidden = true;
        shown.id = ProjectId::new();
        let expected = shown.id;
        catalog.projects = vec![hidden, shown];
        catalog.revision += 1;

        state.reconcile(&catalog)?;

        assert_eq!(state.active, Some(expected));
        Ok(())
    }

    #[test]
    fn ended_sessions_close_without_discarding_but_closed_ones_discard() -> Result {
        let catalog = catalog();
        let mut state = State::new(&catalog);
        state.reconcile(&catalog)?;
        let first = state.tab().ok_or("tab")?.focus;
        let [ended, closed] =
            [1, 2].map(|id| SessionId::from(std::num::NonZeroU64::MIN.saturating_add(id)));
        let ended_pane = state.new_pane(
            Some(Direction::Right),
            ServerPath(b"/tmp".to_vec()),
            Some(ended),
        )?;

        state.close_sessions(&BTreeSet::from([ended]));

        let tab = state.tab().ok_or("tab")?;
        assert!(!tab.panes.contains_key(&ended_pane));
        assert_eq!(tab.focus, first);
        assert_eq!(state.discards, []);
        state.validate()?;

        let closed_pane = state.new_pane(
            Some(Direction::Right),
            ServerPath(b"/tmp".to_vec()),
            Some(closed),
        )?;
        state.close(closed_pane)?;
        assert_eq!(state.discards, [Discard::Session(closed)]);
        state.validate()
    }

    #[test]
    fn closing_the_focused_pane_focuses_its_neighbor() -> Result {
        let catalog = catalog();
        let mut state = State::new(&catalog);
        let [left, middle, right] = [pane_id(1)?, pane_id(2)?, pane_id(3)?];
        let mut layout = Layout::Leaf(left);
        layout.split(left, middle, Direction::Right);
        layout.split(middle, right, Direction::Right);
        let project = catalog.projects[0].id;
        state.projects.insert(
            project,
            Project {
                tabs: vec![Tab {
                    layout,
                    focus: middle,
                    zoom: false,
                    panes: [left, middle, right]
                        .into_iter()
                        .map(|id| (id, pending_pane()))
                        .collect(),
                    title: None,
                }],
                active: 0,
            },
        );

        state.close(middle)?;

        let tab = state.tab().ok_or("tab")?;
        assert_eq!(tab.focus, right);
        assert_eq!(tab.layout.leaves(), [left, right]);
        state.validate()
    }

    #[test]
    fn first_launch_creates_home_once_and_an_empty_saved_layout_stays_empty() -> Result {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut catalog = catalog();
        catalog.projects[0].directory = ServerPath::from("/work");
        let mut first = Store::load(directory.path(), &catalog)?;
        let mut concurrent = Store::load(directory.path(), &catalog)?;
        assert_eq!(
            first.start(&mut catalog, None, |_| Err("write denied".into())),
            Err("write denied".into())
        );
        assert!(!first.path.exists());
        let mut created = catalog.clone();
        first.start(&mut catalog, None, |home| {
            created.revision += 1;
            created.projects.push(home);
            Ok(created)
        })?;
        assert_eq!(first.state.active, Some(catalog.projects[1].id));
        assert_eq!(first.state.projects.len(), 1);
        assert_eq!(
            first
                .state
                .tab()
                .ok_or("tab")?
                .panes
                .values()
                .next()
                .ok_or("pane")?
                .directory,
            catalog.home_directory
        );
        catalog.projects.clear();
        catalog.revision += 1;
        concurrent.start(&mut catalog, None, |_| Err("recreated Home".into()))?;
        let mut restored = Store::load(directory.path(), &catalog)?;
        restored.start(&mut catalog, None, |_| Err("recreated Home".into()))?;
        assert!(restored.state.active.is_none());
        assert!(restored.state.projects.is_empty());
        Ok(())
    }

    #[test]
    fn first_launch_reuses_a_renamed_home_unless_a_project_was_requested() -> Result {
        let mut catalog = catalog();
        let work = ProjectDescriptor::new(ServerPath::from("/work"), []);
        let home = catalog.projects[0].id;
        catalog.projects.insert(0, work.clone());
        for opening in [None, Some(work.id)] {
            let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
            let mut store = Store::load(directory.path(), &catalog)?;
            store.start(&mut catalog, opening, |_| Err("duplicate Home".into()))?;
            assert_eq!(store.state.active, opening.or(Some(home)));
            assert_eq!(store.state.projects.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn invalid_state_is_reported_without_overwriting_it() -> Result {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let path = directory.path().join("tui-state.json");
        std::fs::write(&path, b"not json").map_err(|error| error.to_string())?;
        assert!(Store::load(directory.path(), &catalog()).is_err());
        assert_eq!(
            std::fs::read(&path).map_err(|error| error.to_string())?,
            b"not json"
        );
        Ok(())
    }

    #[test]
    fn stale_instances_merge_changes_and_retries_do_not_remove_another_close_intent() -> Result {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let catalog = catalog();
        let mut first = Store::load(directory.path(), &catalog)?;
        let mut second = Store::load(directory.path(), &catalog)?;
        first.change(|state| state.reconcile(&catalog))?;
        second.change(|state| state.reconcile(&catalog))?;
        assert_eq!(first.state, second.state);
        let project = catalog.projects[0].id;
        let original = (
            first.state.selection().0.ok_or("active")?,
            first.state.selection().1,
        );
        let added =
            first.change(|state| state.new_pane(None, ServerPath(b"/tmp".to_vec()), None))?;
        let split = second.change(|state| {
            state.select(original)?;
            state.new_pane(Some(Direction::Right), ServerPath(b"/tmp".to_vec()), None)
        })?;
        let mut saved = Store::load(directory.path(), &catalog)?;
        assert_eq!(saved.state.projects[&project].tabs.len(), 2);
        assert_eq!(saved.state.tab().ok_or("tab")?.panes.len(), 2);
        first.change(|state| {
            state.select((project, Some(added)))?;
            state.close(added)
        })?;
        second.change(|state| {
            state.select((project, Some(split)))?;
            state.close(split)
        })?;
        saved.change(|_| Ok(()))?;
        let first_discard = saved.state.discards[0];
        let second_discard = saved.state.discards[1];
        for store in [&mut first, &mut second] {
            store.change(|state| {
                state.discards.retain(|pending| *pending != first_discard);
                Ok(())
            })?;
        }
        saved.change(|_| Ok(()))?;
        assert_eq!(saved.state.discards, vec![second_discard]);
        Ok(())
    }
}
