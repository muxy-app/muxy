use std::path::PathBuf;

use super::messages::ServerCmd;
use muxy_app_core::{
    AppError, AppState, Axis, Branch, Direction, PaneId, ProjectId, ServerId, TabCloseScope, TabId,
    TabSide, settings::NewPaneDirectory,
};

use super::{Effect, Effects, Msg, Quitting, RemoteIntent, S, Then, Win, active::tab_project};
use TabCmd::{
    Beside, Close, CloseAround, Cycle, Drop, DropTab, Equalize, Focus, Home, In, Move, Neighbor,
    New, Open, Pin, Resize, Select, Split, Title, Zoom,
};

#[derive(Clone, Copy)]
pub(crate) enum SplitOwner {
    Tab(TabId),
    Groups(ProjectId),
}

impl SplitOwner {
    pub(crate) fn key(self) -> String {
        match self {
            Self::Tab(id) => format!("tab-{id}"),
            Self::Groups(id) => format!("groups-{id}"),
        }
    }
}

pub(crate) struct OpenTerminal {
    pub project: ProjectId,
    pub directory: Option<PathBuf>,
    pub title: Option<String>,
    pub command: Option<String>,
}

#[allow(dead_code, reason = "Workspace tab commands")]
pub(crate) enum TabCmd {
    Float(super::floating::Action),
    New,
    In(ProjectId),
    Home(ServerId, Option<PathBuf>),
    Beside(TabId, TabSide),
    Open(OpenTerminal),
    Select(TabId),
    Cycle(bool),
    Move(TabId, TabId),
    Pin(TabId),
    Rename(TabId),
    Color(TabId, Option<muxy_app_core::Color>),
    Title(TabId, Option<String>),
    Close(TabId),
    CloseAround(TabId, TabCloseScope),
    Split(PaneId, Direction),
    Focus(PaneId),
    Neighbor(Direction),
    Zoom(PaneId),
    Equalize(PaneId),
    Resize(Direction),
    Divider(SplitOwner, Vec<Branch>, f32),
    EndResize,
    DropTab(TabId, TabDrop, Option<TabId>),
    Drop(super::moves::Moving, super::moves::Destination),
}

pub(crate) enum TabDrop {
    Split(TabId, Direction),
    Into(TabId, Option<TabId>),
}

pub(super) fn new_pane(state: &AppState) -> Result<PaneId, AppError> {
    state
        .window()
        .active_pane
        .ok_or_else(|| AppError::InvalidState("new terminal has no pane".into()))
}

