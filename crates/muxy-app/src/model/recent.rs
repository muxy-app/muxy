use std::collections::{HashMap, HashSet};

use muxy_app_core::{ProjectId, TabId};
use muxy_ui::runtime::Context;

use super::AppModel;

const RECENT_COMMANDS: usize = 5;

impl AppModel {
    pub(crate) fn record_command(&mut self, id: &str, cx: &mut Context<Self>) {
        let recent = &mut self.appearance.command_recent;
        recent.retain(|command| command != id);
        recent.insert(0, id.to_owned());
        recent.truncate(RECENT_COMMANDS);
        self.save_appearance(cx);
    }

    pub(crate) fn sync_recent_projects(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.state.current_project() else {
            self.shown_selection = None;
            return;
        };
        let selected = (project.id, self.active_tab());
        let previous = self.shown_selection.replace(selected);
        let clear_focus = self.appearance.sidebar_focus && !self.project_shown(project);
        if previous == Some(selected) && !clear_focus {
            return;
        }
        let id = project.id;
        let parent = project.root_id();
        let switched = previous.is_none_or(|previous| previous.0 != id);
        if previous.is_some_and(|previous| previous != selected) {
            self.reveal_in_tab_list(id, selected.1, cx);
        }
        if clear_focus {
            self.appearance.sidebar_focus = false;
        }
        if switched {
            if self.appearance.project_recent.is_empty() {
                let parents: HashMap<_, _> = self
                    .state
                    .projects()
                    .iter()
                    .map(|project| (project.id, project.root_id()))
                    .collect();
                let mut seen = HashSet::new();
                self.appearance.project_recent = self
                    .appearance
                    .worktree_recent
                    .iter()
                    .filter_map(|id| parents.get(id).copied())
                    .filter(|id| seen.insert(*id))
                    .collect();
            }
            self.appearance.project_recent.retain(|candidate| {
                *candidate != parent && self.state.project(*candidate).is_some()
            });
            self.appearance.project_recent.insert(0, parent);
            self.appearance
                .worktree_recent
                .retain(|candidate| *candidate != id && self.state.project(*candidate).is_some());
            self.appearance.worktree_recent.insert(0, id);
            self.expanded_worktrees
                .retain(|id| self.state.project(*id).is_some());
            if self.appearance.auto_expand_worktrees && self.worktrees_visible(parent) {
                self.expanded_worktrees.insert(parent);
            }
        }
        if clear_focus || switched {
            self.save_appearance(cx);
        }
    }

    pub(crate) fn set_project_focus(&mut self, project: Option<ProjectId>, cx: &mut Context<Self>) {
        self.appearance.sidebar_focus = project.is_some();
        if let Some(project) = project {
            let selected = self.preferred_worktree(project);
            self.select_project(selected, cx);
        }
        self.save_appearance(cx);
        cx.notify();
    }

    pub(crate) fn strip_tabs(&self) -> Vec<TabId> {
        let Some(project) = self.state.current_project() else {
            return Vec::new();
        };
        if project.groups().is_some()
            && let Some(tab) = self.active_tab()
        {
            return project.group_tabs(tab);
        }
        project.listed_tabs().map(|tab| tab.id).collect()
    }
}
