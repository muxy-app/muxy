use muxy_app_core::ServerId;
use muxy_client::{ClientError, ClientEvent};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work, missing_session};
use muxy_protocol::{ExitReason, SessionId};

use super::catalog::Cleanup;
use super::messages::Damage;
use super::pane_runtime::copy;
use super::{Effect, Effects, Epoch, S, Screen, Then};

impl S {
    #[allow(
        clippy::too_many_lines,
        reason = "Dispatch worker replies after checking their connection generation"
    )]
    pub(super) fn receive(&mut self, epoch: Epoch, update: Update, out: &mut Effects) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        match update {
            Update::ServerSettings(_) | Update::RemoteAccess(_) | Update::Pairing(_)
                if id.is_local() && server.ready() =>
            {
                self.local_result(update, out);
            }
            Update::PreparedForInstall(_) | Update::ServerChecked(_) if id.is_local() => {
                self.update_result(update, out);
            }
            Update::ServerInfo(info, features) => {
                server.info = Some(info);
                server.features = features;
                if server.ready() {
                    self.check_remote(epoch, out);
                }
            }
            Update::Connected(sessions) => self.connected(epoch, sessions, out),
            Update::ConnectFailed(error, reason) => {
                self.connect_failed(id, error, reason, out);
            }
            Update::ServerStopped { restart, result } => {
                server.stopping = false;
                match result {
                    Ok(()) => {
                        server.retry.held = !restart;
                        self.disconnect(id, out);
                        if restart {
                            self.connect(id, Work::Connect, out);
                        }
                    }
                    Err(error) => {
                        let msg = tr!("Could not stop server: %@", error.to_string());
                        self.fail(self.server_message(id, &msg), out);
                    }
                }
            }
            Update::RestartedIfIdle(Ok(true)) if !id.is_local() && server.ready() => {
                server.restarted_for = server
                    .outdated
                    .as_ref()
                    .and_then(muxy_desktop_core::remote_servers::Outdated::waiting)
                    .map(String::from);
                self.disconnect(id, out);
                self.connect(id, Work::Connect, out);
            }
            Update::Git { request, result } if server.ready() => {
                self.git_reply(epoch, request, result, out);
            }
            Update::ProjectLayouts { .. } | Update::ProjectLayout { .. } if server.ready() => {
                self.layout_update(epoch, update, out);
            }
            Update::Catalog(result) => self.catalog(epoch, result, out),
            Update::RestoreSessions(result) if id.is_local() => {
                self.restore_sessions(epoch, result, out);
            }
            Update::ProjectMutated { operation, result } => {
                self.mutated(epoch, operation, result, out);
            }
            Update::ProjectSessions { project, result } => {
                self.session_page(epoch, project, result, out);
            }
            Update::CreationCancelled { operation, result } => {
                self.cleanup_result(id, Cleanup::Cancel(operation), result, out);
            }
            Update::Discarded { session, result } => {
                self.cleanup_result(id, Cleanup::Discard(session), result, out);
            }
            Update::SessionLocated { session, result } => self.located(epoch, session, result, out),
            Update::SessionMoved { session, result } => self.moved(epoch, session, result, out),
            Update::SessionNamed {
                session,
                name,
                result,
            } => {
                self.session_named(id, session, name, result, out);
            }
            Update::ReferencesSynced(Err(error)) => {
                self.disconnect(id, out);
                if !matches!(error, ClientError::Disconnected) {
                    let msg = tr!("Could not register open terminals: %@", error.to_string());
                    self.server_problem(id, msg.into_owned(), out);
                }
            }
            Update::Error(error) => self.server_problem(id, error, out),
            Update::Flushed => self.flushed(epoch, out),
            Update::CloseSessionPanes(session) => self.ended(id, session, out),
            Update::EndedAll(result) if id.is_local() => self.ended_all(result, out),
            Update::CloseChecked {
                check,
                session,
                result,
            } if server.ready() => self.checked(epoch, check, session, result, out),
            Update::Activity(result) if server.ready() => {
                self.activity_received(id, result, out);
            }
            Update::ActivityClaimed(Ok(ids)) if server.ready() => {
                self.notify_activity(id, &ids, true, out);
            }
            Update::ActivityAcknowledged { ids, result } if server.ready() => {
                server.activity.acknowledged(&ids, result.is_ok());
                out.push(Effect::RedrawShared);
            }
            Update::ImageFrames { .. } if server.ready() => self.image_reply(epoch, update, out),
            Update::History { pane, .. } | Update::Search { pane, .. } if server.ready() => {
                self.page_reply(id, pane, update, out);
            }
            Update::Attached { .. } | Update::AttachFailed { .. } => {
                self.attachment_reply(epoch, update, out);
            }
            Update::EndReason { .. } | Update::Saved { .. } if server.ready() => {
                self.attachment_reply(epoch, update, out);
            }
            _ => {}
        }
    }

    fn session_named(
        &mut self,
        id: ServerId,
        session: SessionId,
        name: Option<String>,
        result: Result<(), ClientError>,
        out: &mut Effects,
    ) {
        let name = match result {
            Ok(()) => name,
            Err(e) if missing_session(&e) => None,
            _ => return,
        };
        if self.state.given_session_names(id).get(&session) != name.as_ref() {
            self.state.record_session_name(id, session, name);
            out.push(Effect::save());
        }
    }

    pub(super) fn receive_event(&mut self, epoch: Epoch, event: ClientEvent, out: &mut Effects) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        match event {
            ClientEvent::GitChanged { project } if server.ready() => {
                self.status.refresh(epoch, project, out);
                self.scan(project, out);
            }
            ClientEvent::Metadata { channel, event } => {
                self.metadata(epoch, channel, event, out);
            }
            ClientEvent::ClipboardWrite { channel, write } => {
                if self.channel(epoch, channel).is_some()
                    && let Some(text) = write.take()
                {
                    copy(text, out);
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
                    out.push(Effect::save_soon());
                }
                out.push(Effect::RedrawShared);
            }
            ClientEvent::RemoteAccessChanged { .. } if id.is_local() && server.ready() => {
                self.read_phone(out);
            }
            ClientEvent::ActivityChanged { revision } if server.ready() => {
                server.activity.revision = revision;
                server.read_activity(id, out);
            }
            ClientEvent::Progress { session, progress } => {
                let refs = server.references.as_deref().unwrap_or_default();
                if !refs.contains(&session) {
                    return;
                }
                let old = server
                    .progress
                    .insert(session, progress)
                    .unwrap_or_default();
                if progress.completed > old.completed && !server.agents.contains(&session) {
                    for pane in self.state.session_panes(id, session) {
                        if Some(pane) != self.state.window().active_pane
                            && !(self.quick.visible && self.active(super::Win::Quick) == Some(pane))
                        {
                            self.pane_runtime.entry(pane).or_default().completed = true;
                        }
                    }
                }
                out.push(Effect::RedrawShared);
            }
            ClientEvent::Frame { channel, frame } if server.ready() => {
                let known = channel.0 <= server.last_channel;
                self.apply_frame(epoch, channel, &frame, known, out);
            }
            ClientEvent::SessionEnded { session, reason } => {
                server.progress.remove(&session);
                server.forget_activity(session);
                self.sync_alerts(out);
                self.restart_if_idle(id, out);
                if reason != ExitReason::ServerStopped {
                    self.ended(id, session, out);
                }
            }
            ClientEvent::SessionsChanged { revision } => {
                server.sessions_revision = server.sessions_revision.max(revision);
                self.refresh_sessions(out);
                self.refresh_switchers();
            }
            ClientEvent::CatalogChanged { revision } => {
                server.catalog.dirty = server.catalog.dirty.max(revision);
                self.refresh_catalog(epoch, out);
            }
            ClientEvent::ServerRestarting if id.is_local() && !server.stopping => {
                server.restarting = Some(server.info.as_ref().map_or(0, |info| info.instance));
            }
            ClientEvent::Disconnected => {
                let restarting = server.restarting.take();
                self.disconnect(id, out);
                if let Some(instance) = restarting {
                    self.connect(id, Work::ReconnectAfterUpdate(instance), out);
                } else if !id.is_local() {
                    self.schedule_retry(id, None, out);
                }
            }
            _ => {}
        }
    }

    pub(super) fn ended(&mut self, id: ServerId, session: SessionId, out: &mut Effects) {
        if self.state.session_panes(id, session).next().is_some() {
            super::transact(out, Then::Changed, move |state| {
                if id.is_local()
                    && state
                        .quick_terminal()
                        .and_then(muxy_app_core::Pane::session)
                        == Some(session)
                {
                    state.close_ended_quick_terminal();
                }
                state.close_session_panes(id, session)
            });
        }
    }
}

