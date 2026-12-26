use crate::{
    ErrorCode, HistoryCursor, Message, MetadataEvent, MouseAction, MouseEvent, ReplyBody,
    RequestBody, Row, SavedScreen, SearchSource, ServerPath, Size, Version,
};

pub const MAX_COLS: u16 = 4096;
pub const MAX_ROWS: u16 = 1024;
pub const MAX_LINK_SPANS: usize = 1024;
pub const MAX_LINK_URI: usize = 2048;
pub const MAX_CLIPBOARD_TEXT: usize = 1024 * 1024;

pub const MAX_INPUT: usize = 1024 * 1024;

pub fn validate_search(query: &str, max_results: u16) -> Result<(), ErrorCode> {
    if !(1..=256).contains(&query.len()) {
        return Err(ErrorCode::BadRequest);
    }
    validate_page_size(max_results)
}

pub fn validate_size(size: Size) -> Result<(), ErrorCode> {
    if (1..=MAX_COLS).contains(&size.cols) && (1..=MAX_ROWS).contains(&size.rows) {
        Ok(())
    } else {
        Err(ErrorCode::BadSize)
    }
}

pub fn validate_input(input: &[u8]) -> Result<(), ErrorCode> {
    if input.len() <= MAX_INPUT {
        Ok(())
    } else {
        Err(ErrorCode::BadRequest)
    }
}

pub const MAX_PATH: usize = 4096;

pub fn validate_path(path: &ServerPath) -> Result<(), ErrorCode> {
    if path.0.is_empty() {
        Err(ErrorCode::BadPath)
    } else {
        Ok(())
    }
}

pub fn validate_absolute_path(path: &ServerPath) -> Result<(), ErrorCode> {
    if path.is_absolute() && bounded(path) {
        Ok(())
    } else {
        Err(ErrorCode::BadPath)
    }
}

pub fn validate_relative_path(path: &ServerPath) -> Result<(), ErrorCode> {
    if !path.0.starts_with(b"/") && bounded(path) {
        Ok(())
    } else {
        Err(ErrorCode::BadPath)
    }
}

fn bounded(path: &ServerPath) -> bool {
    path.0.len() <= MAX_PATH && !path.0.contains(&0)
}

