use std::collections::HashSet;

use muxy_app_core::{
    Pane, ServerId,
    activity::{ActivityIndicator, effective_progress, indicator},
};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{
    ActivityKind::Completed,
    ActivitySnapshot, AgentProvider,
    AgentState::{Blocked, Working},
    ProgressState, SessionId, TerminalProgress,
};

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

#[derive(Default)]
pub(super) struct Activity {
    pub(super) snapshot: ActivitySnapshot,
    pub(super) finished: std::collections::HashMap<SessionId, u64>,
    pub revision: u64,
    acknowledging: HashSet<u64>,
    ack_failed: bool,
    pub(super) loaded: bool,
    reading: bool,
    ended_during_read: HashSet<SessionId>,
}

impl Activity {
    pub(super) fn acknowledged(&mut self, ids: &[u64], success: bool) {
        if success {
            self.snapshot.events.retain(|e| !ids.contains(&e.id));
        } else {
            self.ack_failed = true;
        }
        self.acknowledging.retain(|n| !ids.contains(n));
    }
}

impl Server {
    pub(super) fn read_activity(&mut self, id: ServerId, out: &mut Effects) {
        if !self.activity.reading {
            self.activity.reading = true;
            out.push(self.epoch(id).send(Work::ReadActivity));
        }
    }

    pub(super) fn forget_activity(&mut self, session: SessionId) {
        self.agents.remove(&session);
        self.activity.finished.remove(&session);
        let snapshot = &mut self.activity.snapshot;
        snapshot.agents.retain(|a| a.session != session);
        snapshot.events.retain(|e| e.session != session);
        if self.activity.reading {
            self.activity.ended_during_read.insert(session);
        }
    }
}

impl S {
    pub(super) fn activity_received(
        &mut self,
        id: ServerId,
        result: Result<ActivitySnapshot, muxy_client::ClientError>,
        out: &mut Effects,
    ) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        server.activity.reading = false;
        let Ok(mut snapshot) = result else { return };
        let ended = &mut server.activity.ended_during_read;
        snapshot.agents.retain(|a| !ended.contains(&a.session));
        let finished = &mut server.activity.finished;
        for e in snapshot.events.iter().filter(|e| e.kind == Completed) {
            let time = finished.entry(e.session).or_default();
            *time = (*time).max(e.timestamp);
        }
        snapshot
            .events
            .retain(|e| !e.read && !ended.contains(&e.session));
        ended.clear();
        server.agents = snapshot.agents.iter().map(|a| a.session).collect();
        finished.retain(|id, _| server.agents.contains(id));
        for a in &snapshot.agents {
            if matches!(a.state, Working | Blocked) {
                finished.remove(&a.session);
            }
            for pane in self.state.session_panes(id, a.session) {
                if let Some(runtime) = self.pane_runtime.get_mut(&pane) {
                    runtime.completed = false;
                }
            }
        }
        server.activity.ack_failed = false;
        let ids = muxy_app_core::activity::new_notifications(
            server.activity.loaded.then_some(&server.activity.snapshot),
            &snapshot,
            None,
        );
        server.activity.loaded = true;
        server.activity.snapshot = snapshot;
        if server.activity.snapshot.revision < server.activity.revision {
            server.read_activity(id, out);
        }
        self.notify_activity(id, &ids, false, out);
        out.push(super::Effect::RedrawShared);
    }

    pub(super) fn acknowledge_activity(&mut self, pane: muxy_app_core::PaneId, out: &mut Effects) {
        let Some((id, session)) = self.state.pane_session(pane) else {
            return;
        };
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        if !server.ready() || server.activity.ack_failed {
            return;
        }
        let activity = &mut server.activity;
        let events = &activity.snapshot.events;
        let ids: Vec<_> = events
            .iter()
            .filter(|e| e.session == session && activity.acknowledging.insert(e.id))
            .map(|e| e.id)
            .collect();
        if !ids.is_empty() {
            out.push(server.epoch(id).send(Work::AcknowledgeActivity(ids)));
        }
    }

    pub(crate) fn provider(&self, pane: &Pane) -> Option<AgentProvider> {
        let (id, session) = self.state.pane_session(pane.id)?;
        let agents = &self.servers.get(&id)?.activity.snapshot.agents;
        Some(agents.iter().find(|a| a.session == session)?.provider)
    }

    pub(crate) fn badge(&self, panes: &[Pane]) -> Badge {
        let Some(server) = panes
            .first()
            .and_then(|p| self.state.pane_server(p.id))
            .and_then(|id| self.servers.get(&id))
        else {
            return Badge::None;
        };
        let snapshot = &server.activity.snapshot;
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

impl S {
    pub(crate) fn project_badge(&self, id: muxy_app_core::ProjectId, children: bool) -> Badge {
        self.state
            .projects()
            .iter()
            .filter(|p| p.id == id || (children && p.parent_id == Some(id)))
            .flat_map(|p| &p.tabs)
            .map(|tab| self.badge(&tab.panes))
            .max_by_key(|badge| match badge {
                Badge::Waiting => 4,
                Badge::Error(_) => 3,
                Badge::Running(_) | Badge::Paused(_) => 2,
                Badge::Done => 1,
                Badge::None => 0,
            })
            .unwrap_or_default()
    }
}