impl S {
    fn apply_frame(
        &mut self,
        epoch: Epoch,
        channel: muxy_protocol::ChannelId,
        frame: &muxy_protocol::ScreenFrame,
        known: bool,
        out: &mut Effects,
    ) {
        let follow = self.terminal.options.scroll_on_output;
        let animate = self.terminal.options.output_scroll_animation;
        let now = self.frame_time;
        if let Some((id, pane)) = self.channel(epoch, channel)
            && let Some(Screen::Live(_, terminal)) = &mut pane.screen
        {
            pane.session_size = Some(frame.size);
            let changed = !frame.rows.is_empty() || frame.cursor != terminal.grid.cursor;
            let reset = frame.reset || frame.size != terminal.grid.size;
            let following = pane.scroll.view.is_none();
            if reset || (!following && follow && changed) {
                pane.glide = None;
                pane.scroll = super::scroll::Scroll::default();
            }
            let seq = terminal.apply(frame);
            let growth = pane
                .history_before
                .take()
                .filter(|_| animate)
                .and_then(|n| terminal.grid.history_total.checked_sub(n));
            if frame.graphics.is_some() || reset || (!following && pane.scroll.view.is_none()) {
                pane.sync_images(id, now, out);
            }
            if !pane.wait_for_pixels(seq) {
                out.push(epoch.send(Work::Ack(channel, seq)));
            }
            if pane.scroll.view.is_some() {
                return;
            }
            pane.schedule_find(id, out);
            pane.validate_selection();
            if !changed
                && !reset
                && following
                && frame.graphics.is_none()
                && growth.is_none()
                && !pane.bar.visible()
                && pane.selection.is_none()
                && pane.find.is_none()
                && pane.link.is_none()
            {
                return;
            }
            let damage = if reset || !following {
                Damage::All
            } else if let Some(rows) = growth {
                Damage::Growth(rows)
            } else {
                Damage::Rows(frame.rows.iter().map(|r| r.index).collect())
            };
            out.push(Effect::Rows(id, damage));
        } else if known {
            out.push(epoch.send(Work::Ack(channel, frame.seq)));
        }
    }
}
