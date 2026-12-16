use super::{
    Effect, Effects, Epoch, Msg, Quitting, S, Then, TimerKey, Win,
    activity::Badge,
    messages::ProjectCmd,
    tabs::{OpenTerminal, TabCmd},
};
use muxy_app_core::{
    PaneId, Project,
    settings::{AgentsPanelDock::*, AgentsPanelGrouping, Appearance},
};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ActivityKind, AgentProvider, AgentState, AgentTab};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Agents {
    pub focused: bool,
    pub popup: bool,
    pub(super) switching: Option<(Epoch, PaneId, String, bool)>,
}

#[derive(Clone)]
pub(crate) enum Action {
    Open(String),
    Dismiss,
    Hide,
    Move,
    Detach,
    Toggle,
}

pub(crate) struct Entry<'a> {
    pub key: String,
    pub project: &'a Project,
    pub pane: PaneId,
    pub provider: AgentProvider,
    pub title: &'a str,
    pub hidden: Option<&'a AgentTab>,
    pub background: bool,
    pub badge: Badge,
    pub finished: Option<u64>,
    pub counts: [usize; 4],
    order: (usize, u16),
}

impl Entry<'_> {
    pub(crate) fn status(&self) -> usize {
        self.counts.iter().position(|&n| n > 0).unwrap_or(3)
    }
}

pub(crate) fn left(a: &Appearance) -> bool {
    !a.agents_panel_detached && a.agents_panel_dock == Left
}

impl S {
    pub(super) fn agent_clock(&self, out: &mut Effects) {
        let a = &self.settings.appearance;
        if a.agents_panel_visible && a.agents_panel_idle_time {
            out.extend([
                Effect::RedrawShared,
                Effect::Timer(TimerKey::AgentClock, Some(Duration::from_secs(60))),
            ]);
        }
    }

