use std::path::PathBuf;

use muxy_app_core::{
    AppError, Axis, Direction, PaneId, ProjectId, ServerId, TabCloseScope, TabId, TabSide,
    settings::NewPaneDirectory,
};
use muxy_desktop_core::boot::Work;

use super::{Effect, Msg, Quitting, RemoteIntent, S, Then, Win};
use TabCmd::{
    Beside, Close, CloseAround, Cycle, DropPane, DropTab, Equalize, Focus, Home, In, Move,
    Neighbor, New, Open, Pin, Resize, Select, Split, Title, Zoom,
};

pub(crate) struct OpenTerminal {
    pub project: ProjectId,
    pub directory: Option<PathBuf>,
    pub title: Option<String>,
    pub command: Option<String>,
}

#[allow(
    dead_code,
    reason = "Workspace actions and drags dispatch tab commands"
)]
pub(crate) enum TabCmd {
    New,
    In(ProjectId),
    Home(ServerId, Option<PathBuf>),
    Beside(TabId, TabSide),
    Open(OpenTerminal),
    Select(TabId),
    Cycle(bool),
    Move(TabId, TabId),
    Pin(TabId),
    Title(TabId, Option<String>),
    Close(TabId),
    CloseAround(TabId, TabCloseScope),
    Split(PaneId, Direction),
    Focus(PaneId),
    Neighbor(Direction),
    Zoom(PaneId),
    Equalize(PaneId),
    Resize(Direction),
    DropTab(TabId, TabDrop, Option<TabId>),
    DropPane(PaneId, PaneId, Option<(Direction, usize)>),
}

#[allow(dead_code, reason = "Tab strip drop destinations")]
pub(crate) enum TabDrop {
    Split(TabId, Direction),
    Into(TabId, Option<TabId>),
}

