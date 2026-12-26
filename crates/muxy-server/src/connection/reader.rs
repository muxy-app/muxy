use std::io::Read;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use muxy_core::sync::Unpoison;
use muxy_core::worker::WorkerPool;

use muxy_protocol::wire::{Decoder, WireError};
use muxy_protocol::{
    CONTROL, ChannelId, ClientKind, ErrorCode, HistoryCursor, Message, ReplyBody, RequestBody,
    RequestId, SearchSource, SessionId, Size, TerminalColors,
};

use crate::archive::SearchCache;
use crate::{AttachmentId, AttachmentSink, Registry, ServerError, SessionCommand};

use super::{Connection, OutboxSink, handshake::fatal, policy};

static NEXT_ATTACHMENT: AtomicU64 = AtomicU64::new(1);

pub(super) enum Exit {
    Disconnected,
    Fatal,
}

#[allow(
    clippy::too_many_lines,
    reason = "Session input and control messages share the connection's ordered dispatch"
)]
pub(super) fn run(
    decoder: &mut Decoder<impl Read>,
    registry: &Arc<Registry>,
    connection: &Arc<Connection>,
) -> Result<Exit, WireError> {
    let requests = Requests {
        commands: crate::exec::Jobs::default(),
        tunnels: crate::tunnel::Tunnels::default(),
        registry: Arc::clone(registry),
        connection: Arc::clone(connection),
        workers: WorkerPool::new("connection-work", 1, 32)?,
        git_workers: WorkerPool::new("connection-git", 1, 16)?,
        git_readers: WorkerPool::new("connection-git-read", 4, 32)?,
        git_watch: Arc::new(Mutex::new(None)),
        files_workers: WorkerPool::new("connection-files", 1, 16)?,
        files_readers: WorkerPool::new("connection-files-read", 4, 32)?,
        push_workers: WorkerPool::new("connection-push", 1, 4)?,
        files_watch: Arc::new(Mutex::new(crate::files::watch::Subscriptions::default())),
        search_cache: Arc::new(Mutex::new(SearchCache::default())),
        last_channel: Arc::new(AtomicU32::new(0)),
    };
    while !connection.is_closed() {
        let (channel, message) = match decoder.next() {
            Ok(frame) => frame,
            Err(WireError::Closed) => return Ok(Exit::Disconnected),
            Err(error @ WireError::Io(_)) => return Err(error),
            Err(error) => {
                connection.close_with(fatal(error.to_string()));
                return Ok(Exit::Fatal);
            }
        };
        if connection.is_closed() {
            return Ok(Exit::Disconnected);
        }
        let validation = message.validate();
        match (channel, message) {
            (CONTROL, Message::Request { id, body }) => {
                let result = match validation {
                    Ok(()) => requests.route(body, id),
                    Err(code) => Err(ServerError::new(code, "invalid request")),
                };
                let reply = match result {
                    Ok(Some(body)) => body,
                    Ok(None) => continue,
                    Err(error) => ReplyBody::Error(error.to_reply()),
                };
                connection.push_control(Message::Reply { id, body: reply });
            }
            (CONTROL, Message::UnsupportedRequest { id }) => {
                log::debug!("unsupported request {}", id.0);
                connection.push_control(Message::Reply {
                    id,
                    body: ReplyBody::Error(ServerError::unsupported_request().to_reply()),
                });
            }
            (CONTROL, Message::FrameAck { channel, seq })
                if channel.0 > 0 && channel.0 <= requests.last_channel.load(Ordering::Acquire) =>
            {
                connection.ack(channel, seq);
            }
            (channel, Message::Input(bytes))
                if channel.0 > 0 && channel.0 <= requests.last_channel.load(Ordering::Acquire) =>
            {
                if connection.handle(channel).is_none() {
                    continue;
                }
                if muxy_protocol::validate_input(&bytes).is_err() {
                    connection.close_with(fatal("input exceeds the limit"));
                    return Ok(Exit::Fatal);
                }
                if let Some(handle) = connection.handle(channel) {
                    let _ = handle.send(SessionCommand::Input(bytes));
                }
            }
            (channel, Message::TerminalInput(input))
                if channel.0 > 0 && channel.0 <= requests.last_channel.load(Ordering::Acquire) =>
            {
                if let Some(handle) = connection.handle(channel) {
                    if validation.is_err() {
                        connection.close_with(fatal("invalid terminal input"));
                        return Ok(Exit::Fatal);
                    }
                    let _ = handle.send(SessionCommand::TerminalInput(input));
                }
            }
            (channel, Message::CellSize(cell))
                if channel.0 > 0 && channel.0 <= requests.last_channel.load(Ordering::Acquire) =>
            {
                if let Some(handle) = connection.handle(channel) {
                    if validation.is_err() {
                        connection.close_with(fatal("invalid cell size"));
                        return Ok(Exit::Fatal);
                    }
                    let _ = handle.send(SessionCommand::CellSize(cell));
                }
            }
            (channel, Message::Mouse(event))
                if channel.0 > 0 && channel.0 <= requests.last_channel.load(Ordering::Acquire) =>
            {
                if let Some(handle) = connection.handle(channel) {
                    if validation.is_err() {
                        connection.close_with(fatal("invalid mouse event"));
                        return Ok(Exit::Fatal);
                    }
                    let _ = handle.send(SessionCommand::Mouse(event));
                }
            }
            _ => {
                connection.close_with(fatal("misplaced client message"));
                return Ok(Exit::Fatal);
            }
        }
    }
    Ok(Exit::Disconnected)
}

