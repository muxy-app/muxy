use super::{
    Effect, Effects, Epoch, Msg, Quitting, S, Then, TimerKey, Win,
    activity::Badge,
    messages::ProjectCmd,
    tabs::{OpenTerminal, TabCmd},
};
use Action::{Float, Pin, Sessions};
use muxy_app_core::{
    PaneId, Project, ProjectId, ProjectStatus,
    agent_sessions::{Catalog, Listing, PROVIDERS, Roots, Session, supported},
    settings::{
        AgentSessionsPosition::{self as Position, Bottom},
        AgentsPanelDock::{Left, Right},
        AgentsPanelGrouping, Appearance,
    },
};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{AgentProvider, AgentState, AgentTab};
use muxy_ui_next::{MenuState, PickerFilter, PickerRow, PickerState, PickerTab, tr};
use std::{path::PathBuf, time::Duration};

#[derive(Default)]
pub(crate) struct Agents {
    pub focused: bool,
    pub popup: bool,
    pub front_saved: bool,
    pub drag: Option<Box<Appearance>>,
    pub saved: Saved,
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
    Save,
    Sessions,
    Position,
    Pin,
    Float,
    Refresh,
    Resume,
    Providers(String),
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

    pub(crate) fn group_worktrees(&self) -> bool {
        self.settings.appearance.agents_panel_grouping == AgentsPanelGrouping::Worktrees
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
                        let custom = tab.custom_title.as_deref();
                        let name = Some(tab.title(Some(pane.id)));
                        let title = title([custom, a.title.as_deref(), name], a.provider);
                        let badge = self.badge(std::slice::from_ref(pane));
                        hosts.insert(id, rows.len());
                        rows.push(Entry {
                            key: format!("agent-{server}-{}", id.get()),
                            project,
                            pane: pane.id,
                            provider: a.provider,
                            title,
                            hidden: None,
                            background: false,
                            badge,
                            finished: activity.finished.get(&id).copied(),
                            counts: counts(a.state, badge == Badge::Done),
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
                    let badge = match t.state {
                        AgentState::Working => Badge::Running(None),
                        AgentState::Blocked => Badge::Waiting,
                        _ => Badge::None,
                    };
                    rows.push(Entry {
                        key,
                        project,
                        pane: rows[group].pane,
                        provider: t.provider,
                        title: title([Some(t.title.as_str())], t.provider),
                        hidden: Some(t),
                        background: !switching,
                        badge,
                        finished: None,
                        counts: counts(t.state, false),
                        order,
                    });
                }
                if self.group_worktrees() {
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
        if self.group_worktrees() {
            return rows
                .iter()
                .position(|r| Some(r.project.id) == self.state.current_project_id());
        }
        let pane = self.active(Win::Main)?;
        let session = self.state.pane_session(pane)?;
        let tab = self.state.pane_tab(pane);
        let current =
            |r: &Entry<'_>| !r.background && self.state.pane_session(r.pane) == Some(session);
        rows.iter().position(current).or_else(|| {
            rows.iter()
                .position(|r| !r.background && self.state.pane_tab(r.pane) == tab)
        })
    }

    fn open_agent(&mut self, key: String, out: &mut Effects) {
        self.agents.switching = None;
        let Some(row) = self.agent_rows().into_iter().find(|r| r.key == key) else {
            return;
        };
        let project = row.project.id;
        if self.group_worktrees() {
            out.push(Msg::Project(Win::Main, ProjectCmd::Select(project)).dispatch());
            return;
        }
        let pane = row.pane;
        if let Some(t) = row.hidden {
            if t.switch.is_none() {
                if let Some(command) = t.resume.clone() {
                    launch(project, command, Some(t.title.clone()), out);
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
        let Some((epoch, host, key, true)) = &self.agents.switching else {
            return;
        };
        if *host != pane
            || self.active(self.foreground) != Some(pane)
            || self.quitting != Quitting::Idle
        {
            return;
        }
        let live = self
            .pane_runtime
            .get(&pane)
            .and_then(super::PaneRuntime::live);
        let Some((owner, channel)) = live else { return };
        let matching = |r: &Entry<'_>| r.key == *key && r.pane == pane;
        if owner == *epoch
            && let Some(row) = self.agent_rows().into_iter().find(matching)
            && let Some(input) = row.hidden.and_then(|t| t.switch.clone())
        {
            out.push(owner.send(Work::Input(channel, input)));
        }
        if let Some(switch) = &mut self.agents.switching {
            switch.3 = false;
        }
    }

    pub(super) fn agent(&mut self, action: Action, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let a = &mut self.settings.appearance;

        let old = Box::new(a.clone());
        let popup = self.agents.popup;
        let saved = matches!(action, Sessions | Pin | Action::Position | Float);
        match action {
            Sessions => a.agent_sessions_visible = !a.agent_sessions_visible,
            Action::Position => {
                a.agent_sessions_position = match a.agent_sessions_position {
                    Bottom => Position::Right,
                    Position::Right => Bottom,
                };
            }
            Pin => a.agent_sessions_pinned = !a.agent_sessions_pinned,
            Float => a.agent_sessions_detached = !a.agent_sessions_detached,
            Action::Save => return out.extend(self.agents.drag.take().map(Effect::Appearance)),
            Action::Refresh => return self.refresh_agents(out),
            Action::Resume => return self.resume_agent(out),
            Action::Providers(id) => return self.providers(&id, out),
            Action::Open(key) => {
                self.agents.popup = false;
                if let Some(pane) = self.active(Win::Main) {
                    out.push(Effect::Focus(Win::Main, pane));
                }
                return self.open_agent(key, out);
            }
            Action::Dismiss => {}
            Action::Toggle => a.agents_panel_visible = !(self.agents.focused || popup),
            Action::Hide => a.agents_panel_visible = false,
            Action::Move => {
                a.agents_panel_dock = match a.agents_panel_dock {
                    Left => Right,
                    Right => Left,
                };
                a.agents_panel_detached = false;
            }
            Action::Detach => a.agents_panel_detached = !a.agents_panel_detached,
        }
        self.agents.front_saved = saved;
        let right = a.agents_panel_visible && !a.agents_panel_detached && !left(a);
        if right && a.agent_sessions_visible && !a.agent_sessions_detached {
            a.agents_panel_visible = !saved;
            a.agent_sessions_visible = saved;
        }
        let displace = right || a.agent_sessions_visible && !a.agent_sessions_detached;
        let show = !saved && a.agents_panel_visible && !matches!(action, Action::Dismiss);
        let dock = left(a);
        self.agents.popup = show && dock && !a.sidebar_expanded && matches!(action, Action::Toggle);
        let focus = show && (!dock || a.sidebar_expanded || self.agents.popup);
        let peek = dock && a.sidebar_auto_hide;
        if *a != *old {
            out.push(Effect::Appearance(old));
            self.agent_clock(out);
        }
        if displace {
            self.displace_composer(out);
            self.displace_extension();
        }
        self.sync_agents(out);
        if saved && self.settings.appearance.agent_sessions_visible {
            out.push(Effect::FocusField(SEARCH.into()));
        } else if focus {
            if peek {
                self.set_peek(super::sidebar_peek::Peek::Pinned, out);
            }
            let rows = self.agent_rows();
            let key = rows
                .get(self.current_agent(&rows).unwrap_or_default())
                .map_or_else(|| "agents-panel-rows".into(), |r| r.key.clone());
            out.push(Effect::FocusRow(key));
        } else if let Some(pane) = self.active(Win::Main) {
            out.push(Effect::Focus(Win::Main, pane));
        }
        out.push(Effect::RedrawShared);
    }
}

fn title<const N: usize>(titles: [Option<&str>; N], provider: AgentProvider) -> &str {
    let mut titles = titles.into_iter().flatten().map(str::trim);
    titles.find(|s| !s.is_empty()).unwrap_or(provider.name())
}
fn launch(project: ProjectId, command: String, title: Option<String>, out: &mut Effects) {
    let open = OpenTerminal {
        project,
        title,
        command: Some(command),
        directory: None,
    };
    out.push(Msg::Tab(Win::Main, TabCmd::Open(open)).dispatch());
}
fn counts(state: AgentState, done: bool) -> [usize; 4] {
    match state {
        AgentState::Blocked => [1, 0, 0, 0],
        AgentState::Working => [0, 1, 0, 0],
        _ if done => [0, 0, 1, 0],
        _ => [0, 0, 0, 1],
    }
}

pub(crate) const SEARCH: &str = "agent-session-query";
type Scope = (ProjectId, PathBuf);
pub(crate) type Scan = (Scope, Catalog, Listing);

#[derive(Default)]
pub(crate) struct Saved {
    pub picker: PickerState,
    pub menu: MenuState,
    pub listing: Listing,
    pub(crate) scope: Option<Scope>,
    pub scanning: bool,
    pub(super) roots: Option<Roots>,
    catalog: Catalog,
}

fn session_key(s: &Session) -> String {
    format!("{}:{}", s.provider.name(), s.id)
}

impl S {
    fn scope(&self) -> Option<Scope> {
        let p = self.state.current_project()?;
        (self.settings.appearance.agent_sessions_visible
            && p.server_id.is_local()
            && p.status() == ProjectStatus::Available)
            .then(|| (p.id, p.directory.clone()))
    }
    pub(super) fn sync_agents(&mut self, out: &mut Effects) {
        let scope = self.scope();
        let h = &mut self.agents.saved;
        if scope == h.scope {
            return;
        }
        h.scope = scope;
        h.menu.close();
        h.listing = Listing::default();
        h.picker.set_rows(vec![]);
        self.refresh_agents(out);
    }

    fn refresh_agents(&mut self, out: &mut Effects) {
        let h = &mut self.agents.saved;
        if !h.scanning
            && let (Some(scope), Some(roots)) = (h.scope.clone(), h.roots.clone())
        {
            h.scanning = true;
            let mut catalog = std::mem::take(&mut h.catalog);
            out.push(Effect::Background(Box::new(move || {
                let result = catalog.scan(&roots, &scope.1);
                Msg::History(Box::new((scope, catalog, result)))
            })));
        }
    }

    pub(super) fn publish_history(&mut self, (scope, catalog, listing): Scan, out: &mut Effects) {
        let more = listing.pending || Some(&scope) != self.scope().as_ref();
        let h = &mut self.agents.saved;
        h.scanning = false;
        h.catalog = catalog;
        if Some(&scope) == h.scope.as_ref() {
            h.listing = listing;
            self.agent_session_rows();
            out.push(Effect::RedrawShared);
        }
        if more {
            self.refresh_agents(out);
        }
    }

    fn agent_session_rows(&mut self) {
        let h = &mut self.agents.saved;
        let mut rows = Vec::new();
        let mut section = None;
        let providers = &self.settings.appearance.agent_sessions_providers;
        for s in &h.listing.sessions {
            if !providers.contains(&s.provider) {
                continue;
            }
            let age = s.modified.elapsed().unwrap_or_default().as_secs();
            let name = match age {
                0..86400 => tr!("Last 24 hours"),
                86400..604_800 => tr!("Previous 7 days"),
                _ => tr!("Older sessions"),
            };
            if section.as_ref() != Some(&name) {
                let mut title = PickerRow::new(name.as_ref(), name.to_uppercase());
                title.heading = true;
                rows.push(title);
                section = Some(name);
            }
            let key = session_key(s);
            let empty = tr!("Untitled session");
            let title = if s.title == s.id {
                &empty
            } else {
                s.title.as_str()
            };
            let mut row = PickerRow::new(&key, title);
            row.keywords = key;
            row.icon = Some(crate::view::provider(s.provider));
            row.detail = Some(format!("{} · {}", s.provider.name(), crate::view::age(age)));
            rows.push(row);
        }
        h.picker.set_rows(rows);
    }

    fn providers(&mut self, id: &str, out: &mut Effects) {
        let a = &mut self.settings.appearance;
        let old = Box::new(a.clone());
        let p = &mut a.agent_sessions_providers;
        if id == "clear" {
            p.clear();
        } else if id == "all" {
            *p = PROVIDERS.into_iter().filter(|v| supported(*v)).collect();
        } else if let Some(v) = PROVIDERS
            .into_iter()
            .find(|v| supported(*v) && v.name() == id)
        {
            if p.contains(&v) {
                p.retain(|n| *n != v);
            } else {
                p.push(v);
            }
        }
        self.agent_session_rows();
        out.extend([Effect::Appearance(old), Effect::RedrawShared]);
    }

    fn resume_agent(&mut self, out: &mut Effects) {
        let h = &self.agents.saved;
        if self.close_request.is_some()
            || self.windows[&Win::Main].modal()
            || h.menu.is_open()
            || self.scope() != h.scope
        {
            return;
        }
        if let Some((project, _)) = &h.scope
            && let Some(row) = h.picker.active()
            && let Some(s) = h.listing.sessions.iter().find(|s| session_key(s) == row.id)
            && let Some(command) = s.resume_command()
        {
            if !s.path.is_file() {
                return self.fail(
                    tr!("This session is no longer available. Refresh the session list."),
                    out,
                );
            }
            launch(*project, command, None, out);
        }
    }
}

impl Agents {
    pub(super) fn new() -> Self {
        let mut agents = Self::default();
        let h = &mut agents.saved;
        h.picker = PickerState::new(PickerFilter::Words, vec![]);
        h.picker.tab = PickerTab::Complete;
        h.menu.return_to = Some(SEARCH);
        h.roots = (!cfg!(test)).then(Roots::from_environment).flatten();
        agents
    }
}
