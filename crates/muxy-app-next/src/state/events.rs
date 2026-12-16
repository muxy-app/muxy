use muxy_client::{ClientError, ClientEvent};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work};

use super::catalog::Cleanup;
use super::{Effect, Epoch, S};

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
                self.disconnect(id, effects);
                self.server_problem(id, error, effects);
                self.schedule_retry(id, reason, effects);
                if id.is_local() {
                    self.resume_folders(effects);
                }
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
            _ => {}
        }
    }

    pub(super) fn receive_event(
        &mut self,
        epoch: Epoch,
        event: &ClientEvent,
        effects: &mut Vec<Effect>,
    ) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        match event {
            ClientEvent::SessionsChanged { revision } => {
                server.sessions_revision = server.sessions_revision.max(*revision);
                self.refresh_sessions(effects);
            }
            ClientEvent::CatalogChanged { revision } => {
                server.catalog.dirty = server.catalog.dirty.max(*revision);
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