struct Requests {
    commands: crate::exec::Jobs,
    tunnels: crate::tunnel::Tunnels,
    registry: Arc<Registry>,
    connection: Arc<Connection>,
    workers: WorkerPool,
    git_workers: WorkerPool,
    git_readers: WorkerPool,
    files_workers: WorkerPool,
    files_readers: WorkerPool,
    push_workers: WorkerPool,
    files_watch: Arc<Mutex<crate::files::watch::Subscriptions>>,
    git_watch: Arc<Mutex<Option<crate::watch::Subscription>>>,
    search_cache: Arc<Mutex<SearchCache>>,
    last_channel: Arc<AtomicU32>,
}

impl Requests {
    #[allow(
        clippy::too_many_lines,
        reason = "Keep request dispatch exhaustive in one place"
    )]
    fn route(&self, body: RequestBody, id: RequestId) -> Result<Option<ReplyBody>, ServerError> {
        policy::permit(self.connection.device_kind(), &body)?;
        let connection = &self.connection;
        match body {
            RequestBody::Ping => Ok(Some(ReplyBody::Pong)),
            RequestBody::Resize { channel, size } => {
                connection.resize(channel, id, size)?;
                Ok(None)
            }
            RequestBody::Exec(request) => {
                self.commands.start(
                    request,
                    id,
                    Arc::clone(&self.registry),
                    Arc::clone(connection),
                )?;
                Ok(None)
            }
            RequestBody::CancelExec(job) => {
                self.commands.cancel(job);
                Ok(Some(ReplyBody::ExecCancelled))
            }
            RequestBody::OpenTunnel(port) => {
                self.tunnels.open(port, id, Arc::clone(connection))?;
                Ok(None)
            }
            RequestBody::TunnelRead(tunnel) => self.tunnels.read(tunnel, id),
            RequestBody::TunnelWrite(write) => {
                self.tunnels.write(write, id)?;
                Ok(None)
            }
            RequestBody::CloseTunnel(tunnel) => {
                self.tunnels.close(tunnel);
                Ok(Some(ReplyBody::TunnelClosed))
            }
            RequestBody::Files(request) => {
                let watch = Arc::clone(&self.files_watch);
                let registry = Arc::clone(&self.registry);
                let output = Arc::clone(connection);
                let workers = if crate::files::is_read(&request.action) {
                    &self.files_readers
                } else {
                    &self.files_workers
                };
                workers
                    .try_spawn(move || {
                        if output.is_closed() {
                            return;
                        }
                        let result = if matches!(
                            request.action,
                            muxy_protocol::FilesAction::Watch | muxy_protocol::FilesAction::Unwatch
                        ) {
                            watch
                                .lock()
                                .unpoison()
                                .request(&registry, &output, &request)
                        } else {
                            registry.files(&request)
                        };
                        let body = match result {
                            Ok(reply) => ReplyBody::Files(reply),
                            Err(error) => ReplyBody::Error(error.to_reply()),
                        };
                        output.push_control(Message::Reply { id, body });
                    })
                    .map_err(|error| ServerError::new(ErrorCode::BadRequest, error.to_string()))?;
                Ok(None)
            }
            RequestBody::ListEntries(directory) => {
                let output = Arc::clone(connection);
                self.files_readers
                    .try_spawn(move || {
                        if output.is_closed() {
                            return;
                        }
                        let body = match crate::files::entries(&directory) {
                            Ok(entries) => ReplyBody::Entries(entries),
                            Err(error) => ReplyBody::Error(error.to_reply()),
                        };
                        output.push_control(Message::Reply { id, body });
                    })
                    .map_err(|error| ServerError::new(ErrorCode::BadRequest, error.to_string()))?;
                Ok(None)
            }
            RequestBody::Git(request) => {
                let watch = Arc::clone(&self.git_watch);
                let registry = Arc::clone(&self.registry);
                let output = Arc::clone(connection);
                let workers = if crate::git::is_read(&request.action) {
                    &self.git_readers
                } else {
                    &self.git_workers
                };
                workers
                    .try_spawn(move || {
                        if output.is_closed() {
                            return;
                        }
                        let result = if request.action == muxy_protocol::GitAction::Watch {
                            let mut watch = watch.lock().unpoison();
                            if watch
                                .as_ref()
                                .is_some_and(|current| current.project() == request.project)
                            {
                                Ok(muxy_protocol::GitReply::Done)
                            } else {
                                let subscribed = registry.watch_git(request.project, &output);
                                match subscribed {
                                    Ok(subscription) => {
                                        *watch = subscription;
                                        Ok(muxy_protocol::GitReply::Done)
                                    }
                                    Err(error) => {
                                        *watch = None;
                                        Err(error)
                                    }
                                }
                            }
                        } else {
                            registry.git(&request)
                        };
                        let body = match result {
                            Ok(reply) => ReplyBody::Git(reply),
                            Err(error) => ReplyBody::Error(error.to_reply()),
                        };
                        output.push_control(Message::Reply { id, body });
                    })
                    .map_err(|e| ServerError::new(ErrorCode::BadRequest, e.to_string()))?;
                Ok(None)
            }
            RequestBody::RegisterPush(token) => {
                let device = connection.device().ok_or_else(|| {
                    ServerError::new(ErrorCode::Unauthorized, "not a paired phone")
                })?;
                let registry = Arc::clone(&self.registry);
                let output = Arc::clone(connection);
                self.push_workers
                    .try_spawn(move || {
                        if output.is_closed() {
                            return;
                        }
                        let body =
                            match registry.register_push(device, token, crate::push::REGISTER_WAIT)
                            {
                                Ok(registration) => ReplyBody::PushRegistered(registration),
                                Err(error) => ReplyBody::Error(error.to_reply()),
                            };
                        output.push_control(Message::Reply { id, body });
                    })
                    .map_err(|error| ServerError::new(ErrorCode::BadRequest, error.to_string()))?;
                Ok(None)
            }
            RequestBody::UnregisterPush => {
                let device = connection.device().ok_or_else(|| {
                    ServerError::new(ErrorCode::Unauthorized, "not a paired phone")
                })?;
                let registry = Arc::clone(&self.registry);
                let output = Arc::clone(connection);
                self.push_workers
                    .try_spawn(move || {
                        let body = match registry.unregister_push(device) {
                            Ok(()) => ReplyBody::PushUnregistered,
                            Err(error) => ReplyBody::Error(error.to_reply()),
                        };
                        output.push_control(Message::Reply { id, body });
                    })
                    .map_err(|error| ServerError::new(ErrorCode::BadRequest, error.to_string()))?;
                Ok(None)
            }
            body => {
                let registry = Arc::clone(&self.registry);
                let output = Arc::clone(connection);
                let cache = Arc::clone(&self.search_cache);
                let last_channel = Arc::clone(&self.last_channel);
                self.workers
                    .try_spawn(move || {
                        if output.is_closed() {
                            return;
                        }
                        let result =
                            ordered_request(body, id, &registry, &output, &cache, &last_channel);
                        let body = match result {
                            Ok(Some(body)) => body,
                            Ok(None) => return,
                            Err(error) => ReplyBody::Error(error.to_reply()),
                        };
                        output.push_control(Message::Reply { id, body });
                    })
                    .map_err(|error| ServerError::new(ErrorCode::BadRequest, error.to_string()))?;
                Ok(None)
            }
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep request dispatch exhaustive in one place"
)]
pub(super) fn ordered_request(
    body: RequestBody,
    id: RequestId,
    registry: &Registry,
    connection: &Arc<Connection>,
    search_cache: &Mutex<SearchCache>,
    last_channel: &AtomicU32,
) -> Result<Option<ReplyBody>, ServerError> {
    Ok(Some(match body {
        RequestBody::ReadActivity => {
            connection.watch_activity();
            ReplyBody::Activity(registry.activity.snapshot())
        }
        RequestBody::AcknowledgeActivity(ids) => {
            registry.activity.acknowledge(&ids);
            ReplyBody::ActivityAcknowledged
        }
        RequestBody::ClaimActivity(ids) => {
            ReplyBody::ActivityClaimed(registry.claim_activity(connection, &ids))
        }
        RequestBody::IdentifyClient(kind) => ReplyBody::ClientIdentified(connection.identify(kind)),
        RequestBody::ReadServerSettings => {
            ReplyBody::ServerSettings(registry.settings().document())
        }
        RequestBody::WriteServerSettings(settings) => {
            registry.write_settings_document(settings)?;
            ReplyBody::ServerSettingsWritten
        }
        RequestBody::StopServerIfIdle if !registry.stop_if_idle() => ReplyBody::ServerBusy,
        RequestBody::StopServer | RequestBody::StopServerIfIdle => {
            connection.push_control(Message::Reply {
                id,
                body: ReplyBody::ServerStopping,
            });
            if matches!(body, RequestBody::StopServerIfIdle) {
                registry.request_restart();
            } else {
                registry.request_stop();
            }
            return Ok(None);
        }
        RequestBody::SetTerminalColors(colors) => {
            connection.set_colors(colors);
            ReplyBody::TerminalColorsSet
        }
        RequestBody::SetSessionColors { session, colors } => {
            if colors.is_some() && registry.handle(session).is_none() {
                return Err(ServerError::unknown_session(session));
            }
            connection.set_session_colors(session, colors);
            ReplyBody::SessionColorsSet
        }
        RequestBody::WatchSessionMetadata => {
            connection.watch_metadata();
            registry.introduce_all(connection);
            ReplyBody::SessionMetadataWatched
        }
        RequestBody::SetSessionName {
            session,
            name,
            replacing,
        } => {
            registry
                .catalog
                .set_session_name(session, name, replacing.as_deref())?;
            ReplyBody::SessionNameSet
        }
        RequestBody::Attach { session, size } => {
            attach(session, Some(size), id, registry, connection, last_channel)?;
            return Ok(None);
        }
        RequestBody::AttachWithoutResize(session) => {
            attach(session, None, id, registry, connection, last_channel)?;
            return Ok(None);
        }
        RequestBody::Detach(channel) => {
            connection.detach(channel)?;
            ReplyBody::Detached
        }
        RequestBody::ClearScreen(channel) => {
            let handle = connection.handle(channel).ok_or_else(|| {
                ServerError::new(ErrorCode::UnknownChannel, "terminal is no longer attached")
            })?;
            let (reply, result) = mpsc::channel();
            handle.send(SessionCommand::ClearScreen { reply })?;
            result.recv_timeout(Duration::from_secs(5)).map_err(|_| {
                ServerError::new(ErrorCode::BadRequest, "terminal clear was not confirmed")
            })??;
            ReplyBody::ScreenCleared
        }
        RequestBody::WriteInput { channel, bytes } => {
            let handle = connection.handle(channel).ok_or_else(|| {
                ServerError::new(ErrorCode::UnknownChannel, "terminal is no longer attached")
            })?;
            let (reply, result) = mpsc::channel();
            handle.send(SessionCommand::WriteInput { bytes, reply })?;
            result.recv_timeout(Duration::from_secs(5)).map_err(|_| {
                ServerError::new(
                    ErrorCode::BadRequest,
                    "terminal delivery was not confirmed; input may have been written",
                )
            })??;
            ReplyBody::InputWritten
        }
        RequestBody::SyncSessionReferences { .. }
        | RequestBody::CloseSession { .. }
        | RequestBody::MoveSession { .. }
        | RequestBody::ReportWorktreeTabs { .. }
        | RequestBody::DiscardSession(_)
        | RequestBody::CancelCreation(_)
        | RequestBody::ReadCatalog { .. }
        | RequestBody::MutateProject(_)
        | RequestBody::SetWorktreeHidden { .. }
        | RequestBody::ListProjectSessions { .. } => project_request(body, registry, connection)?,
        RequestBody::ListFolders(directory) => {
            ReplyBody::Folders(crate::files::folders(&directory)?)
        }
        RequestBody::Upload(chunk) => ReplyBody::Uploaded(registry.upload(&chunk)?),
        RequestBody::Ping
        | RequestBody::Resize { .. }
        | RequestBody::RegisterPush(_)
        | RequestBody::UnregisterPush
        | RequestBody::Exec(_)
        | RequestBody::CancelExec(_)
        | RequestBody::OpenTunnel(_)
        | RequestBody::TunnelRead(_)
        | RequestBody::TunnelWrite(_)
        | RequestBody::CloseTunnel(_)
        | RequestBody::Git(_)
        | RequestBody::Files(_)
        | RequestBody::ListEntries(_) => {
            return Err(ServerError::new(
                ErrorCode::BadRequest,
                "request was routed to the wrong worker",
            ));
        }
        RequestBody::Authenticate(_) | RequestBody::Pair(_) => {
            return Err(ServerError::new(
                ErrorCode::BadRequest,
                "the connection is already authenticated",
            ));
        }
        RequestBody::ReadRemoteAccess => {
            connection.watch_remote_access();
            ReplyBody::RemoteAccess(registry.remote_access_state())
        }
        RequestBody::WriteRemoteAccess(settings) => {
            ReplyBody::RemoteAccess(registry.write_remote_access(settings)?)
        }
        RequestBody::StartPairing => {
            ReplyBody::Pairing(registry.remote.start_pairing(connection.client().id, &[])?)
        }
        RequestBody::StartPairingWithHosts(hosts) => ReplyBody::Pairing(
            registry
                .remote
                .start_pairing(connection.client().id, &hosts)?,
        ),
        RequestBody::CancelPairing => {
            registry.remote.cancel_pairing();
            ReplyBody::RemoteAccess(registry.remote_access_state())
        }
        RequestBody::RevokeDevice(device) => {
            ReplyBody::RemoteAccess(registry.revoke_device(device)?)
        }
        RequestBody::SetPushNotifications(on) => {
            connection.watch_remote_access();
            ReplyBody::RemoteAccess(registry.set_push_notifications(on)?)
        }
        RequestBody::ResetPush(device) => {
            connection.watch_remote_access();
            ReplyBody::RemoteAccess(registry.reset_push(device)?)
        }
        RequestBody::ListSessions => ReplyBody::Sessions(registry.list()),
        RequestBody::CreateSession {
            project,
            operation,
            directory,
            size,
            environment,
            colors,
            resume_from,
        } => {
            let info = registry.create_launched(
                project,
                operation,
                directory.as_path(),
                size,
                crate::registry::Launch {
                    colors: launch_colors(registry, connection, colors.as_ref()),
                    environment,
                    resume_from,
                },
                Some(connection),
            )?;
            if colors.is_some() {
                connection.set_session_colors(info.id, colors);
            }
            ReplyBody::SessionCreated(info)
        }
        RequestBody::EndSession(session) => {
            registry.end(session)?;
            ReplyBody::SessionEnded
        }
        RequestBody::ReadSavedScreen(session) => {
            ReplyBody::SavedScreen(registry.read_saved_screen(session)?)
        }
        RequestBody::HistoryPage {
            channel,
            before,
            max_rows,
        } => live_history(connection, channel, before, max_rows)?,
        RequestBody::SavedHistoryPage {
            session,
            before,
            max_rows,
        } => ReplyBody::HistoryPage(registry.saved_history_page(session, before, max_rows)?),
        RequestBody::DeferImages => {
            connection.defer_images();
            ReplyBody::ImagesDeferred
        }
        RequestBody::StreamImages => {
            connection.stream_images();
            ReplyBody::ImagesStreamed
        }
        RequestBody::ShareImages => {
            if !muxy_protocol::shared_memory::supported() {
                return Err(ServerError::new(
                    ErrorCode::Unsupported,
                    "this server can't share images in memory",
                ));
            }
            connection.share_images();
            ReplyBody::ImagesShared
        }
        RequestBody::ImageFrames {
            channel,
            image,
            keys,
        } => image_frames(connection, channel, image, keys)?,

        RequestBody::Search {
            source,
            query,
            ignore_case,
            before,
            max_results,
        } => match source {
            SearchSource::Live(channel) => {
                live_search(connection, channel, query, ignore_case, before, max_results)?
            }
            SearchSource::Saved(session) => ReplyBody::SearchPage(registry.archive().search(
                session,
                &query,
                ignore_case,
                before,
                max_results,
                &mut search_cache.lock().unpoison(),
            )?),
        },
    }))
}

