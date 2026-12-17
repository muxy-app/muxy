use muxy_app_core::{AppState, FloatScope, PaneId, Project, ProjectStatus, TabId};

use super::{S, Win};

impl S {
    pub(crate) fn active(&self, win: Win) -> Option<PaneId> {
        match self.surface(win) {
            Win::Main => {
                let p = self.state.current_project()?;
                let w = self.state.window();
                w.selected_tab.get(&p.id)?;
                w.active_pane
                    .filter(|_| p.status() != ProjectStatus::Missing)
            }
            Win::Tab(id) => self.state.tab_window(id)?.2.active_pane(),
            Win::Quick => Some(self.state.quick_terminal()?.id),
        }
    }

    pub(crate) fn visible_panes(&self) -> Vec<PaneId> {
        let current = self.state.current_project_id();
        let main = current
            .filter(|_| self.active(Win::Main).is_some())
            .map(|id| self.state.visible_tabs(id))
            .unwrap_or_default();
        let tabs = self.state.projects().iter().flat_map(|p| {
            p.tabs.iter().filter(|t| match &t.window {
                None => main.contains(&t.id),
                Some(w) => w.floating().is_none_or(|f| {
                    !self.state.floats_hidden()
                        && !f.minimized
                        && (f.scope == FloatScope::AllProjects || current == Some(p.id))
                }),
            })
        });
        tabs.flat_map(muxy_app_core::Tab::visible_panes)
            .chain(self.active(Win::Quick).filter(|_| self.quick.visible))
            .collect()
    }

    pub(super) fn directory(&self, id: PaneId) -> Option<std::path::PathBuf> {
        let directory = self.pane_runtime.get(&id)?.directory.as_ref()?.as_path();
        directory.is_absolute().then(|| directory.to_path_buf())
    }
}

pub(super) fn tab_project(s: &AppState, tab: TabId) -> Option<&Project> {
    s.projects()
        .iter()
        .find(|p| p.tabs.iter().any(|t| t.id == tab))
}