pub fn validate_environment(
    environment: &std::collections::BTreeMap<String, String>,
) -> Result<(), ErrorCode> {
    if environment.len() > 128
        || environment
            .iter()
            .any(|(key, value)| key.is_empty() || key.contains(['=', '\0']) || value.contains('\0'))
        || environment
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum::<usize>()
            > 64 * 1024
    {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}

pub fn validate_versions(versions: &[Version]) -> Result<(), ErrorCode> {
    if versions.is_empty() {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}

impl Message {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        match self {
            Self::Hello { versions } => validate_versions(versions),
            Self::HelloReply {
                versions, server, ..
            } => {
                validate_versions(versions)?;
                server.validate()
            }
            Self::Request { body, .. } => validate_request(body),
            Self::Reply { body, .. } => validate_reply(body),
            Self::Input(input) => validate_input(input),
            Self::TerminalInput(input) => input.validate(),
            Self::Mouse(event) => validate_mouse(event),
            Self::CellSize(cell) => {
                if (1..=4096).contains(&cell.width) && (1..=4096).contains(&cell.height) {
                    Ok(())
                } else {
                    Err(ErrorCode::BadSize)
                }
            }
            Self::Frame(frame) => {
                validate_size(frame.size)?;
                frame
                    .graphics
                    .as_ref()
                    .map_or(Ok(()), crate::Graphics::validate)
            }
            Self::Metadata(MetadataEvent::ScreenPrompts { rows, .. }) => {
                validate_prompts(rows, usize::from(MAX_ROWS))
            }
            Self::Metadata(MetadataEvent::Links { rows, .. }) => {
                validate_links(rows, usize::from(MAX_ROWS))
            }
            Self::Metadata(MetadataEvent::Directory(path)) => validate_path(path),
            Self::Metadata(MetadataEvent::ClipboardWrite(text)) => {
                if text.is_empty() || text.len() > MAX_CLIPBOARD_TEXT {
                    Err(ErrorCode::BadRequest)
                } else {
                    Ok(())
                }
            }
            Self::Progress { progress, .. } => {
                if progress
                    .progress
                    .is_some_and(|progress| progress.percent.is_some_and(|value| value > 100))
                {
                    Err(ErrorCode::BadRequest)
                } else {
                    Ok(())
                }
            }
            Self::FilesChanged { changes, .. } => changes.validate(),
            Self::SessionMetadata { metadata, .. } => validate_path(&metadata.directory),
            Self::Changed { .. }
            | Self::GitChanged { .. }
            | Self::UnsupportedRequest { .. }
            | Self::UnreadableReply { .. }
            | Self::ServerRestarting
            | Self::FrameAck { .. }
            | Self::VersionUnsupported
            | Self::SessionEnded { .. }
            | Self::Fatal(_)
            | Self::Metadata(
                MetadataEvent::Title(_)
                | MetadataEvent::ForegroundProcess { .. }
                | MetadataEvent::Bell
                | MetadataEvent::History { .. }
                | MetadataEvent::InputModes(_)
                | MetadataEvent::CursorBlinking(_),
            ) => Ok(()),
        }
    }
}

fn validate_mouse(event: &MouseEvent) -> Result<(), ErrorCode> {
    let valid = match event.action {
        MouseAction::Press | MouseAction::Release => {
            event.button.is_some() && event.scroll.is_none()
        }
        MouseAction::Motion => event.scroll.is_none(),
        MouseAction::Scroll => event.button.is_none() && event.scroll.is_some(),
    };
    if valid {
        Ok(())
    } else {
        Err(ErrorCode::BadRequest)
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep request validation exhaustive in one place"
)]
fn validate_request(body: &RequestBody) -> Result<(), ErrorCode> {
    match body {
        RequestBody::ClearScreen(channel) => {
            if *channel == crate::CONTROL {
                Err(ErrorCode::UnknownChannel)
            } else {
                Ok(())
            }
        }
        RequestBody::WriteInput { channel, bytes } => {
            if *channel == crate::CONTROL {
                return Err(ErrorCode::UnknownChannel);
            }
            validate_input(bytes)
        }
        RequestBody::AcknowledgeActivity(ids) | RequestBody::ClaimActivity(ids) => {
            if ids.len() <= crate::ACTIVITY_HISTORY_LIMIT {
                Ok(())
            } else {
                Err(ErrorCode::BadRequest)
            }
        }
        RequestBody::Git(request) => request.validate(),
        RequestBody::Files(request) => request.validate(),
        RequestBody::ListFolders(path) | RequestBody::ListEntries(path) => {
            validate_absolute_path(path)
        }
        RequestBody::Upload(chunk) => chunk.validate(),
        RequestBody::TunnelWrite(write) => write.validate(),
        RequestBody::OpenTunnel(port) => {
            if *port == 0 {
                Err(ErrorCode::BadRequest)
            } else {
                Ok(())
            }
        }
        RequestBody::Exec(request) => request.validate(),
        RequestBody::SyncSessionReferences { sessions, .. } => {
            if sessions.len() > 16_384 {
                Err(ErrorCode::BadRequest)
            } else {
                Ok(())
            }
        }
        RequestBody::ReportWorktreeTabs { worktrees, .. } => {
            if worktrees.len() > crate::MAX_PROJECTS {
                Err(ErrorCode::BadRequest)
            } else {
                Ok(())
            }
        }
        RequestBody::MutateProject(intent) => intent.mutation.validate(),
        RequestBody::WriteServerSettings(settings) => settings.validate(),
        RequestBody::Search {
            source,
            query,
            max_results,
            ..
        } => {
            if *source == SearchSource::Live(crate::CONTROL) {
                return Err(ErrorCode::UnknownChannel);
            }
            validate_search(query, *max_results)
        }
        RequestBody::CreateSession {
            directory,
            size,
            environment,
            ..
        } => {
            validate_path(directory)?;
            validate_environment(environment)?;
            validate_size(*size)
        }
        RequestBody::Attach { size, .. } | RequestBody::Resize { size, .. } => validate_size(*size),
        RequestBody::HistoryPage {
            channel, max_rows, ..
        } => {
            if *channel == crate::CONTROL {
                return Err(ErrorCode::UnknownChannel);
            }
            validate_page_size(*max_rows)
        }
        RequestBody::SavedHistoryPage { max_rows, .. } => validate_page_size(*max_rows),
        RequestBody::ImageFrames { channel, keys, .. } => {
            if *channel == crate::CONTROL {
                return Err(ErrorCode::UnknownChannel);
            }
            if keys.is_empty() || keys.len() > crate::MAX_GRAPHICS_FRAMES {
                return Err(ErrorCode::BadRequest);
            }
            Ok(())
        }
        RequestBody::Pair(request) => request.validate(),
        RequestBody::WriteRemoteAccess(settings) => settings.validate(),
        RequestBody::StartPairingWithHosts(hosts) => crate::validate_pairing_hosts(hosts),
        RequestBody::SetSessionName {
            name, replacing, ..
        } => validate_session_names(&[name, replacing]),
        RequestBody::RegisterPush(token) => token.validate(),
        RequestBody::Authenticate(_)
        | RequestBody::UnregisterPush
        | RequestBody::SetPushNotifications(_)
        | RequestBody::ResetPush(_)
        | RequestBody::DeferImages
        | RequestBody::StreamImages
        | RequestBody::ShareImages
        | RequestBody::ReadRemoteAccess
        | RequestBody::StartPairing
        | RequestBody::CancelPairing
        | RequestBody::RevokeDevice(_)
        | RequestBody::CancelExec(_)
        | RequestBody::ReadActivity
        | RequestBody::IdentifyClient(_)
        | RequestBody::ReadCatalog { .. }
        | RequestBody::ListProjectSessions { .. }
        | RequestBody::CloseSession { .. }
        | RequestBody::MoveSession { .. }
        | RequestBody::CancelCreation(_)
        | RequestBody::ReadServerSettings
        | RequestBody::StopServerIfIdle
        | RequestBody::StopServer
        | RequestBody::ListSessions
        | RequestBody::EndSession(_)
        | RequestBody::AttachWithoutResize(_)
        | RequestBody::Detach(_)
        | RequestBody::Ping
        | RequestBody::ReadSavedScreen(_)
        | RequestBody::SetWorktreeHidden { .. }
        | RequestBody::DiscardSession(_)
        | RequestBody::SetTerminalColors(_)
        | RequestBody::SetSessionColors { .. }
        | RequestBody::TunnelRead(_)
        | RequestBody::CloseTunnel(_)
        | RequestBody::WatchSessionMetadata => Ok(()),
    }
}

fn validate_session_names(names: &[&Option<String>]) -> Result<(), ErrorCode> {
    names
        .iter()
        .filter_map(|name| name.as_deref())
        .try_for_each(crate::validate_session_name)
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep reply validation exhaustive in one place"
)]
fn validate_reply(body: &ReplyBody) -> Result<(), ErrorCode> {
    match body {
        ReplyBody::ActivityClaimed(ids) => {
            if ids.len() <= crate::ACTIVITY_HISTORY_LIMIT {
                Ok(())
            } else {
                Err(ErrorCode::BadRequest)
            }
        }
        ReplyBody::Activity(snapshot) => {
            if snapshot.events.len() <= crate::ACTIVITY_HISTORY_LIMIT
                && snapshot.agents.len() <= 16_384
                && snapshot.agents.iter().all(|agent| {
                    agent
                        .title
                        .as_ref()
                        .is_none_or(|title| title.len() <= crate::MAX_AGENT_TITLE)
                })
                && snapshot.tabs.len() <= crate::MAX_AGENT_TABS
                && snapshot.tabs.iter().all(crate::AgentTab::validate)
            {
                Ok(())
            } else {
                Err(ErrorCode::BadRequest)
            }
        }
        ReplyBody::Files(reply) => reply.validate(),
        ReplyBody::Folders(names) => crate::validate_folder_names(names),
        ReplyBody::Entries(entries) => crate::validate_path_entries(entries),
        ReplyBody::Uploaded(path) => crate::validate_uploaded(path.as_ref()),
        ReplyBody::Exec(reply) => reply.validate(),
        ReplyBody::TunnelData(data) => data.validate(),
        ReplyBody::Catalog(page) => page.validate(),
        ReplyBody::ProjectSessions(page) => page.validate(),
        ReplyBody::ServerSettings(settings) => settings.validate(),
        ReplyBody::SearchPage(page) => {
            if page.matches.len() > 500
                || page.scanned_rows > 2000
                || page.next == Some(HistoryCursor(0))
                || (page.scanned_rows == 0 && (!page.matches.is_empty() || page.next.is_some()))
                || page.matches.iter().any(|found| {
                    found.start >= found.end
                        || found.end > MAX_COLS
                        || found.row >= page.total_rows.saturating_add(u64::from(MAX_ROWS))
                })
                || page
                    .matches
                    .windows(2)
                    .any(|pair| (pair[0].row, pair[0].start) <= (pair[1].row, pair[1].start))
            {
                return Err(ErrorCode::BadRequest);
            }
            Ok(())
        }
        ReplyBody::Sessions(sessions) => {
            for session in sessions {
                validate_path(&session.directory)?;
            }
            Ok(())
        }
        ReplyBody::SessionCreated(session) => validate_path(&session.directory),
        ReplyBody::Attached { snapshot, .. } => {
            snapshot.graphics.validate()?;
            if let Some(graphics) = &snapshot.history_graphics {
                validate_page_graphics(graphics, snapshot.history.len())?;
            }
            validate_size(snapshot.size)?;
            validate_path(&snapshot.directory)?;
            validate_history(
                &snapshot.history,
                snapshot.history_cursor,
                snapshot.history_total,
                200,
            )?;
            validate_content_links(
                snapshot.links.as_deref().unwrap_or_default(),
                snapshot.history.len(),
                snapshot.history.len() + usize::from(snapshot.size.rows),
            )?;
            validate_prompts(
                &snapshot.prompts,
                snapshot.history.len() + usize::from(snapshot.size.rows),
            )
        }
        ReplyBody::ImageFrames(frames) => crate::validate_image_frames(frames),
        ReplyBody::HistoryPage(page) => {
            validate_history(&page.rows, page.next, page.total_rows, 500)?;
            if let Some(screen) = &page.screen {
                validate_saved_screen(screen)?;
            }
            if let Some(graphics) = &page.graphics {
                validate_page_graphics(graphics, page.rows.len())?;
            }
            let count = page.rows.len()
                + page
                    .screen
                    .as_ref()
                    .map_or(0, |screen| usize::from(screen.size.rows));
            validate_content_links(
                page.links.as_deref().unwrap_or_default(),
                page.rows.len(),
                count,
            )?;
            validate_prompts(&page.prompts, count)
        }
        ReplyBody::SavedScreen(screen) => validate_saved_screen(screen),
        ReplyBody::Paired(paired) => paired.validate(),
        ReplyBody::RemoteAccess(state) => state.validate(),
        ReplyBody::Pairing(offer) => offer.invite.validate(),
        ReplyBody::PushRegistered(registration) => registration.validate(),
        ReplyBody::Authenticated
        | ReplyBody::PushUnregistered
        | ReplyBody::ImagesDeferred
        | ReplyBody::ImagesStreamed
        | ReplyBody::ImagesShared
        | ReplyBody::ExecCancelled
        | ReplyBody::ActivityAcknowledged
        | ReplyBody::InputWritten
        | ReplyBody::ScreenCleared
        | ReplyBody::Git(_)
        | ReplyBody::ProjectMutated { .. }
        | ReplyBody::SessionReferencesSynced
        | ReplyBody::ClientIdentified(_)
        | ReplyBody::SessionClosed
        | ReplyBody::SessionMoved
        | ReplyBody::WorktreeTabsReported
        | ReplyBody::CreationCancelled
        | ReplyBody::ServerSettingsWritten
        | ReplyBody::ServerBusy
        | ReplyBody::ServerStopping
        | ReplyBody::SessionEnded
        | ReplyBody::Detached
        | ReplyBody::Resized
        | ReplyBody::TerminalColorsSet
        | ReplyBody::SessionColorsSet
        | ReplyBody::SessionNameSet
        | ReplyBody::SessionMetadataWatched
        | ReplyBody::Pong
        | ReplyBody::Error(_)
        | ReplyBody::TunnelOpened(_)
        | ReplyBody::TunnelWritten
        | ReplyBody::TunnelClosed
        | ReplyBody::SessionDiscarded => Ok(()),
    }
}