fn launch_colors(
    registry: &Registry,
    connection: &Connection,
    requested: Option<&TerminalColors>,
) -> Option<TerminalColors> {
    requested
        .cloned()
        .or_else(|| connection.colors())
        .or_else(|| {
            (connection.client().kind == ClientKind::Cli)
                .then(|| {
                    registry
                        .notifier
                        .connections()
                        .iter()
                        .rev()
                        .filter(|other| {
                            !other.is_closed() && other.client().kind == ClientKind::Desktop
                        })
                        .find_map(|other| other.colors())
                })
                .flatten()
        })
}

fn project_request(
    body: RequestBody,
    registry: &Registry,
    connection: &Connection,
) -> Result<ReplyBody, ServerError> {
    Ok(match body {
        RequestBody::SyncSessionReferences {
            owner,
            revision,
            sessions,
        } => {
            registry.set_references(connection, owner, revision, &sessions);
            ReplyBody::SessionReferencesSynced
        }
        RequestBody::CloseSession { session, operation } => {
            registry.close_session(session, operation, connection)?;
            ReplyBody::SessionClosed
        }
        RequestBody::MoveSession { session, project } => {
            registry.move_session(session, project)?;
            ReplyBody::SessionMoved
        }
        RequestBody::ReportWorktreeTabs { app, worktrees } => {
            registry.report_worktree_tabs(connection, app, &worktrees.into_iter().collect())?;
            ReplyBody::WorktreeTabsReported
        }
        RequestBody::DiscardSession(session) => {
            registry.discard(session)?;
            ReplyBody::SessionDiscarded
        }
        RequestBody::CancelCreation(operation) => {
            registry.cancel_creation(operation)?;
            ReplyBody::CreationCancelled
        }

        RequestBody::ReadCatalog { after, revision } => {
            connection.watch_catalog();
            ReplyBody::Catalog(registry.read_catalog(after, revision)?)
        }
        RequestBody::MutateProject(intent) => ReplyBody::ProjectMutated {
            revision: registry.mutate_project(&intent)?,
        },
        RequestBody::SetWorktreeHidden { project, hidden } => ReplyBody::ProjectMutated {
            revision: registry.set_worktree_hidden(project, hidden)?,
        },
        RequestBody::ListProjectSessions {
            project,
            after,
            revision,
        } => {
            connection.watch_catalog();
            ReplyBody::ProjectSessions(registry.project_sessions_for(
                project,
                after,
                revision,
                Some(connection),
            )?)
        }
        _ => {
            return Err(ServerError::new(
                ErrorCode::BadRequest,
                "expected project request",
            ));
        }
    })
}

