use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use muxy_core::sync::{Unpoison, lock};
use muxy_protocol::{
    ErrorCode, HistoryCursor, HistoryPage, SavedScreen, ServerPath, SessionId, SessionInfo, Size,
    TerminalColors, validate_size,
};

use crate::archive::Archive;
use crate::connection::Connection;
use crate::error::ServerError;
use crate::notifier::Notifier;
use crate::references::{Owners, SharedReferences};
use crate::session::{self, SessionHandle};
use crate::settings::ServerSettings;
use crate::spawn::spawn_shell;

type Sessions = Arc<Mutex<State>>;

#[derive(Debug, Default)]
struct State {
    sessions: BTreeMap<SessionId, SessionHandle>,
    starting: HashSet<SessionId>,
    ended: HashSet<SessionId>,
    stopping: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Launch {
    pub(crate) colors: Option<TerminalColors>,
    pub(crate) environment: BTreeMap<String, String>,
    pub(crate) resume_from: Option<SessionId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServerEvent {
    StopRequested,
    RestartRequested,
}

#[derive(Debug)]
pub struct Registry {
    pub(crate) activity: Arc<crate::activity::Activity>,
    pub(crate) catalog: Arc<crate::catalog::Catalog>,
    pub(crate) git: crate::git::Git,
    pub(crate) files: crate::files::Files,
    uploads: crate::uploads::Uploads,
    pub(crate) operations: Mutex<Owners>,
    pub(crate) notifier: Arc<Notifier>,
    settings: Mutex<ServerSettings>,
    settings_write: Mutex<()>,
    persist: crate::settings::Persistence,
    shell_integration: Option<crate::ShellIntegration>,
    events: Sender<ServerEvent>,
    sessions: Sessions,
    completed: Arc<Condvar>,
    archive: Archive,
    resumes: crate::resume::Store,
    pub(crate) remote: crate::RemoteAccess,
    pub(crate) push: crate::push::Push,
}

impl Registry {
    pub fn new(settings: ServerSettings, events: Sender<ServerEvent>) -> Self {
        let notifier = Arc::new(Notifier::default());
        let mut remote = crate::RemoteAccess::memory();
        remote.set_notifier(Arc::clone(&notifier));
        Self {
            activity: Arc::new(crate::activity::Activity::new(Arc::clone(&notifier))),
            catalog: Arc::new(crate::catalog::Catalog::memory(Arc::clone(&notifier))),
            operations: Mutex::default(),
            git: crate::git::Git::default(),
            files: crate::files::Files::default(),
            uploads: crate::uploads::Uploads::system(),
            notifier,
            archive: Archive::memory(),
            resumes: crate::resume::Store::default(),
            settings: Mutex::new(settings),
            settings_write: Mutex::new(()),
            persist: crate::settings::Persistence(Box::new(|_| Ok(()))),
            shell_integration: None,
            events,
            sessions: Sessions::default(),
            completed: Arc::default(),
            remote,
            push: crate::push::Push::default(),
        }
    }

    pub fn persistent(
        settings: ServerSettings,
        events: Sender<ServerEvent>,
        directory: &Path,
    ) -> io::Result<Self> {
        Self::persistent_with_import(settings, events, directory, crate::LegacyImport::default())
    }

    pub fn persistent_with_import(
        settings: ServerSettings,
        events: Sender<ServerEvent>,
        directory: &Path,
        legacy: crate::LegacyImport,
    ) -> io::Result<Self> {
        let archive = Archive::open(directory, settings.history_budget_bytes)?;
        let resumes = crate::resume::Store::open(directory)?;
        let registry = Self::new(settings, events);
        let notifier = &registry.notifier;
        let registry = Self {
            catalog: Arc::new(crate::catalog::Catalog::open(
                directory,
                &archive,
                legacy,
                Arc::clone(notifier),
            )?),
            activity: Arc::new(crate::activity::Activity::open(
                directory,
                Arc::clone(notifier),
            )?),
            archive,
            resumes,
            ..registry
        };
        registry.resume_git();
        registry.resume_cleanup().map_err(io::Error::other)?;
        if let Err(error) = registry.prune_expired_sessions() {
            log::error!("session retention cleanup failed: {error}");
        }
        registry
            .resumes
            .retain(|session| registry.archive.contains(session));
        Ok(registry)
    }

    pub fn server_info(&self) -> muxy_protocol::ServerInfo {
        muxy_protocol::ServerInfo {
            unreadable: self
                .catalog
                .unreadable()
                .into_iter()
                .chain(self.remote.unreadable())
                .cloned()
                .collect(),
            ..muxy_protocol::ServerInfo::current()
        }
    }

    pub fn catalog_revision(&self) -> u64 {
        self.catalog.revision()
    }

    pub fn read_catalog(
        &self,
        after: Option<muxy_protocol::ProjectId>,
        revision: Option<u64>,
    ) -> Result<muxy_protocol::WireCatalogPage, ServerError> {
        self.catalog.page(after, revision)
    }

    pub fn list_project_sessions(
        &self,
        project: muxy_protocol::ProjectId,
        after: Option<SessionId>,
        revision: Option<u64>,
    ) -> Result<muxy_protocol::ProjectSessions, ServerError> {
        self.project_sessions_for(project, after, revision, None)
    }

    pub(crate) fn sessions_revision(&self) -> u64 {
        self.notifier.sessions_revision()
    }

    pub(crate) fn project_sessions_for(
        &self,
        project: muxy_protocol::ProjectId,
        after: Option<SessionId>,
        revision: Option<u64>,
        requester: Option<&Connection>,
    ) -> Result<muxy_protocol::ProjectSessions, ServerError> {
        let _operation = self.session_operation();
        let current = self.sessions_revision();
        let changed = || {
            ServerError::new(
                ErrorCode::CatalogChanged,
                "sessions changed; restart the page fetch",
            )
        };
        if revision.is_some_and(|revision| revision != current) {
            return Err(changed());
        }
        let mut page = self.catalog.list_project(project, after, None)?;
        let connections = self.notifier.connections();
        for session in &mut page.sessions {
            if matches!(
                session.status,
                muxy_protocol::SessionStatus::Live | muxy_protocol::SessionStatus::Starting
            ) {
                session.owner = connections
                    .iter()
                    .filter_map(|connection| connection.participation(session.info.id))
                    .min_by_key(|(order, _)| *order)
                    .map(|(_, client)| client);
                session.attached = requester
                    .is_some_and(|connection| connection.participation(session.info.id).is_some());
            }
        }
        if current != self.sessions_revision() {
            return Err(changed());
        }
        page.revision = current;
        Ok(page)
    }

    pub fn mutate_project(
        &self,
        intent: &muxy_protocol::ProjectIntent,
    ) -> Result<u64, ServerError> {
        let (_operation, replaced) = loop {
            let revision = self.catalog.revision();
            let validated = if let muxy_protocol::ProjectMutation::Create(project) =
                &intent.mutation
                && project.kind == Some(muxy_protocol::ProjectKind::Worktree)
                && !self.catalog.has_project_receipt(intent.operation)
            {
                Some(self.validate_worktree_registration(project)?)
            } else {
                None
            };
            let operation = self.session_operation();
            if validated.is_none() || self.catalog.revision() == revision {
                break (operation, validated.flatten());
            }
        };
        if !self.catalog.has_project_receipt(intent.operation) {
            self.git.operations.check_mutation(&intent.mutation)?;
        }
        let worktrees = crate::catalog::WorktreeUse {
            open: self.reported_worktree_tabs(),
            replaced,
        };
        if !self.catalog.begin_mutation_among(intent, &worktrees)? {
            self.resume_cleanup()?;
        }
        Ok(self.catalog.revision())
    }

    pub fn set_project_directory(
        &self,
        project: muxy_protocol::ProjectId,
        directory: &ServerPath,
    ) -> Result<u64, ServerError> {
        let _operation = self.session_operation();
        self.git.operations.check_projects(&[project])?;
        self.catalog.set_project_directory(project, directory)?;
        Ok(self.catalog.revision())
    }

    pub(crate) fn resume_cleanup(&self) -> Result<(), ServerError> {
        for session in self.catalog.discarding() {
            self.discard_owned(session)?;
        }
        let deleting = self.catalog.deleting();
        for project in &deleting {
            for session in self.catalog.owned(*project) {
                self.discard_owned(session)?;
            }
        }
        if !deleting.is_empty() {
            self.catalog.finish_deletions()?;
        }
        Ok(())
    }

    pub fn upload(
        &self,
        chunk: &muxy_protocol::UploadChunk,
    ) -> Result<Option<ServerPath>, ServerError> {
        if !self.catalog.sessions().contains(&chunk.session) {
            return Err(ServerError::unknown_session(chunk.session));
        }
        self.uploads.receive(chunk)
    }

    #[must_use]
    pub fn with_remote_access(mut self, mut remote: crate::RemoteAccess) -> Self {
        remote.set_notifier(Arc::clone(&self.notifier));
        self.remote = remote;
        self
    }

    #[must_use]
    pub fn with_remote_listener(
        mut self,
        listener: impl Fn(
            Option<(u16, muxy_protocol::transport::tls::TlsIdentity)>,
        ) -> muxy_protocol::ListenerStatus
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.remote.set_listener(Box::new(listener));
        self
    }

    pub fn resume_remote_access(&self) {
        self.remote.resume();
    }

    pub fn admit_remote(&self) -> Option<crate::Admission> {
        self.remote.admit()
    }

    pub fn remote_access_state(&self) -> muxy_protocol::RemoteAccessState {
        self.remote.state(&self.connected_devices())
    }

    pub fn close_remote_access(&self) {
        self.remote.close();
    }

    pub(crate) fn connected_devices(&self) -> HashSet<muxy_protocol::DeviceId> {
        self.live_connections()
            .iter()
            .filter_map(|connection| connection.device())
            .collect()
    }

    pub(crate) fn write_remote_access(
        &self,
        settings: muxy_protocol::RemoteAccessSettings,
    ) -> Result<muxy_protocol::RemoteAccessState, ServerError> {
        self.remote.configure(settings)?;
        if !settings.enabled {
            self.close_devices(None);
        }
        Ok(self.remote_access_state())
    }

    pub(crate) fn revoke_device(
        &self,
        device: muxy_protocol::DeviceId,
    ) -> Result<muxy_protocol::RemoteAccessState, ServerError> {
        let push = self.remote.revoke(device)?;
        self.forget_push(push);
        self.close_devices(Some(device));
        Ok(self.remote_access_state())
    }

    pub(crate) fn pair_device(
        &self,
        request: &muxy_protocol::PairRequest,
    ) -> Option<muxy_protocol::Paired> {
        self.remote.pair(request, self.catalog.identity())
    }

    pub(crate) fn connection_closed(&self, connection: &Connection) {
        if connection.device().is_some() {
            self.remote.changed();
        } else {
            self.remote.release_pairing(connection.client().id);
        }
        let mut owners = self.session_operation();
        self.forget_unused_owners(&mut owners);
        self.keep_worktree_tabs(connection);
    }

    fn forget_unused_owners(&self, owners: &mut Owners) {
        let connections = self.live_connections();
        owners.retain(|owner| {
            connections
                .iter()
                .any(|connection| connection.owner() == Some(owner))
        });
    }

    fn close_devices(&self, device: Option<muxy_protocol::DeviceId>) {
        for connection in self.live_connections() {
            if connection
                .device()
                .is_some_and(|connected| device.is_none_or(|device| device == connected))
            {
                connection.close();
            }
        }
    }

    pub(crate) fn is_stopping(&self) -> bool {
        lock(&self.sessions).stopping
    }

    pub(crate) fn live_connections(&self) -> Vec<Arc<Connection>> {
        self.notifier
            .connections()
            .into_iter()
            .filter(|connection| !connection.is_closed())
            .collect()
    }

    #[must_use]
    pub fn with_shell_integration(mut self, integration: crate::ShellIntegration) -> Self {
        self.shell_integration = Some(integration);
        self
    }

    pub fn settings(&self) -> ServerSettings {
        self.settings.lock().unpoison().clone()
    }

    #[must_use]
    pub fn with_settings_persistence(
        mut self,
        persist: impl Fn(&ServerSettings) -> io::Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.persist = crate::settings::Persistence(Box::new(persist));
        self
    }

    pub fn write_settings(&self, settings: ServerSettings) -> Result<(), ServerError> {
        self.update_settings(|_| settings)
    }

    pub fn write_settings_document(
        &self,
        document: muxy_protocol::ServerSettingsDoc,
    ) -> Result<(), ServerError> {
        self.update_settings(|current| current.with_document(document))
    }

    fn update_settings(
        &self,
        change: impl FnOnce(&ServerSettings) -> ServerSettings,
    ) -> Result<(), ServerError> {
        let _write = self.settings_write.lock().unpoison();
        let settings = change(&self.settings());
        settings.validate()?;
        (self.persist.0)(&settings).map_err(|error| {
            ServerError::new(
                ErrorCode::BadRequest,
                format!("Could not save server settings: {error}"),
            )
        })?;
        *self.settings.lock().unpoison() = settings;
        Ok(())
    }

    pub fn stop_if_idle(&self) -> bool {
        let mut state = lock(&self.sessions);
        if state.stopping || !state.sessions.is_empty() || !state.starting.is_empty() {
            return false;
        }
        state.stopping = true;
        true
    }

    pub fn request_restart(&self) {
        self.notifier
            .broadcast(&muxy_protocol::Message::ServerRestarting);
        let _ = self.events.send(ServerEvent::RestartRequested);
    }

    pub fn request_stop(&self) {
        let _ = self.events.send(ServerEvent::StopRequested);
    }

    pub fn create_project_session(
        &self,
        project: muxy_protocol::ProjectId,
        operation: muxy_protocol::OperationId,
        directory: &Path,
        size: Size,
    ) -> Result<SessionInfo, ServerError> {
        self.create_launched(project, operation, directory, size, Launch::default(), None)
    }

    pub(crate) fn create_launched(
        &self,
        project: muxy_protocol::ProjectId,
        operation: muxy_protocol::OperationId,
        directory: &Path,
        size: Size,
        launch: Launch,
        requester: Option<&Connection>,
    ) -> Result<SessionInfo, ServerError> {
        let _operation = self.session_operation();
        let (directory, directory_bytes) = session_directory(directory)?;
        let directory = directory.as_path();
        self.git.operations.check_session(directory)?;
        if let Some(info) = self
            .catalog
            .creation(operation, project, &directory_bytes)?
        {
            self.attach_creator(info.id, requester);
            return Ok(info);
        }
        validate_size(size).map_err(|code| {
            ServerError::new(
                code,
                format!("{}x{} is not a valid size", size.cols, size.rows),
            )
        })?;
        let id = self.reserve_start()?;
        let info = SessionInfo {
            id,
            project,
            directory: directory_bytes,
        };
        let reserved = launch.resume_from.is_some();
        if let Err(error) = self.open_reservation(operation, &info, reserved) {
            self.fail_start(operation, &info, &error)?;
            return Err(error);
        }
        let settings = self.settings();
        let budget = usize::try_from(settings.history_budget_bytes).unwrap_or(usize::MAX);
        let (resume_from, record) = self.take_resume(launch.resume_from, &settings);
        let token = (cfg!(unix) && settings.resume_programs)
            .then(crate::resume::token)
            .flatten();
        let started = self.reserve_and_spawn(operation, &info, reserved, || {
            spawn_shell(
                &settings,
                self.shell_integration.as_ref(),
                directory,
                size.into(),
                (self.catalog.identity(), id),
                &launch.environment,
                &crate::spawn::Resume {
                    token: token.as_deref(),
                    record: record.as_ref(),
                },
            )
        });
        if started.is_err()
            && let (Some(from), Some(record)) = (resume_from, &record)
        {
            self.resumes.save(from, Some(record));
        }
        let handle = started.and_then(|shell| {
            let resume =
                crate::resume::Tracker::new(id, self.resumes.clone(), token, shell.pty.child_pid());
            session::start(
                info.clone(),
                shell,
                size,
                budget,
                self.archive.clone(),
                launch.colors,
                resume,
                Arc::clone(&self.activity),
                Arc::clone(&self.notifier),
                self.session_exit(id),
            )
        });
        let handle = match handle {
            Ok(handle) => handle,
            Err(error) => {
                self.fail_start(operation, &info, &error)?;
                return Err(error);
            }
        };
        let published = self
            .catalog
            .set_status(id, muxy_protocol::SessionStatus::Live);
        let mut state = lock(&self.sessions);
        let starting = state.starting.remove(&id);
        self.completed.notify_all();
        if starting {
            if state.stopping {
                let _ = handle.send(session::SessionCommand::Stop);
            }
            state.sessions.insert(id, handle);
        }
        drop(state);
        if let Err(error) = published {
            if let Some(handle) = self.handle(id) {
                let _ = handle.send(session::SessionCommand::End);
            }
            self.wait_ended(id)?;
            return Err(error);
        }
        log::info!("session created: {}", id.get());
        self.attach_creator(id, requester);
        Ok(info)
    }

    fn open_reservation(
        &self,
        operation: muxy_protocol::OperationId,
        info: &SessionInfo,
        now: bool,
    ) -> Result<(), ServerError> {
        if now {
            self.catalog.reserve(operation, info)
        } else {
            self.catalog.check_reservation(operation, info)
        }
    }

    fn reserve_and_spawn(
        &self,
        operation: muxy_protocol::OperationId,
        info: &SessionInfo,
        reserved: bool,
        spawn: impl FnOnce() -> Result<crate::spawn::Shell, ServerError>,
    ) -> Result<crate::spawn::Shell, ServerError> {
        if reserved {
            return spawn();
        }
        let (reserved, spawned) = std::thread::scope(|scope| {
            let reservation = std::thread::Builder::new()
                .name("session-reserve".to_owned())
                .spawn_scoped(scope, || self.catalog.reserve(operation, info));
            let spawned = spawn();
            let reserved = match reservation {
                Ok(reservation) => reservation.join().unwrap_or_else(|_| {
                    Err(ServerError::new(
                        ErrorCode::PersistenceFailed,
                        "could not save the new session",
                    ))
                }),
                Err(_) => self.catalog.reserve(operation, info),
            };
            (reserved, spawned)
        });
        match (reserved, spawned) {
            (Ok(()), spawned) => spawned,
            (Err(error), spawned) => {
                if let Ok(shell) = spawned {
                    shell.end();
                }
                Err(error)
            }
        }
    }

    fn fail_start(
        &self,
        operation: muxy_protocol::OperationId,
        info: &SessionInfo,
        error: &ServerError,
    ) -> Result<(), ServerError> {
        lock(&self.sessions).starting.remove(&info.id);
        self.completed.notify_all();
        if self.catalog.session_project(info.id) == Some(info.project) {
            self.catalog.fail_creation(operation, error)?;
        }
        Ok(())
    }

    fn take_resume(
        &self,
        from: Option<SessionId>,
        settings: &ServerSettings,
    ) -> (Option<SessionId>, Option<crate::resume::Record>) {
        let from = from.filter(|from| {
            let state = lock(&self.sessions);
            !state.sessions.contains_key(from) && !state.starting.contains(from)
        });
        (from, crate::resume::launch(&self.resumes, from, settings))
    }

    fn session_exit(&self, id: SessionId) -> impl FnOnce(muxy_protocol::ExitReason) + use<> {
        let listing = Arc::clone(&self.sessions);
        let notifier = Arc::clone(&self.notifier);
        let completed = Arc::clone(&self.completed);
        let catalog = Arc::clone(&self.catalog);
        let saved = self.archive.clone();
        move |reason| {
            let status = if saved.contains(id) {
                muxy_protocol::SessionStatus::Ended
            } else {
                muxy_protocol::SessionStatus::Unavailable
            };
            catalog.record_exit(id, status);
            log::info!("session ended: {} ({reason:?})", id.get());
            let mut state = lock(&listing);
            state.sessions.remove(&id);
            state.starting.remove(&id);
            state.ended.insert(id);
            notifier.session_ended(id, reason);
            drop(state);
            completed.notify_all();
        }
    }

    fn attach_creator(&self, id: SessionId, requester: Option<&Connection>) {
        if let Some(requester) = requester
            && self.handle(id).is_some()
        {
            requester.created_session(id);
        }
    }

    fn reserve_start(&self) -> Result<SessionId, ServerError> {
        loop {
            let id = fresh_id(&self.archive)?;
            let mut state = lock(&self.sessions);
            if state.stopping {
                return Err(ServerError::new(
                    ErrorCode::SpawnFailed,
                    "server is stopping",
                ));
            }
            if !state.sessions.contains_key(&id) && state.starting.insert(id) {
                return Ok(id);
            }
        }
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        lock(&self.sessions)
            .sessions
            .values()
            .map(SessionHandle::info)
            .collect()
    }

    pub fn handle(&self, id: SessionId) -> Option<SessionHandle> {
        lock(&self.sessions).sessions.get(&id).cloned()
    }

    pub fn end(&self, id: SessionId) -> Result<(), ServerError> {
        let handle = self
            .handle(id)
            .ok_or_else(|| ServerError::unknown_session(id))?;
        let _ = handle.send(session::SessionCommand::End);
        self.wait_ended(id)
    }

    pub fn cancel_creation(
        &self,
        operation: muxy_protocol::OperationId,
    ) -> Result<(), ServerError> {
        let _operation = self.operations.lock().unpoison();
        if let Some(session) = self.catalog.cancel_creation(operation)? {
            self.discard_owned(session)?;
        }
        Ok(())
    }

    pub(crate) fn session_operation(&self) -> MutexGuard<'_, Owners> {
        self.operations.lock().unpoison()
    }

    pub(crate) fn claim_activity(&self, requester: &Connection, ids: &[u64]) -> Vec<u64> {
        let owner = self.notifier.connections().into_iter().find(|connection| {
            !connection.is_closed()
                && connection.client().kind == muxy_protocol::ClientKind::Desktop
        });
        if owner.is_some_and(|owner| owner.client().id == requester.client().id) {
            self.activity.claim(ids)
        } else {
            Vec::new()
        }
    }

    pub(crate) fn set_references(
        &self,
        requester: &Connection,
        owner: Option<muxy_protocol::OperationId>,
        revision: u64,
        sessions: &[SessionId],
    ) {
        let mut owners = self.session_operation();
        self.forget_unused_owners(&mut owners);
        let Some(current) = requester.shared_references() else {
            return;
        };
        let previous = current.lock().sessions().clone();
        let (references, started) = match owner {
            Some(owner) => owners.get_or_insert(owner, || current.lock().clone()),
            None if requester.owner().is_none() => (current, false),
            None => (SharedReferences::new(current.lock().clone()), true),
        };
        let (before, accepted, after) = {
            let mut references = references.lock();
            let before = references.sessions().clone();
            let accepted = owner.is_none() || started || revision >= references.revision();
            if accepted {
                references.update(revision, sessions);
            }
            (before, accepted, references.sessions().clone())
        };
        requester.use_references(owner, &references, Some(sessions), accepted);
        self.introduce(requester, after.difference(&previous));
        if owner.is_none() {
            return;
        }
        for connection in self.notifier.connections() {
            if !std::ptr::eq(connection.as_ref(), requester)
                && connection
                    .shared_references()
                    .is_some_and(|shared| shared.is(&references))
            {
                connection.use_references(owner, &references, None, false);
                self.introduce(&connection, after.difference(&before));
            }
        }
    }

    pub(crate) fn introduce_all(&self, connection: &Connection) {
        let sessions: Vec<_> = self.list().into_iter().map(|info| info.id).collect();
        self.introduce(connection, sessions.iter());
    }

    fn introduce<'a>(
        &self,
        connection: &Connection,
        sessions: impl Iterator<Item = &'a SessionId>,
    ) {
        for session in sessions {
            if let Some(handle) = self.handle(*session) {
                handle.introduce(connection);
            }
        }
    }

