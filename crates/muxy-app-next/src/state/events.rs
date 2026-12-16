use muxy_app_core::ServerId;
use muxy_client::{ClientError, ClientEvent};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{ExitReason, SessionId};

use super::catalog::Cleanup;
use super::messages::Damage;
use super::pane_runtime::copy;
use super::{Effect, Epoch, Quitting, S, Screen, Then};

impl S {
    pub(super) fn receive(&mut self, epoch: Epoch, update: Update, effects: &mut Vec<Effect>) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        match update {
            Update::ServerInfo(info, features) => {
                server.info = Some(info);
                server.features = features;
            }
            Update::Connected(sessions) => self.connected(epoch, sessions, effects),
            Update::ConnectFailed(error, reason) => {
                self.connect_failed(id, error, reason, effects);
            }
            Update::ServerStopped { restart, result } => {
                server.stopping = false;
                match result {
                    Ok(()) => {
                        server.retry.held = !restart;
                        self.disconnect(id, effects);
                        if restart {
                            self.connect(id, Work::Connect, effects);
                        }
                    }
                    Err(error) => self.fail(
                        self.server_message(
                            id,
                            &tr!("Could not stop server: %@", error.to_string()),
                        ),
                        effects,
                    ),
                }
            }
            Update::Catalog(result) => self.catalog(epoch, result, effects),
            Update::RestoreSessions(result) if id.is_local() => {
                self.restore_sessions(epoch, result, effects);
            }
            Update::ProjectMutated { operation, result } => {
                self.mutated(epoch, operation, result, effects);
            }
            Update::ProjectSessions { project, result } => {
                self.session_page(epoch, project, result, effects);
            }
            Update::CreationCancelled { operation, result } => {
                self.cleanup_result(id, Cleanup::Cancel(operation), result, effects);
            }
            Update::Discarded { session, result } => {
                self.cleanup_result(id, Cleanup::Discard(session), result, effects);
            }
            Update::SessionMoved {
                session,
                result: Ok(()),
            } => {
                self.state.settle_session_move(id, session);
                effects.push(self.save());
            }
            Update::SessionNamed {
                session,
                name,
                result,
            } => {
                let name = match result {
                    Ok(()) => name,
                    Err(ClientError::Server(error))
                        if error.code == muxy_protocol::ErrorCode::UnknownSession =>
                    {
                        None
                    }
                    _ => return,
                };
                if self.state.given_session_names(id).get(&session) != name.as_ref() {
                    self.state.record_session_name(id, session, name);
                    effects.push(self.save());
                }
            }
            Update::ReferencesSynced(Err(error)) => {
                self.disconnect(id, effects);
                if !matches!(error, ClientError::Disconnected) {
                    self.server_problem(
                        id,
                        tr!("Could not register open terminals: %@", error.to_string()).to_string(),
                        effects,
                    );
                }
            }
            Update::Error(error) => self.server_problem(id, error, effects),
            update if server.ready() => self.pane_update(epoch, update, effects),
            _ => {}
        }
    }

    fn pane_update(&mut self, epoch: Epoch, update: Update, effects: &mut Vec<Effect>) {
        let id = epoch.server;
        match update {
            Update::Attached { .. }
            | Update::AttachFailed { .. }
            | Update::Saved { .. }
            | Update::EndReason { .. } => self.attachment_reply(epoch, update, effects),
            Update::CloseSessionPanes(session) => self.ended(id, session, effects),
            Update::EndedAll(result) if id.is_local() && self.quitting == Quitting::EndAll => {
                self.quitting = Quitting::Idle;
                match result {
                    Ok(()) => self.transact(
                        Then::Changed,
                        |state| {
                            state.clear_terminal_panes(id)?;
                            for session in state.pending_discards(id).to_vec() {
                                state.complete_discard(id, session);
                            }
                            Ok(())
                        },
                        effects,
                    ),
                    Err(error) => self.fail(error.to_string(), effects),
                }
            }
            Update::CloseChecked {
                check,
                session,
                result: Ok(None),
            } => {
                if let Some(request) = &self.close_request
                    && request.check == Some(check)
                    && let [(pane, owner, target)] = request.ending.as_slice()
                    && (*owner, *target) == (id, session)
                    && self.state.pane_session(*pane) == Some((id, session))
                    && let Some(placed) = self.state.placed_pane(*pane)
                    && let (Some(project), Some(tab)) = (placed.project, placed.tab)
                    && !tab.pinned
                    && tab.panes.len() == 1
                    && request.tabs == [tab.id]
                {
                    let (project, tab) = (project.id, tab.id);
                    self.close_request = None;
                    self.transact(
                        Then::Removed(id),
                        |state| {
                            state.close_tab(project, tab)?;
                            if !state.session_references(id).contains(&session) {
                                state.queue_discard(id, session);
                            }
                            Ok(())
                        },
                        effects,
                    );
                }
            }
            _ => {}
        }
    }

    pub(super) fn receive_event(
        &mut self,
        epoch: Epoch,
        event: ClientEvent,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        match event {
            ClientEvent::Metadata { channel, event } => {
                self.metadata(epoch, channel, event, effects);
            }
            ClientEvent::ClipboardWrite { channel, write } => {
                if self.channel(epoch, channel).is_some()
                    && let Some(text) = write.take()
                {
                    copy(text, effects);
                }
            }
            ClientEvent::SessionMetadata { session, metadata } => {
                let title = muxy_app_core::title::derive(
                    &metadata.title,
                    metadata.process.as_ref(),
                    &metadata.directory,
                );
                let mut moved = false;
                for pane in self.state.session_panes(id, session).collect::<Vec<_>>() {
                    let _ = self.state.set_pane_title(pane, title.clone());
                    moved |= self.state.remember_directory(pane, &metadata.directory);
                }
                if moved {
                    effects.push(Effect::save_soon());
                }
                effects.push(Effect::RedrawShared);
            }
            ClientEvent::Progress { session, progress } => {
                if !server
                    .references
                    .as_deref()
                    .unwrap_or_default()
                    .contains(&session)
                {
                    return;
                }
                let previous = server
                    .progress
                    .insert(session, progress)
                    .unwrap_or_default();
                if progress.completed > previous.completed {
                    for pane in self.state.session_panes(id, session) {
                        if Some(pane) != self.state.window().active_pane {
                            self.pane_runtime.entry(pane).or_default().completed = true;
                        }
                    }
                }
                effects.push(Effect::RedrawShared);
            }
            ClientEvent::Frame { channel, frame } if server.ready() => {
                let known = channel.0 <= server.last_channel;
                if let Some((id, pane)) = self.channel(epoch, channel)
                    && let Some(Screen::Live(_, terminal)) = &mut pane.screen
                {
                    let damage = if frame.reset || frame.size != terminal.grid.size {
                        Damage::All
                    } else {
                        Damage::Rows(frame.rows.iter().map(|r| r.index).collect())
                    };
                    effects.push(epoch.send(Work::Ack(channel, terminal.apply(&frame))));
                    effects.push(Effect::Rows(id, damage));
                } else if known {
                    effects.push(epoch.send(Work::Ack(channel, frame.seq)));
                }
            }
            ClientEvent::SessionEnded { session, reason } => {
                server.progress.remove(&session);
                if reason != ExitReason::ServerStopped {
                    self.ended(id, session, effects);
                }
            }
            ClientEvent::SessionsChanged { revision } => {
                server.sessions_revision = server.sessions_revision.max(revision);
                self.refresh_sessions(effects);
            }
            ClientEvent::CatalogChanged { revision } => {
                server.catalog.dirty = server.catalog.dirty.max(revision);
                self.refresh_catalog(epoch, effects);
            }
            ClientEvent::ServerRestarting if id.is_local() && !server.stopping => {
                server.restarting = Some(server.info.as_ref().map_or(0, |info| info.instance));
            }
            ClientEvent::Disconnected => {
                let restarting = server.restarting.take();
                self.disconnect(id, effects);
                if let Some(instance) = restarting {
                    self.connect(id, Work::ReconnectAfterUpdate(instance), effects);
                } else if !id.is_local() {
                    self.schedule_retry(id, None, effects);
                }
            }
            _ => {}
        }
    }

    pub(super) fn ended(&mut self, id: ServerId, session: SessionId, effects: &mut Vec<Effect>) {
        if self.state.session_references(id).contains(&session) {
            self.transact(
                Then::Changed,
                |state| state.close_session_panes(id, session),
                effects,
            );
        }
    }
}