fn live_history(
    connection: &Arc<Connection>,
    channel: ChannelId,
    before: HistoryCursor,
    max_rows: u16,
) -> Result<ReplyBody, ServerError> {
    let handle = connection
        .handle(channel)
        .ok_or_else(|| ServerError::new(ErrorCode::UnknownChannel, "unknown channel"))?;
    let (reply, page) = mpsc::channel();
    handle.send(SessionCommand::HistoryPage {
        before,
        max_rows,
        reply,
    })?;
    let mut page = page.recv_timeout(Duration::from_secs(5)).map_err(|_| {
        ServerError::new(
            ErrorCode::HistoryUnavailable,
            "history request did not complete",
        )
    })??;
    connection.defer_page(&mut page);
    Ok(ReplyBody::HistoryPage(page))
}

fn image_frames(
    connection: &Arc<Connection>,
    channel: ChannelId,
    image: u32,
    keys: Vec<u64>,
) -> Result<ReplyBody, ServerError> {
    let handle = connection
        .handle(channel)
        .ok_or_else(|| ServerError::new(ErrorCode::UnknownChannel, "unknown channel"))?;
    let (reply, frames) = mpsc::channel();
    handle.send(SessionCommand::ImageFrames { image, keys, reply })?;
    let frames = frames
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| ServerError::new(ErrorCode::BadRequest, "image request did not complete"))??;
    Ok(ReplyBody::ImageFrames(frames))
}

