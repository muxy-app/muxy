use muxy_app_core::{
    Direction, FloatScope, PaneContent, ProjectId, ProjectStatus, ServerId, Tab, TabCloseScope,
    TabId,
    settings::{HostFilter, ProjectOrder},
};
use muxy_core::capability::Feature;
use muxy_desktop_core::picker::path_service::natural_compare;

use super::{Command, Id, S, Win, cycle, index};
use crate::state::window::ServerStatus;

impl Command {
    pub(crate) fn visible(self, s: &S) -> bool {
        let Some(id) = self.shortcut else {
            return cfg!(target_os = "macos");
        };
        if let Some(feature) = id.definition().feature() {
            return s.capabilities.has_backend(feature);
        }
        if id.name().starts_with("browser.") {
            return s.browser_enabled();
        }
        id != Id::ShowTip || s.settings.appearance.tips_visible
    }

    pub(crate) fn available(self, s: &S, win: Win) -> bool {
        use Id as I;
        if !self.visible(s) {
            return false;
        }
        let Some(id) = self.shortcut else { return true };
        let project = s.state.current_project();
        let present = project.is_some_and(|p| p.status() != ProjectStatus::Missing);
        let available = project.is_some_and(|p| p.status() == ProjectStatus::Available);
        let tab = s.command_tab(win);
        let listed = present && tab.is_some_and(|t| !t.detached());
        let floating = tab.and_then(|t| t.window.as_ref()?.floating());
        let pane = s.active(win);
        let content = || pane.and_then(|p| s.state.pane(p)).map(|p| &p.content);
        let terminal = || matches!(content(), Some(PaneContent::Terminal { .. }));
        let close = |scope| {
            listed
                && tab
                    .zip(project)
                    .is_some_and(|(t, p)| !p.closable_tabs(t.id, scope).is_empty())
        };
        let resize = |edge| present && pane.is_some_and(|p| s.state.can_resize_pane(p, edge, 0.05));
        match id {
            I::NewTab | I::ExistingTerminals | I::MoveTabToNewWindow => present,
            I::CloseTab | I::RenameTab => tab.is_some(),
            I::SplitRight | I::SplitDown | I::ClosePane | I::ToggleZoomPane => {
                present && pane.is_some()
            }
            I::EqualizeSplits
            | I::FocusPaneLeft
            | I::FocusPaneRight
            | I::FocusPaneUp
            | I::FocusPaneDown
            | I::FocusNextPane
            | I::FocusPreviousPane
            | I::MovePaneToNewTab => present && tab.is_some_and(|t| t.panes.len() >= 2),
            I::NextProject | I::PreviousProject => s.navigation_projects().len() >= 2,
            I::NextTab | I::PreviousTab => s.navigation_tabs().len() >= 2,
            I::NewWorktree | I::SwitchWorktree | I::ToggleWorktrees => {
                s.can_manage_worktrees(id == I::ToggleWorktrees)
            }
            I::Find
            | I::FindNext
            | I::FindPrevious
            | I::InsertPath
            | I::PreviousPrompt
            | I::NextPrompt
            | I::SelectCommandOutput
            | I::ScrollToBottom
            | I::IncreaseFontSize
            | I::DecreaseFontSize
            | I::DetachTerminal
            | I::ClearScreen
            | I::SelectAll
            | I::ScrollToTop
            | I::ResetFontSize
            | I::Copy
            | I::Paste => terminal(),
            I::MovePaneToNewWindow => {
                present && tab.is_some_and(|t| !t.detached() || t.floating() || t.panes.len() >= 2)
            }
            I::FloatPane => present && terminal() && floating.is_none(),
            I::DockFloatingTerminal => floating.is_some(),
            I::ShowFloatingTerminalInAllProjects => {
                floating.is_some_and(|f| f.scope == FloatScope::Project)
            }
            I::ShowFloatingTerminalInItsProject => {
                floating.is_some_and(|f| f.scope == FloatScope::AllProjects)
            }
            I::ToggleFloatingTerminals => s.state.floating_tabs().next().is_some(),
            I::NewBrowserTab => present && s.browser_enabled(),
            I::NavigateBack | I::NavigateForward | I::OpenProjectInDefaultApp => false,
            I::SwitchWorkspace => !s.state.workspaces().is_empty(),
            I::ResetTabTitle => tab.is_some_and(|t| t.custom_title.is_some()),
            I::ToggleTabPin | I::NewTabToTheLeft | I::NewTabToTheRight => listed,
            I::CloseOtherTabs => close(TabCloseScope::Other),
            I::CloseTabsToTheLeft => close(TabCloseScope::Left),
            I::CloseTabsToTheRight => close(TabCloseScope::Right),
            I::MoveTabLeft | I::MoveTabRight => {
                win == Win::Main && s.move_target(id == I::MoveTabRight).is_some()
            }
            I::MoveTabToMainWindow => tab.is_some_and(Tab::detached),
            I::RenameProject | I::CopyProjectPath | I::ApplyLayout => available,
            I::RemoveProject => project.is_some_and(|p| !s.state.server_requires_project(p.id)),
            I::RevealProject => available && project.is_some_and(|p| p.server_id.is_local()),
            I::ToggleProjectFocus => s.settings.appearance.sidebar_focus || project.is_some(),
            I::ResizePaneLeft => resize(Direction::Left),
            I::ResizePaneRight => resize(Direction::Right),
            I::ResizePaneUp => resize(Direction::Up),
            I::ResizePaneDown => resize(Direction::Down),
            _ if id.name().starts_with("browser.") => {
                matches!(content(), Some(PaneContent::Browser(_)))
            }
            _ if let Some(i) = index(id, &I::PROJECTS) => s.navigation_projects().len() > i,
            _ if let Some(i) = index(id, &I::TABS) => {
                win == Win::Main && s.navigation_tabs().len() > i
            }
            _ => true,
        }
    }
}