    pub(crate) fn agent_rows(&self) -> Vec<Entry<'_>> {
        let mut rows = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for server in self.known_servers() {
            let Some(activity) = self.servers.get(&server).map(|s| &s.activity) else {
                continue;
            };
            let snapshot = &activity.snapshot;
            if snapshot.agents.is_empty() {
                continue;
            }
            let projects = self.agent_projects(server);
            for project in projects
                .into_iter()
                .flat_map(|p| std::iter::once(p).chain(self.children_of(p.id)))
            {
                let start = rows.len();
                let mut hosts = std::collections::HashMap::new();
                for tab in &project.tabs {
                    for pane in &tab.panes {
                        let Some(id) = pane.session() else { continue };
                        let Some(a) = snapshot.agents.iter().find(|a| a.session == id) else {
                            continue;
                        };
                        if !seen.insert((server, id)) {
                            continue;
                        }
                        let title = [
                            tab.custom_title.as_deref(),
                            a.title.as_deref(),
                            Some(tab.title(Some(pane.id))),
                        ]
                        .into_iter()
                        .flatten()
                        .map(str::trim)
                        .find(|t| !t.is_empty())
                        .unwrap_or(a.provider.name());
                        let done = snapshot
                            .events
                            .iter()
                            .any(|e| e.session == id && e.kind == ActivityKind::Completed);
                        hosts.insert(id, rows.len());
                        rows.push(Entry {
                            key: format!("agent-{server}-{}", id.get()),
                            project,
                            pane: pane.id,
                            provider: a.provider,
                            title,
                            hidden: None,
                            background: false,
                            badge: self.badge(std::slice::from_ref(pane)),
                            finished: activity.finished.get(&id).copied(),
                            counts: counts(a.state, done),
                            order: (rows.len(), 0),
                        });
                    }
                }
                if hosts.is_empty() {
                    continue;
                }
                for t in &snapshot.tabs {
                    let Some(&group) = t.hosts.iter().find_map(|s| hosts.get(s)) else {
                        continue;
                    };
                    let order = (group, t.index.unwrap_or(u16::MAX));
                    if let Some(&index) = t.shown_by.and_then(|id| hosts.get(&id)) {
                        rows[index].order = order;
                        continue;
                    }
                    let key = format!("agent-{server}-{}-{:?}-{}", t.project, t.provider, t.id);
                    let switching = self
                        .agents
                        .switching
                        .as_ref()
                        .is_some_and(|(_, p, k, _)| *p == rows[group].pane && *k == key);
                    rows[group].background |= switching;
                    let busy = t.state == AgentState::Working;
                    rows.push(Entry {
                        key,
                        project,
                        pane: rows[group].pane,
                        provider: t.provider,
                        title: if t.title.trim().is_empty() {
                            t.provider.name()
                        } else {
                            t.title.trim()
                        },
                        hidden: Some(t),
                        background: !switching,
                        badge: if busy {
                            Badge::Running(None)
                        } else {
                            Badge::None
                        },
                        finished: None,
                        counts: counts(t.state, false),
                        order,
                    });
                }
                if self.settings.appearance.agents_panel_grouping == AgentsPanelGrouping::Worktrees
                {
                    let total =
                        std::array::from_fn(|i| rows[start..].iter().map(|r| r.counts[i]).sum());
                    rows.truncate(start + 1);
                    rows[start].key = format!("agent-{}", project.id);
                    rows[start].counts = total;
                } else {
                    rows[start..].sort_by_key(|r| (r.status().min(2), r.order));
                }
            }
        }
        rows
    }

    pub(crate) fn current_agent(&self, rows: &[Entry<'_>]) -> Option<usize> {
        if self.settings.appearance.agents_panel_grouping == AgentsPanelGrouping::Worktrees {
            return rows
                .iter()
                .position(|r| Some(r.project.id) == self.state.current_project_id());
        }
        let pane = self.active(Win::Main)?;
        let session = self.state.pane_session(pane)?;
        rows.iter()
            .position(|r| !r.background && self.state.pane_session(r.pane) == Some(session))
            .or_else(|| {
                rows.iter().position(|r| {
                    !r.background && self.state.pane_tab(r.pane) == self.state.pane_tab(pane)
                })
            })
    }

    fn open_agent(&mut self, key: String, out: &mut Effects) {
        self.agents.switching = None;
        let Some(row) = self.agent_rows().into_iter().find(|r| r.key == key) else {
            return;
        };
        let project = row.project.id;
        if self.settings.appearance.agents_panel_grouping == AgentsPanelGrouping::Worktrees {
            out.push(Msg::Project(Win::Main, ProjectCmd::Select(project)).dispatch());
            return;
        }
        let pane = row.pane;
        if let Some(t) = row.hidden {
            if t.switch.is_none() {
                if let Some(command) = t.resume.clone() {
                    let new = OpenTerminal {
                        project,
                        title: Some(t.title.clone()),
                        command: Some(command),
                        directory: None,
                    };
                    out.push(Msg::Tab(Win::Main, TabCmd::Open(new)).dispatch());
                }
                return;
            }
            let id = row.project.server_id;
            self.agents.switching = Some((self.servers[&id].epoch(id), pane, key, true));
            out.push(Effect::Timer(
                TimerKey::AgentSwitch,
                Some(Duration::from_secs(3)),
            ));
        }
        super::transact(out, Then::Enter(pane), move |s| {
            super::floating::reveal(s, pane)
        });
    }

    pub(super) fn send_switch(&mut self, pane: PaneId, out: &mut Effects) {
        let Some((epoch, p, key, true)) = &self.agents.switching else {
            return;
        };
        if *p != pane
            || self.quitting != Quitting::Idle
            || self.active(self.foreground) != Some(pane)
        {
            return;
        }
        let Some((owner, channel)) = self
            .pane_runtime
            .get(&pane)
            .and_then(super::PaneRuntime::live)
        else {
            return;
        };
        if owner == *epoch
            && let Some(input) = self
                .agent_rows()
                .iter()
                .find(|r| r.key == *key && r.pane == pane)
                .and_then(|r| r.hidden?.switch.clone())
        {
            out.push(owner.send(Work::Input(channel, input)));
        }
        if let Some(switch) = &mut self.agents.switching {
            switch.3 = false
        }
    }

    pub(super) fn agent(&mut self, action: Action, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let a = &mut self.settings.appearance;
        let old = Box::new(a.clone());
        let popup = std::mem::take(&mut self.agents.popup);
        match action {
            Action::Open(key) => {
                if let Some(pane) = self.active(Win::Main) {
                    out.push(Effect::Focus(Win::Main, pane));
                }
                return self.open_agent(key, out);
            }
            Action::Dismiss => {}
            Action::Toggle if self.agents.focused || popup => a.agents_panel_visible = false,
            Action::Toggle => a.agents_panel_visible = true,
            Action::Hide => a.agents_panel_visible = false,
            Action::Move => {
                a.agents_panel_dock = if a.agents_panel_dock == Left {
                    Right
                } else {
                    Left
                };
                a.agents_panel_detached = false;
            }
            Action::Detach => a.agents_panel_detached = !a.agents_panel_detached,
        }
        let show = a.agents_panel_visible && !matches!(action, Action::Dismiss);
        let dock = left(a);
        self.agents.popup = show && dock && !a.sidebar_expanded && matches!(action, Action::Toggle);
        let focus = show && (!dock || a.sidebar_expanded || self.agents.popup);
        let peek = dock && a.sidebar_auto_hide;
        if *a != *old {
            out.push(Effect::Appearance(old));
            self.agent_clock(out);
        }
        if focus {
            if peek {
                self.set_peek(super::sidebar_peek::Peek::Pinned, out)
            }
            let rows = self.agent_rows();
            let key = rows
                .get(self.current_agent(&rows).unwrap_or_default())
                .map_or_else(|| "agents-panel-rows".into(), |r| r.key.clone());
            out.push(Effect::FocusRow(key));
        } else if let Some(pane) = self.active(Win::Main) {
            out.push(Effect::Focus(Win::Main, pane))
        }
        out.push(Effect::RedrawShared);
    }
}

fn counts(state: AgentState, done: bool) -> [usize; 4] {
    match state {
        AgentState::Blocked => [1, 0, 0, 0],
        AgentState::Working => [0, 1, 0, 0],
        _ if done => [0, 0, 1, 0],
        _ => [0, 0, 0, 1],
    }
}