fn live_search(
    connection: &Arc<Connection>,
    channel: ChannelId,
    query: String,
    ignore_case: bool,
    before: HistoryCursor,
    max_results: u16,
) -> Result<ReplyBody, ServerError> {
    let handle = connection
        .handle(channel)
        .ok_or_else(|| ServerError::new(ErrorCode::UnknownChannel, "unknown channel"))?;
    let (reply, response) = mpsc::channel();
    handle.send(SessionCommand::Search {
        query,
        ignore_case,
        before,
        max_results,
        reply,
    })?;
    Ok(ReplyBody::SearchPage(
        response
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| {
                ServerError::new(ErrorCode::HistoryUnavailable, "search did not complete")
            })??,
    ))
}

fn attach(
    session: SessionId,
    size: Option<Size>,
    request: RequestId,
    registry: &Registry,
    connection: &Arc<Connection>,
    last_channel: &AtomicU32,
) -> Result<(), ServerError> {
    let _operation = registry.session_operation();
    if !registry.can_attach(session) {
        return Err(ServerError::unknown_session(session));
    }
    let handle = registry
        .handle(session)
        .ok_or_else(|| ServerError::unknown_session(session))?;
    let channel = ChannelId(
        last_channel
            .load(Ordering::Relaxed)
            .checked_add(1)
            .ok_or_else(|| ServerError::new(ErrorCode::BadRequest, "channel IDs exhausted"))?,
    );
    let id = AttachmentId(
        NEXT_ATTACHMENT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| ServerError::new(ErrorCode::BadRequest, "attachment IDs exhausted"))?,
    );
    last_channel.store(channel.0, Ordering::Release);
    let sink = AttachmentSink::outbox(OutboxSink::new(connection, channel, session));
    connection.attach(
        channel,
        id,
        request,
        handle,
        match size {
            Some(size) => SessionCommand::Attach {
                id,
                channel,
                size,
                sink,
            },
            None => SessionCommand::AttachWithoutResize { id, channel, sink },
        },
    )
}
