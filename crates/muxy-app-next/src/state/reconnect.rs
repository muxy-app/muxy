use muxy_app_core::ServerId;
use muxy_client::{Backoff, RemoteReason};
use muxy_desktop_core::boot::Work;

use super::{Effect, Quitting, S, Server, TimerKey};

#[derive(Default)]
pub(super) struct Retry {
    pub attempts: u32,
    pub held: bool,
    waiting_generation: Option<u64>,
}

impl Server {
    pub(super) fn cancel_retry(&mut self, id: ServerId, effects: &mut Vec<Effect>) {
        if self.retry.waiting_generation.take().is_some() {
            effects.push(Effect::Timer(TimerKey::Retry(id), None));
        }
    }

    fn can_retry(&self) -> bool {
        self.disconnected()
            && self.worker_available
            && !self.retry.held
            && !self.stopping
            && !self.password_needed
    }
}

impl S {
    pub(crate) fn can_disconnect(&self, id: ServerId) -> bool {
        !id.is_local()
            && self.servers.get(&id).is_some_and(|s| {
                !s.stopping && (!s.disconnected() || s.retry.waiting_generation.is_some())
            })
    }

    pub(super) fn cancel_remote(&mut self, id: ServerId) {
        use super::RemoteIntent::{AddProject, HomeTab, NewTab};
        self.pending_remote.take_if(|intent| match intent {
            AddProject(owner) | HomeTab(owner) | NewTab(owner) => *owner == id,
        });
    }

    pub(super) fn connect_failed(
        &mut self,
        id: ServerId,
        error: String,
        reason: Option<RemoteReason>,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(server) = self.servers.get_mut(&id) {
            server.failure = reason;
        }
        if reason == Some(RemoteReason::AuthenticationFailed) {
            if let Some(server) = self.servers.get_mut(&id) {
                server.password_needed = self.settings.server(id).is_some_and(|s| s.password_login);
            }
            effects.push(Effect::ForgetPassword(id));
        }
        self.cancel_remote(id);
        self.disconnect(id, effects);
        let error = match (reason, self.settings.server(id)) {
            (Some(reason @ (RemoteReason::Unpaired | RemoteReason::IdentityChanged)), Some(e)) => {
                muxy_client::ClientError::Remote {
                    reason,
                    destination: e.name.clone(),
                    detail: String::new(),
                }
                .to_string()
            }
            _ => error,
        };
        self.server_problem(id, error, effects);
        self.schedule_retry(id, reason, effects);
        if reason == Some(RemoteReason::Incompatible)
            && let Some(e) = self.settings.server(id).filter(|e| e.paired.is_none())
            && let Some(s) = self.servers.get_mut(&id)
        {
            use muxy_desktop_core::remote_servers as ssh;
            s.error = Some(ssh::incompatible_guidance(&e.name, None));
            effects.push(Effect::Remote(s.epoch(id), ssh::VERSION_COMMAND.into()));
        }
        if id.is_local() {
            self.resume_folders(effects);
        }
    }

    pub(super) fn schedule_retry(
        &mut self,
        id: ServerId,
        reason: Option<RemoteReason>,
        effects: &mut Vec<Effect>,
    ) {
        let server = self.servers.get_mut(&id);
        let Some(server) = server else { return };
        server.cancel_retry(id, effects);
        if id.is_local()
            || self.quitting != Quitting::Idle
            || !server.can_retry()
            || reason.is_some_and(|r| !r.recoverable())
        {
            return;
        }
        let retry = &mut server.retry;
        let delay = Backoff::Background.delay(retry.attempts);
        retry.attempts = retry.attempts.saturating_add(1);
        retry.waiting_generation = Some(server.generation);
        effects.push(Effect::Timer(TimerKey::Retry(id), Some(delay)));
    }

    pub(super) fn retry_now(&mut self, id: ServerId, effects: &mut Vec<Effect>) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let current = server.retry.waiting_generation == Some(server.generation);
        server.cancel_retry(id, effects);
        if current && server.can_retry() {
            let work = self.background_connection(id).unwrap_or(Work::Connect);
            self.connect(id, work, effects);
        }
    }

    pub(super) fn reconnect_waiting(&mut self, effects: &mut Vec<Effect>) {
        let waiting: Vec<_> = self
            .servers
            .iter()
            .filter(|(_, s)| s.retry.waiting_generation.is_some())
            .map(|(&id, _)| id)
            .collect();
        for server in waiting {
            self.retry_now(server, effects);
        }
    }
}