    pub(crate) fn session_shared(&self, session: SessionId, requester: &Connection) -> bool {
        self.notifier.connections().iter().any(|connection| {
            !std::ptr::eq(connection.as_ref(), requester) && connection.references(session, true)
        })
    }

    pub(crate) fn can_attach(&self, session: SessionId) -> bool {
        !self.catalog.discarding().contains(&session)
    }

    pub(crate) fn close_session(
        &self,
        session: SessionId,
        operation: muxy_protocol::OperationId,
        requester: &Connection,
    ) -> Result<(), ServerError> {
        let _operation = self.session_operation();
        let discard = if let Some(discard) = self.catalog.close_receipt(operation, session)? {
            discard
        } else {
            let local = requester.references(session, false);
            if !local {
                requester.detach_session(session);
            }
            let discard = !local && !self.session_shared(session, requester);
            self.catalog.record_close(operation, session, discard)?;
            discard
        };
        if discard {
            self.discard_owned(session)?;
        }
        Ok(())
    }

    pub fn move_session(
        &self,
        session: SessionId,
        project: muxy_protocol::ProjectId,
    ) -> Result<(), ServerError> {
        let _operation = self.session_operation();
        let source = self.catalog.session_project(session);
        self.git
            .operations
            .check_projects(&source.into_iter().chain([project]).collect::<Vec<_>>())?;
        if !self.catalog.move_session(session, project)? {
            return Ok(());
        }
        if let Some(handle) = self.handle(session) {
            handle.move_to(project);
        }
        self.activity.move_session(session, project);
        Ok(())
    }

