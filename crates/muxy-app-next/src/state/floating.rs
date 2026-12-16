use muxy_app_core::{AppError, AppState, FloatScope, PaneId, TabWindowId};

use super::{Effect, Effects, S, Then, Win};

#[derive(Default)]
pub(crate) struct Floats {
    pub(crate) stack: Vec<TabWindowId>,
    key: Option<TabWindowId>,
}

pub(crate) enum Action {
    Float(PaneId),
    Scope(TabWindowId, FloatScope),
    Minimize(TabWindowId),
    Restore(TabWindowId),
    Toggle,
    Frame(TabWindowId, [f32; 4]),
}

pub(super) fn reveal(state: &mut AppState, pane: PaneId) -> Result<(), AppError> {
    if let Some(id) = state.pane_window(pane)
        && let Some((project, _, window)) = state.tab_window(id)
        && let Some(f) = window.floating()
    {
        if f.scope == FloatScope::Project {
            state.select_project(project.id)?;
        }
        state.set_float_minimized(id, false)?;
        state.set_floats_hidden(false);
    }
    state.focus_pane(pane)?;
    state.reveal_current_project();
    Ok(())
}

impl S {
    pub(crate) fn surface(&self, win: Win) -> Win {
        if win == Win::Main {
            self.floats.key.map_or(win, Win::Tab)
        } else {
            win
        }
    }

    pub(crate) fn shown_float(&self, id: TabWindowId, minimized: bool) -> bool {
        !self.state.floats_hidden()
            && self.state.tab_window(id).is_some_and(|(p, _, w)| {
                w.floating().is_some_and(|f| {
                    f.minimized == minimized
                        && (f.scope == FloatScope::AllProjects
                            || self.state.current_project_id() == Some(p.id))
                })
            })
    }

    pub(super) fn sync_floats(&mut self) {
        self.floats
            .stack
            .retain(|&id| self.state.tab_window(id).is_some_and(|t| t.2.is_floating()));
        for (_, _, w) in self.state.floating_tabs() {
            if !self.floats.stack.contains(&w.id) {
                self.floats.stack.push(w.id);
            }
        }
        if self
            .floats
            .key
            .is_some_and(|id| !self.shown_float(id, false))
        {
            self.floats.key = None;
        }
        if !self.windows.contains_key(&self.foreground) {
            self.foreground = Win::Main;
        }
    }

    pub(super) fn enter(&mut self, pane: Option<PaneId>) {
        let w = pane
            .and_then(|p| self.state.pane_window(p))
            .and_then(|id| self.state.tab_window(id))
            .map(|t| t.2);
        if let Some(w) = w.filter(|w| !w.is_floating()) {
            self.foreground = Win::Tab(w.id);
            return;
        }
        self.foreground = Win::Main;
        self.floats.key = w.map(|w| w.id);
        if let Some(id) = self.floats.key {
            self.floats.stack.retain(|w| *w != id);
            self.floats.stack.push(id);
        }
    }

    pub(super) fn float(&mut self, action: Action, out: &mut Effects) {
        if let Action::Frame(id, frame) = action {
            if self.state.set_float_frame(id, frame).is_ok() {
                out.push(Effect::save_soon());
            }
            return;
        }
        let stack = self.floats.stack.clone();
        out.push(Effect::edit(move |s| {
            let active = |s: &AppState, id| s.tab_window(id).and_then(|t| t.2.active_pane());
            let pane = match action {
                Action::Float(pane) => {
                    s.float_pane(pane, FloatScope::Project)?;
                    Some(pane)
                }
                Action::Toggle => {
                    s.set_floats_hidden(!s.floats_hidden());
                    stack.into_iter().rev().find_map(|id| {
                        let (p, _, w) = s.tab_window(id)?;
                        let f = w.floating()?;
                        (!s.floats_hidden()
                            && !f.minimized
                            && (f.scope == FloatScope::AllProjects
                                || s.current_project_id() == Some(p.id)))
                        .then(|| w.active_pane())
                        .flatten()
                    })
                }
                Action::Scope(id, scope) => {
                    s.set_float_scope(id, scope)?;
                    return Ok(Then::Changed);
                }
                Action::Minimize(id) => {
                    s.set_float_minimized(id, true)?;
                    return Ok(Then::Changed);
                }
                Action::Restore(id) => active(s, id),
                Action::Frame(..) => None,
            };
            if let Some(pane) = pane {
                reveal(s, pane)?;
                return Ok(Then::Enter(pane));
            }
            Ok(Then::Changed)
        }));
    }
}