impl S {
    pub(super) fn tab_command(&mut self, win: Win, cmd: TabCmd, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let active = self.active(win);
        let source = active.and_then(|id| self.state.pane_project(id));
        let source = source.map(|p| p.id);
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
        let dispatch = |cmd| Msg::Tab(win, cmd).dispatch();
        match cmd {
            TabCmd::Float(a) => self.float(a, out),
            New => {
                if let Some(id) = source.or(self.state.current_project_id()) {
                    out.push(dispatch(In(id)));
                } else if win == Win::Main {
                    out.push(dispatch(Home(
                        self.known_servers()
                            .into_iter()
                            .find(|&id| self.server_shown(id))
                            .unwrap_or_else(ServerId::local),
                        None,
                    )));
                }
            }
            Home(id, None)
                if !id.is_local()
                    && (self.state.server_home_directory(id).is_none()
                        || self.servers.get(&id).is_some_and(|s| s.password_needed)) =>
            {
                if self.settings.server(id).is_some() {
                    self.pending_remote = Some(RemoteIntent::HomeTab(id));
                    self.server_command(ServerCmd::Connect(id), out);
                }
            }
            Home(id, path) => {
                if !id.is_local() {
                    self.pending_remote = None;
                }
                super::transact(out, Then::Project(Some(id)), move |s| {
                    s.open_home_tab(id)?;
                    if let Some(dir) = path
                        && let Some(pane) = s.window().active_pane
                    {
                        s.prepare_creation(pane, &dir);
                    }
                    Ok(())
                });
            }
            In(id) => self.open(terminal(id), None, out),
            Beside(t, side) => {
                if let Some(p) = tab_project(&self.state, t) {
                    self.open(terminal(p.id), Some((t, side)), out);
                }
            }
            Open(t) => self.open(t, None, out),
            TabCmd::Rename(id) => {
                if let Some(tab) =
                    tab_project(&self.state, id).and_then(|p| p.tabs.iter().find(|t| t.id == id))
                {
                    let title = tab.title(self.state.shown_pane(tab)).to_owned();
                    self.ask(win, super::projects::Prompt::Rename(id, title));
                }
            }
            Close(t) => self.begin_close(win, vec![t], None, None, out),
            CloseAround(t, scope) => {
                if let Some(p) = tab_project(&self.state, t) {
                    self.begin_close(win, p.closable_tabs(t, scope), None, None, out);
                }
            }
            Split(..) | Drop(..) | DropTab(..) if self.close_request.is_some() => {}
            Drop(source, target) => source.apply(target, out),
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
                out.push(Effect::edit(move |next| {
                    let new = next.split_pane(pane, edge)?;
                    next.plan_creation(new, Some(&directory), proxy);
                    Ok(Then::Start(new, size))
                }));
            }
            _ => self.navigate(win, cmd, out),
        }
    }

    fn open(&mut self, t: OpenTerminal, beside: Option<(TabId, TabSide)>, out: &mut Effects) {
        let project = t.project;
        let then = Then::Project(self.state.project_server(project));
        super::transact(out, then, move |s| {
            let tab = match beside {
                Some((t, side)) => s.open_terminal_tab_adjacent(project, t, side)?,
                None => s.open_terminal_tab(project)?,
            };
            let pane = new_pane(s)?;
            if t.title.is_some() {
                s.set_tab_title(tab, t.title)?;
            }
            s.plan_creation(pane, t.directory.as_deref(), None);
            if let Some(c) = t.command {
                s.set_startup_command(pane, &c)?;
            }
            s.reveal_current_project();
            Ok(())
        });
    }

    pub(super) fn layout_transition(&mut self, previous: &AppState, out: &mut Effects) {
        if previous.settings_tab().is_some() && self.state.settings_tab().is_none() {
            self.preferences.flush(out);
            if let Some(t) = self.preferences.preview.take() {
                self.terminal = *t;
            }
            self.preferences = super::preferences::Session::default();
        }
        let tab = self.main_tab();
        let old = tab.and_then(|t| {
            previous
                .current_project()?
                .tabs
                .iter()
                .find(|p| p.id == t.id)
        });
        let animate = old
            .zip(tab)
            .filter(|(a, b)| {
                a.zoomed.is_none()
                    && b.zoomed.is_none()
                    && a.panes.len().abs_diff(b.panes.len()) == 1
                    && previous
                        .current_project_id()
                        .is_some_and(|p| previous.visible_tabs(p).contains(&a.id))
            })
            .map(|(_, t)| t.id);
        let tabs_changed = previous
            .current_project()
            .zip(self.state.current_project())
            .is_some_and(|(a, b)| {
                a.id == b.id
                    && a.listed_tabs()
                        .map(|t| t.id)
                        .ne(b.listed_tabs().map(|t| t.id))
            });
        if animate.is_some() || tabs_changed {
            out.push(Effect::AnimateLayout);
        }
        if let Some(ui) = self.windows.get_mut(&Win::Main) {
            ui.settle_pane = None;
            ui.animate_split = animate;
            ui.animate_tabs = tabs_changed;
            if tabs_changed {
                ui.settle_tab = None;
            }
        }
    }

    fn tab_shown(&self, win: Win, id: TabId) -> bool {
        if let Win::Tab(w) = win {
            return self.state.tab_window(w).is_some_and(|t| t.1.id == id);
        }
        if self
            .state
            .floating_tabs()
            .any(|(_, t, w)| t.id == id && self.shown_float(w.id, false))
        {
            return true;
        }
        self.state
            .current_project_id()
            .is_some_and(|project| self.state.visible_tabs(project).contains(&id))
    }

    fn navigate(&mut self, win: Win, cmd: TabCmd, out: &mut Effects) {
        let pane = self.active(win);
        let tab = pane.and_then(|p| self.state.pane_tab(p));
        let project = self.state.current_project();
        let select = |t| Msg::Tab(win, Select(t)).dispatch();
        match cmd {
            Select(t) => {
                let Some(p) = tab_project(&self.state, t) else {
                    return;
                };
                if p.tabs.iter().any(|tab| tab.id == t && tab.detached()) || tab == Some(t) {
                    return;
                }
                let (id, server) = (p.id, p.server_id);
                let then = Then::Project((!server.is_local()).then_some(server));
                super::transact(out, then, move |s| s.select_tab(id, t));
            }
            Cycle(forward) if win == Win::Main => {
                if let (Some(p), Some(t)) = (project, self.main_tab().map(|t| t.id)) {
                    let tabs = p.group_tabs(t);
                    if let Some(i) = tabs.iter().position(|v| *v == t) {
                        let step = if forward { 1 } else { tabs.len() - 1 };
                        out.push(select(tabs[(i + step) % tabs.len()]));
                    }
                }
            }
            TabCmd::Divider(owner, path, ratio) => {
                let changed = match owner {
                    SplitOwner::Tab(t) if self.tab_shown(win, t) => {
                        self.state.set_ratio(t, &path, ratio)
                    }
                    SplitOwner::Groups(id) if self.state.current_project_id() == Some(id) => {
                        self.state.set_group_ratio(id, &path, ratio)
                    }
                    _ => return,
                };
                if changed.is_ok() {
                    self.windows.entry(win).or_default().animate_split = None;
                    out.push(Effect::save_soon());
                }
            }
            TabCmd::EndResize => out.push(Effect::save()),
            Neighbor(edge) => {
                if let Some(id) = pane.and_then(|p| self.state.neighbor(p, edge)) {
                    super::transact(out, Then::Changed, move |s| s.focus_pane(id));
                } else if let Some(groups) = project.and_then(muxy_app_core::Project::groups)
                    && let Some(g) = tab.and_then(|t| groups.group_of(t))
                    && let Some(next) = groups
                        .layout()
                        .neighbor(g.id(), edge)
                        .and_then(|id| groups.group(id))
                {
                    out.push(select(next.selected()));
                }
            }
            Focus(id)
                if pane == Some(id)
                    || !self
                        .state
                        .pane_tab(id)
                        .is_some_and(|t| self.tab_shown(win, t)) => {}
            Focus(id) => super::transact(out, Then::Enter(id), move |s| s.focus_pane(id)),
            Move(from, to) if win == Win::Main => {
                let Some(p) = project else { return };
                let (id, tabs) = (p.id, p.group_tabs(from));
                super::transact(out, Then::Changed, move |s| {
                    s.move_visible_tab(id, from, to, &tabs)
                });
            }
            _ => super::transact(out, Then::Changed, move |s| match cmd {
                Zoom(id) => s.toggle_zoom(id),
                Equalize(id) => s.equalize_splits(id),
                Pin(t) => s.toggle_tab_pin(t),
                TabCmd::Color(t, color) => s.set_tab_color(t, color),
                Title(t, title) => s.set_tab_title(t, title),
                Resize(edge) if let Some(p) = pane => s.resize_pane(p, edge, 0.05).map(drop),
                DropTab(t, drop, previous) => {
                    match drop {
                        TabDrop::Split(beside, edge) => s.split_tab(t, beside, edge)?,
                        TabDrop::Into(group, before) => {
                            s.move_tab_to_group(t, group, before)?;
                        }
                    }
                    if let Some(previous) = previous
                        && let Some(p) = tab_project(s, t)
                        && !p.group_tabs(t).contains(&previous)
                    {
                        let id = p.id;
                        s.select_tab(id, previous)?;
                        s.select_tab(id, t)?;
                    }
                    Ok(())
                }
                _ => Ok(()),
            }),
        }
    }
}