    pub fn prune_expired_sessions(&self) -> Result<(), ServerError> {
        self.prune_sessions_at(crate::catalog::retention::now())
    }

    fn prune_sessions_at(&self, now: u64) -> Result<(), ServerError> {
        let mut result = Ok(());
        for id in self.catalog.expired_sessions(now) {
            let _operation = self.session_operation();
            let state = lock(&self.sessions);
            if state.sessions.contains_key(&id) || state.starting.contains(&id) {
                continue;
            }
            drop(state);
            self.resumes.save(id, None);
            if let Err(error) = self
                .archive
                .discard(id)
                .map_err(|error| saved_content_error(&error))
                .and_then(|()| self.catalog.finish_discard(id))
            {
                result = Err(error);
            }
        }
        result
    }

    pub fn discard(&self, id: SessionId) -> Result<(), ServerError> {
        let _operation = self.operations.lock().unpoison();
        self.discard_owned(id)
    }

    pub(crate) fn discard_owned(&self, id: SessionId) -> Result<(), ServerError> {
        self.catalog.begin_discard(id)?;
        if let Some(handle) = self.handle(id) {
            let _ = handle.send(session::SessionCommand::End);
            self.wait_ended(id)?;
        }
        self.resumes.save(id, None);
        self.archive
            .discard(id)
            .map_err(|error| saved_content_error(&error))?;
        self.catalog.finish_discard(id)
    }