fn validate_page_size(max_rows: u16) -> Result<(), ErrorCode> {
    if (1..=500).contains(&max_rows) {
        Ok(())
    } else {
        Err(ErrorCode::BadRequest)
    }
}

fn validate_history(
    rows: &[Row],
    next: Option<HistoryCursor>,
    total: u64,
    limit: usize,
) -> Result<(), ErrorCode> {
    if rows.len() > limit
        || rows.len() as u64 > total
        || next == Some(HistoryCursor(0))
        || (rows.is_empty() && next.is_some())
        || rows.iter().enumerate().any(|(index, row)| {
            usize::from(row.index) != index
                || row.runs.iter().any(|run| run.width == 0)
                || row.runs.iter().map(|run| u64::from(run.width)).sum::<u64>()
                    > u64::from(MAX_COLS)
        })
    {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}

fn validate_page_graphics(graphics: &crate::Graphics, rows: usize) -> Result<(), ErrorCode> {
    graphics.validate()?;
    let rows = i64::try_from(rows).map_err(|_| ErrorCode::BadRequest)?;
    if graphics
        .placements
        .iter()
        .any(|placement| !placement.covers(graphics.cell, rows))
    {
        return Err(ErrorCode::BadRequest);
    }
    Ok(())
}

fn validate_saved_screen(screen: &SavedScreen) -> Result<(), ErrorCode> {
    screen.graphics.validate()?;
    validate_size(screen.size)?;
    if screen.rows.len() != usize::from(screen.size.rows)
        || screen.cursor.row >= screen.size.rows
        || screen.cursor.col >= screen.size.cols
        || screen.rows.iter().enumerate().any(|(index, row)| {
            usize::from(row.index) != index
                || row.runs.iter().any(|run| run.width == 0)
                || row.runs.iter().map(|run| u64::from(run.width)).sum::<u64>()
                    > u64::from(screen.size.cols)
        })
    {
        return Err(ErrorCode::BadRequest);
    }
    Ok(())
}

fn validate_content_links(
    rows: &[crate::LinkRow],
    history: usize,
    count: usize,
) -> Result<(), ErrorCode> {
    let split = rows
        .iter()
        .position(|row| usize::from(row.row) >= history)
        .unwrap_or(rows.len());
    validate_links(&rows[..split], history)?;
    validate_links(&rows[split..], count)
}

fn validate_links(rows: &[crate::LinkRow], count: usize) -> Result<(), ErrorCode> {
    if rows.len() > count
        || rows.iter().map(|row| row.spans.len()).sum::<usize>() > MAX_LINK_SPANS
        || rows.windows(2).any(|pair| pair[0].row >= pair[1].row)
        || rows.iter().any(|row| {
            usize::from(row.row) >= count
                || row.spans.is_empty()
                || row.spans.windows(2).any(|pair| pair[0].end > pair[1].start)
                || row.spans.iter().any(|span| {
                    span.start >= span.end
                        || span.end > MAX_COLS
                        || span.uri.is_empty()
                        || span.uri.len() > MAX_LINK_URI
                        || span.uri.chars().any(char::is_control)
                })
        })
    {
        return Err(ErrorCode::BadRequest);
    }
    Ok(())
}

fn validate_prompts(rows: &[u16], count: usize) -> Result<(), ErrorCode> {
    if rows.len() > count
        || rows.windows(2).any(|pair| pair[0] >= pair[1])
        || rows.last().is_some_and(|row| usize::from(*row) >= count)
    {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}