impl S {
    fn can_manage_worktrees(&self, include_hidden: bool) -> bool {
        self.state
            .current_project()
            .and_then(|p| self.state.project(p.parent_id.unwrap_or(p.id)))
            .is_some_and(|p| {
                p.status() == ProjectStatus::Available
                    && !self.state.server_requires_project(p.id)
                    && (include_hidden
                        || !self.settings.appearance.hidden_worktrees.contains(&p.id))
            })
    }

    fn browser_enabled(&self) -> bool {
        self.settings.browser.enabled && self.capabilities.supports(Feature::BrowserPanes)
    }

    pub(super) fn command_tab(&self, win: Win) -> Option<&Tab> {
        match win {
            Win::Main => self.main_tab(),
            Win::Tab(id) => Some(self.state.tab_window(id)?.1),
            Win::Quick => None,
        }
    }

    pub(super) fn navigation_tabs(&self) -> Vec<TabId> {
        self.main_tab()
            .zip(self.state.current_project())
            .map(|(tab, p)| p.group_tabs(tab.id))
            .unwrap_or_default()
    }

    pub(super) fn move_target(&self, forward: bool) -> Option<TabId> {
        let active = self.main_tab()?;
        let tabs = self.navigation_tabs();
        let i = tabs.iter().position(|t| *t == active.id)?;
        let target = *tabs.get(if forward { i + 1 } else { i.checked_sub(1)? })?;
        self.state
            .current_project()?
            .tabs
            .iter()
            .find(|t| t.id == target && t.pinned == active.pinned)
            .map(|t| t.id)
    }

    pub(super) fn navigation_projects(&self) -> Vec<ProjectId> {
        let a = &self.settings.appearance;
        let entries = &self.settings.servers;
        let mut remotes: Vec<_> = entries.iter().collect();
        remotes.sort_by_cached_key(|e| {
            e.group
                .as_ref()
                .and_then(|_| entries.iter().position(|other| other.group == e.group))
                .unwrap_or(usize::MAX)
        });
        let servers = std::iter::once(ServerId::local()).chain(remotes.iter().map(|e| e.id));
        let mut ids = Vec::new();
        for server in servers.filter(|&id| {
            entries.is_empty()
                || match a.sidebar_hosts {
                    HostFilter::All => true,
                    HostFilter::Online => self.server_status(id) != ServerStatus::Disconnected,
                    HostFilter::Chosen => a.server_expanded(id),
                }
        }) {
            let mut projects: Vec<_> = self
                .state
                .projects()
                .iter()
                .filter(|p| {
                    p.server_id == server
                        && p.parent_id.is_none()
                        && self.state.is_listed(p)
                        && p.status() == ProjectStatus::Available
                })
                .collect();
            match a.sidebar_project_order {
                ProjectOrder::Manual => {}
                ProjectOrder::Name => projects.sort_by(|l, r| natural_compare(&l.name, &r.name)),
                ProjectOrder::NameDescending => {
                    projects.sort_by(|l, r| natural_compare(&r.name, &l.name));
                }
                ProjectOrder::RecentlyActive => projects.sort_by_cached_key(|p| {
                    a.project_recent
                        .iter()
                        .position(|id| *id == p.id)
                        .unwrap_or(usize::MAX)
                }),
                ProjectOrder::DateAdded => projects.sort_by_key(|p| p.created_at),
            }
            ids.extend(projects.iter().map(|p| p.id));
        }
        ids
    }

    pub(super) fn cycle_target(&self, forward: bool) -> Option<ProjectId> {
        let p = self.state.current_project()?;
        let parent = cycle(
            &self.navigation_projects(),
            p.parent_id.unwrap_or(p.id),
            forward,
        )?;
        let a = &self.settings.appearance;
        if !a.hidden_worktrees.contains(&parent)
            && !self.state.server_requires_project(parent)
            && let Some(id) = std::iter::once(p.id)
                .chain(a.worktree_recent.iter().copied())
                .find(|id| {
                    self.state.project(*id).is_some_and(|v| {
                        v.parent_id.unwrap_or(v.id) == parent
                            && v.status() == ProjectStatus::Available
                    })
                })
        {
            return Some(id);
        }
        Some(parent)
    }
}