    pub fn read_saved_screen(&self, id: SessionId) -> Result<SavedScreen, ServerError> {
        let mut screen = self
            .archive
            .read(id)
            .map_err(|error| saved_content_error(&error))?;
        screen.ended_this_run = lock(&self.sessions).ended.contains(&id);
        Ok(screen)
    }

    pub fn saved_history_page(
        &self,
        id: SessionId,
        before: HistoryCursor,
        max_rows: u16,
    ) -> Result<HistoryPage, ServerError> {
        self.archive.history_page(id, before, max_rows)
    }

    pub(crate) fn archive(&self) -> Archive {
        self.archive.clone()
    }

    fn wait_ended(&self, id: SessionId) -> Result<(), ServerError> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut state = lock(&self.sessions);
        while state.sessions.contains_key(&id) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ServerError::new(
                    ErrorCode::BadRequest,
                    "session termination timed out",
                ));
            }
            (state, _) = self.completed.wait_timeout(state, remaining).unpoison();
        }
        Ok(())
    }

    pub fn shutdown(&self) {
        let mut state = lock(&self.sessions);
        if !state.stopping {
            state.stopping = true;
            for handle in state.sessions.values() {
                let _ = handle.send(session::SessionCommand::Stop);
            }
        }
    }

    pub fn wait_stopped(&self) {
        let mut state = lock(&self.sessions);
        while !(state.stopping && state.sessions.is_empty() && state.starting.is_empty()) {
            state = self.completed.wait(state).unpoison();
        }
    }

    pub fn close_connections(&self) {
        self.notifier.close_all();
    }
}

