use muxy_app_core::{
    Pane, ServerId,
    activity::{ActivityIndicator, effective_progress, indicator},
};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ActivitySnapshot, AgentProvider, ProgressState, SessionId, TerminalProgress};

use super::{Effects, S, Server};

#[derive(Default, Debug, Eq, PartialEq, Copy, Clone, Hash)]
pub(crate) enum Badge {
    #[default]
    None,
    Waiting,
    Done,
    Running(Option<u8>),
    Paused(u8),
    Error(u8),
}

impl From<TerminalProgress> for Badge {
    fn from(progress: TerminalProgress) -> Self {
        let n = progress.percent.unwrap_or(100);
        match progress.state {
            ProgressState::Error => Self::Error(n),
            ProgressState::Paused => Self::Paused(n),
            ProgressState::Indeterminate => Self::Running(None),
            _ => Self::Running(Some(n)),
        }
    }
}

impl Server {
    pub(super) fn read_activity(&mut self, id: ServerId, out: &mut Effects) {
        if !self.reading_activity {
            self.reading_activity = true;
            out.push(self.epoch(id).send(Work::ReadActivity));
        }
    }

    pub(super) fn forget_activity(&mut self, session: SessionId) {
        self.agents.remove(&session);
        self.activity.agents.retain(|a| a.session != session);
        self.activity.events.retain(|e| e.session != session);
        if self.reading_activity {
            self.ended_during_read.insert(session);
        }
    }
}

impl S {
    pub(super) fn activity_received(
        &mut self,
        id: ServerId,
        mut snapshot: ActivitySnapshot,
        out: &mut Effects,
    ) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        snapshot
            .agents
            .retain(|a| !server.ended_during_read.contains(&a.session));
        snapshot
            .events
            .retain(|e| !e.read && !server.ended_during_read.contains(&e.session));
        server.ended_during_read.clear();
        server.agents = snapshot.agents.iter().map(|a| a.session).collect();
        for session in &server.agents {
            for pane in self.state.session_panes(id, *session) {
                if let Some(runtime) = self.pane_runtime.get_mut(&pane) {
                    runtime.completed = false;
                }
            }
        }
        server.activity_ack_failed = false;
        server.activity = snapshot;
        if server.activity.revision < server.activity_revision {
            server.read_activity(id, out);
        }
    }

    pub(super) fn acknowledge_activity(&mut self, pane: muxy_app_core::PaneId, out: &mut Effects) {
        let Some((id, session)) = self.state.pane_session(pane) else {
            return;
        };
        let Some(server) = self
            .servers
            .get_mut(&id)
            .filter(|s| s.ready() && !s.activity_ack_failed)
        else {
            return;
        };
        let ids: Vec<_> = server
            .activity
            .events
            .iter()
            .filter(|e| e.session == session && server.acknowledging.insert(e.id))
            .map(|e| e.id)
            .collect();
        if !ids.is_empty() {
            out.push(server.epoch(id).send(Work::AcknowledgeActivity(ids)));
        }
    }

    pub(crate) fn provider(&self, pane: &Pane) -> Option<AgentProvider> {
        let (id, session) = self.state.pane_session(pane.id)?;
        self.servers
            .get(&id)?
            .activity
            .agents
            .iter()
            .find(|a| a.session == session)
            .map(|a| a.provider)
    }

    pub(crate) fn badge(&self, panes: &[Pane]) -> Badge {
        let Some(server) = panes
            .first()
            .and_then(|p| self.state.pane_server(p.id))
            .and_then(|id| self.servers.get(&id))
        else {
            return Badge::None;
        };
        let snapshot = &server.activity;
        let activity = indicator(snapshot, |s| panes.iter().any(|p| p.session() == Some(s)));
        if activity == ActivityIndicator::Blocked {
            return Badge::Waiting;
        }
        for session in panes.iter().filter_map(Pane::session) {
            let agent = snapshot.agents.iter().find(|a| a.session == session);
            if let Some(progress) = effective_progress(
                agent.map(|a| a.state),
                server.progress.get(&session).and_then(|p| p.progress),
            ) {
                return progress.into();
            }
        }
        if activity == ActivityIndicator::Completed
            || panes
                .iter()
                .any(|p| self.pane_runtime.get(&p.id).is_some_and(|p| p.completed))
        {
            Badge::Done
        } else {
            Badge::None
        }
    }
}
