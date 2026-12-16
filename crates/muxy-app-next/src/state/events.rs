use std::collections::BTreeMap;

use muxy_app_core::{PaneId, ProjectStatus, ServerId};
use muxy_client::{ClientError, ClientEvent};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{ChannelId, ExitReason, ForegroundProcess, MetadataEvent, SessionId, Size};

use super::catalog::Cleanup;
use super::{Effect, Epoch, PaneRuntime, Quitting, Request, S, Screen, Then};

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
            Update::Attached {
                pane,
                session,
                attachment,
                created,
            } => {
                self.attached(epoch, pane, session, attachment, created, effects);
            }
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
            Update::AttachFailed { pane, error, .. } => {
                if self.finish_attach(epoch, pane).is_some() {
                    self.server_problem(id, error.to_string(), effects);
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
                if let Some((_, pane)) = self.channel(epoch, channel)
                    && let Some(Screen::Live(_, terminal)) = &mut pane.screen
                {
                    effects.push(epoch.send(Work::Ack(channel, terminal.apply(&frame))));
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
}

impl S {
    fn channel(&mut self, epoch: Epoch, channel: ChannelId) -> Option<(PaneId, &mut PaneRuntime)> {
        self.pane_runtime.iter_mut().find_map(|(&id, pane)| {
            let Screen::Live(owner, terminal) = pane.screen.as_ref()? else {
                return None;
            };
            (*owner == epoch && terminal.channel() == channel).then_some((id, pane))
        })
    }

    fn metadata(
        &mut self,
        epoch: Epoch,
        channel: ChannelId,
        event: MetadataEvent,
        effects: &mut Vec<Effect>,
    ) {
        let Some((id, pane)) = self.channel(epoch, channel) else {
            return;
        };
        let Some(Screen::Live(_, terminal)) = &mut pane.screen else {
            return;
        };
        match event {
            MetadataEvent::Title(title) => pane.title = title,
            MetadataEvent::Directory(directory) => pane.directory = Some(directory),
            MetadataEvent::ForegroundProcess { name, is_shell } => {
                pane.process = Some(ForegroundProcess { name, is_shell });
            }
            MetadataEvent::ScreenPrompts { seq, rows } => {
                return terminal.grid.screen_prompts(seq, rows);
            }
            MetadataEvent::Links { seq, rows } => return terminal.grid.links.replace(seq, rows),
            MetadataEvent::History { total_rows } => {
                terminal.grid.history_total = total_rows;
                terminal.grid.history_fresh = false;
                return;
            }
            MetadataEvent::ClipboardWrite(text) => return copy(text, effects),
            _ => return,
        }
        if let Some(directory) = &pane.directory {
            let title = muxy_app_core::title::derive(&pane.title, pane.process.as_ref(), directory);
            let _ = self.state.set_pane_title(id, title);
            effects.push(Effect::RedrawShared);
        }
    }

    fn ended(&mut self, id: ServerId, session: SessionId, effects: &mut Vec<Effect>) {
        if self.state.session_references(id).contains(&session) {
            self.transact(
                Then::Changed,
                |state| state.close_session_panes(id, session),
                effects,
            );
        }
    }

    pub(super) fn sync_screens(&mut self, effects: &mut Vec<Effect>) {
        let current = self
            .state
            .current_project()
            .filter(|p| p.status() == ProjectStatus::Available);
        self.pane_runtime.retain(|&id, pane| {
            let placed = self.state.placed_pane(id);
            if let Some(Screen::Live(epoch, terminal)) = &pane.screen
                && placed.is_none_or(|p| {
                    p.project
                        .is_some_and(|p| current.is_none_or(|c| c.id != p.id))
                })
            {
                effects.push(epoch.send(Work::Detach(terminal.channel())));
                pane.freeze();
            }
            placed.is_some()
        });
    }

    pub(super) fn request_attach(&mut self, pane: PaneId, size: Size, effects: &mut Vec<Effect>) {
        let Some(project) = self.state.pane_project(pane) else {
            return;
        };
        let id = project.server_id;
        let Some(server) = self.servers.get(&id) else {
            return;
        };
        if !server.ready()
            || self.quitting != Quitting::Idle
            || !matches!(
                self.state.pane(pane).map(|p| &p.content),
                Some(muxy_app_core::PaneContent::Terminal { .. })
            )
            || server.catalog.restore.is_some()
            || !self.state.project_intents(id).is_empty()
            || self.pending.contains_key(&pane)
            || project.status() == ProjectStatus::Missing
        {
            return;
        }
        let epoch = server.epoch(id);
        let mut next = Box::new(self.state.clone());
        let directory = next.prepare_creation(pane, &project.directory).into();
        let session = next.pane_session(pane).map(|(_, s)| s);
        let work = Work::Attach {
            tag: muxy_desktop_core::boot::attach_tag(),
            pane,
            project: project.id,
            session,
            directory,
            size,
            environment: BTreeMap::new(),
            colors: None,
            resume_from: next.resume_source(pane),
        };
        effects.push(Effect::Save(
            next,
            Then::Attach(epoch, pane, Box::new(work)),
        ));
    }

    fn finish_attach(&mut self, epoch: Epoch, pane: PaneId) -> Option<bool> {
        let pending = self.pending.get(&pane)?;
        if pending.owner != epoch || !matches!(pending.kind, Request::Attach) {
            return None;
        }
        self.pending.remove(&pane).map(|p| p.detached)
    }

    fn attached(
        &mut self,
        epoch: Epoch,
        pane: PaneId,
        session: SessionId,
        attachment: muxy_client::Attachment,
        created: bool,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let channel = attachment.terminal.channel();
        let Some(detached) = self.finish_attach(epoch, pane) else {
            effects.push(epoch.send(Work::Detach(channel)));
            return;
        };
        if let Some(server) = self.server(epoch) {
            server.last_channel = server.last_channel.max(channel.0);
        }
        if self.state.pane_server(pane) != Some(id) {
            if created && !detached {
                self.transact(
                    Then::Cleanup(id),
                    |state| {
                        state.queue_discard(id, session);
                        Ok(())
                    },
                    effects,
                );
            } else {
                effects.push(epoch.send(Work::Detach(channel)));
            }
            return;
        }
        if let Err(error) = self.state.set_pane_session(pane, Some(session)) {
            effects.push(epoch.send(Work::Detach(channel)));
            self.fail(error.to_string(), effects);
            return;
        }
        self.pane_runtime.insert(
            pane,
            PaneRuntime {
                screen: Some(Screen::Live(epoch, attachment.terminal)),
                title: attachment.title,
                directory: Some(attachment.directory),
                process: attachment.process,
                completed: false,
            },
        );
        effects.push(self.save());
        self.sync_references(effects);
        self.sync_screens(effects);
    }
}

fn copy(text: String, effects: &mut Vec<Effect>) {
    if !text.is_empty() && text.len() <= muxy_protocol::MAX_CLIPBOARD_TEXT {
        effects.push(Effect::Copy(text));
    }
}