fn fresh_id(archive: &Archive) -> Result<SessionId, ServerError> {
    loop {
        let value = getrandom::u64().map_err(|error| {
            ServerError::new(ErrorCode::SpawnFailed, format!("no randomness: {error}"))
        })?;
        if let Some(id) = SessionId::new(value)
            && !archive.contains(id)
        {
            return Ok(id);
        }
    }
}

fn saved_content_error(error: &io::Error) -> ServerError {
    ServerError::new(
        ErrorCode::SavedContentUnavailable,
        format!("saved terminal content: {error}"),
    )
}

#[cfg(test)]
#[path = "registry/recovery.rs"]
mod recovery;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "registry/resume.rs"]
mod resume_tests;

fn session_directory(directory: &Path) -> Result<(PathBuf, ServerPath), ServerError> {
    let path = valid_directory(directory)?;
    #[cfg(windows)]
    if let Ok(resolved) = muxy_core::files::canonicalize(directory)
        && same_root(directory, &resolved)
        && let Ok(path) = valid_directory(&resolved)
    {
        return Ok((resolved, path));
    }
    Ok((directory.to_owned(), path))
}

#[cfg(windows)]
fn same_root(requested: &Path, resolved: &Path) -> bool {
    use std::path::{Component, Prefix};
    fn prefix(path: &Path) -> Option<Prefix<'_>> {
        match path.components().next() {
            Some(Component::Prefix(prefix)) => Some(prefix.kind()),
            _ => None,
        }
    }
    let requested = prefix(requested).map(|prefix| match prefix {
        Prefix::VerbatimDisk(drive) => Prefix::Disk(drive),
        Prefix::VerbatimUNC(server, share) => Prefix::UNC(server, share),
        prefix => prefix,
    });
    match (requested, prefix(resolved)) {
        (Some(Prefix::Disk(requested)), Some(Prefix::Disk(resolved))) => {
            requested.eq_ignore_ascii_case(&resolved)
        }
        (
            Some(Prefix::UNC(requested_server, requested_share)),
            Some(Prefix::UNC(resolved_server, resolved_share)),
        ) => {
            requested_server.eq_ignore_ascii_case(resolved_server)
                && requested_share.eq_ignore_ascii_case(resolved_share)
        }
        _ => false,
    }
}