impl S {
    pub(super) fn tab_command(&mut self, win: Win, cmd: TabCmd, effects: &mut Vec<Effect>) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let active = self.active(win);
        let source = active
            .and_then(|id| self.state.pane_project(id))
            .map(|p| p.id);
        let inherit = |id| {
            (self.settings.panes.new_pane_directory == NewPaneDirectory::Current)
                .then(|| self.directory(id))
                .flatten()
        };
        let terminal = |project| OpenTerminal {
            project,
            title: None,
            command: None,
            directory: active.filter(|_| source == Some(project)).and_then(inherit),
        };
        let dispatch = |cmd| Effect::Dispatch(Box::new(Msg::Tab(win, cmd)));
        match cmd {
            New => {
                if let Some(id) = source.or(self.state.current_project_id()) {
                    effects.push(dispatch(In(id)));
                } else if win == Win::Main {
                    effects.push(dispatch(Home(ServerId::local(), None)));
                }
            }
            Home(id, None) if !id.is_local() && self.state.server_home_directory(id).is_none() => {
                if self.settings.server(id).is_some() {
                    self.pending_remote = Some(RemoteIntent::HomeTab(id));
                    self.connect(id, Work::Connect, effects);
                }
            }
            Home(id, path) => {
                if !id.is_local() {
                    self.pending_remote = None;
                }
                self.transact(
                    Then::Project(Some(id)),
                    |s| {
                        s.open_home_tab(id)?;
                        if let Some(dir) = path
                            && let Some(pane) = s.window().active_pane
                        {
                            s.prepare_creation(pane, &dir);
                        }
                        Ok(())
                    },
                    effects,
                );
            }
            In(id) => self.open(terminal(id), None, effects),
            Beside(t, side) => {
                if let Some(p) = self.tab_project(t) {
                    self.open(terminal(p.id), Some((t, side)), effects);
                }
            }
            Open(t) => self.open(t, None, effects),
            Close(t) => self.begin_close(win, vec![t], None, None, effects),
            CloseAround(t, scope) => {
                if let Some(p) = self.tab_project(t) {
                    self.begin_close(win, p.closable_tabs(t, scope), None, None, effects);
                }
            }
            Split(..) | DropPane(..) | DropTab(..) if self.close_request.is_some() => {}
            Split(pane, edge) => {
                let Some(p) = self.state.pane_project(pane) else {
                    return;
                };
                let directory = inherit(pane).unwrap_or_else(|| p.directory.clone());
                let proxy = self.state.pane(pane).filter(|p| p.proxy).map(|_| true);
                let mut size = self.size(pane);
                let n = match edge.axis() {
                    Axis::Horizontal => &mut size.cols,
                    Axis::Vertical => &mut size.rows,
                };
                *n = (*n / 2).max(1);
                let mut next = Box::new(self.state.clone());
                match next.split_pane(pane, edge) {
                    Ok(new) => {
                        next.plan_creation(new, Some(&directory), proxy);
                        effects.push(Effect::Save(next, Then::Start(new, size)));
                    }
                    Err(e) => self.fail(e.to_string(), effects),
                }
            }
            _ => self.navigate(win, cmd, effects),
        }
    }

    fn open(
        &mut self,
        t: OpenTerminal,
        beside: Option<(TabId, TabSide)>,
        effects: &mut Vec<Effect>,
    ) {
        let project = t.project;
        let then = Then::Project(self.state.project_server(project));
        self.transact(
            then,
            |s| {
                let tab = match beside {
                    Some((t, side)) => s.open_terminal_tab_adjacent(project, t, side)?,
                    None => s.open_terminal_tab(project)?,
                };
                let pane = s
                    .window()
                    .active_pane
                    .ok_or_else(|| AppError::InvalidState("terminal has no pane".into()))?;
                s.plan_creation(pane, t.directory.as_deref(), None);
                if t.title.is_some() {
                    s.set_tab_title(tab, t.title)?;
                }
                if let Some(c) = t.command {
                    s.set_startup_command(pane, &c)?;
                }
                s.reveal_current_project();
                Ok(())
            },
            effects,
        );
    }

    fn navigate(&mut self, win: Win, cmd: TabCmd, effects: &mut Vec<Effect>) {
        let pane = self.active(win);
        let tab = pane.and_then(|p| self.state.pane_tab(p));
        let project = self.state.current_project();
        let select = |t| Effect::Dispatch(Box::new(Msg::Tab(win, Select(t))));
        match cmd {
            Select(t) => {
                let Some(p) = self.tab_project(t) else { return };
                if p.tabs.iter().any(|tab| tab.id == t && tab.detached()) || tab == Some(t) {
                    return;
                }
                let (id, server) = (p.id, p.server_id);
                self.transact(
                    Then::Project((!server.is_local()).then_some(server)),
                    |s| s.select_tab(id, t),
                    effects,
                );
            }
            Cycle(forward) if win == Win::Main => {
                if let (Some(p), Some(t)) = (project, tab) {
                    let tabs = p.group_tabs(t);
                    if let Some(i) = tabs.iter().position(|v| *v == t) {
                        let step = if forward { 1 } else { tabs.len() - 1 };
                        effects.push(select(tabs[(i + step) % tabs.len()]));
                    }
                }
            }
            Neighbor(edge) => {
                if let Some(id) = pane.and_then(|p| self.state.neighbor(p, edge)) {
                    self.transact(Then::Changed, |s| s.focus_pane(id), effects);
                } else if let Some(groups) = project.and_then(muxy_app_core::Project::groups)
                    && let Some(g) = tab.and_then(|t| groups.group_of(t))
                    && let Some(next) = groups
                        .layout()
                        .neighbor(g.id(), edge)
                        .and_then(|id| groups.group(id))
                {
                    effects.push(select(next.selected()));
                }
            }
            Focus(id) if !self.visible_panes().contains(&id) || pane == Some(id) => {}
            Move(from, to) => {
                let Some(p) = project else { return };
                let index = |t| p.tabs.iter().position(|a| a.id == t);
                if let (Some(a), Some(b)) = (index(from), index(to)) {
                    let id = p.id;
                    self.transact(Then::Changed, |s| s.move_tab(id, a, b), effects);
                }
            }
            _ => self.transact(
                Then::Changed,
                |s| match cmd {
                    Focus(id) => s.focus_pane(id),
                    Zoom(id) => s.toggle_zoom(id),
                    Equalize(id) => s.equalize_splits(id),
                    Pin(t) => s.toggle_tab_pin(t),
                    Title(t, title) => s.set_tab_title(t, title),
                    Resize(edge) if let Some(p) = pane => s.resize_pane(p, edge, 0.05).map(drop),
                    DropPane(id, target, None) => s.move_pane(id, target, None),
                    DropPane(id, target, Some((edge, level))) => {
                        s.dock_pane(id, target, edge, level)
                    }
                    DropTab(t, drop, previous) => {
                        match drop {
                            TabDrop::Split(beside, edge) => s.split_tab(t, beside, edge)?,
                            TabDrop::Into(group, before) => {
                                s.move_tab_to_group(t, group, before)?;
                            }
                        }
                        if let Some(previous) = previous
                            && let Some(p) = s.current_project()
                            && !p.group_tabs(t).contains(&previous)
                        {
                            let id = p.id;
                            s.select_tab(id, previous)?;
                            s.select_tab(id, t)?;
                        }
                        Ok(())
                    }
                    _ => Ok(()),
                },
                effects,
            ),
        }
    }
}