#[cfg(all(test, windows))]
mod directory_tests {
    use super::*;

    #[test]
    fn sessions_stay_on_the_drive_or_share_they_were_asked_for() {
        let same =
            |requested: &str, resolved: &str| same_root(Path::new(requested), Path::new(resolved));
        assert!(same(r"c:/Users/me", r"C:\Users\me"));
        assert!(same(r"\\Server\Share\a", r"\\server\share\a"));
        assert!(!same(r"Z:\proj", r"\\server\share\proj"));
        assert!(same(r"\\?\C:\Users\me", r"C:\Users\me"));
        assert!(same(r"\\?\UNC\server\share\a", r"\\Server\Share\a"));
        assert!(!same(r"S:\proj", r"C:\Users\me\proj"));
        assert!(!same(r"C:\a", r"\\?\C:\a"));
        assert!(!same(r"\\server\share\a", r"\\server\other\a"));
    }
}

fn valid_directory(directory: &Path) -> Result<ServerPath, ServerError> {
    let invalid = || {
        ServerError::new(
            ErrorCode::BadPath,
            "session directory must be an absolute path on this computer",
        )
    };
    let path = ServerPath::from_path(directory).map_err(|_| invalid())?;
    if !directory.is_absolute() || path.0.len() > 4096 || path.0.contains(&0) {
        return Err(invalid());
    }
    Ok(path)
}
