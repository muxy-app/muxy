use super::overlays::{Dismissal, Mark, Overlay, OverlayView, Placement, backdrop, place};
use crate::l10n::{tr, translate};
use crate::model::AppModel;
use muxy_app_core::PROJECT_COLORS;
use muxy_ui::menu::{self, Popup};
use muxy_ui::runtime::{
    self, AnyElement, App, Context, FocusHandle, IntoElement, Pixels, Point, Window,
};
use muxy_ui::{Length, Stack};

mod keyboard;
mod shortcuts;

pub(crate) use menu::{
    CloseSubmenu, ConfirmHighlighted, DismissMenu, HighlightNext, HighlightPrevious, MenuIcon,
    OpenSubmenu,
};
pub(crate) use shortcuts::resolved_chord;
pub(crate) type Item = menu::Item<Command>;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Command {
    Tab(muxy_app_core::TabId, super::tab_menu::Action),
    FocusProject(Option<muxy_app_core::ProjectId>),
    SelectWorkspace(Option<muxy_app_core::WorkspaceId>),
    NewWorkspace(Option<muxy_app_core::ProjectId>),
    RenameWorkspace(muxy_app_core::WorkspaceId),
    DeleteWorkspace(muxy_app_core::WorkspaceId),
    ToggleWorkspaceMember(muxy_app_core::WorkspaceId, muxy_app_core::ProjectId),
    SortProjects(muxy_app_core::settings::ProjectOrder),
    SidebarView(muxy_app_core::settings::SidebarView),
    Worktrees(muxy_app_core::ProjectId),
    NewWorktree(muxy_app_core::ProjectId),
    NewProjectTab(muxy_app_core::ProjectId),
    HideWorktree(muxy_app_core::ProjectId, bool),
    HiddenWorktrees(muxy_app_core::ProjectId),
    RemoveWorktree(muxy_app_core::ProjectId),
    ExistingSessions(muxy_app_core::ProjectId),
    ProjectLayouts(muxy_app_core::ProjectId),
    DetachTerminal(muxy_app_core::PaneId),
    CopySessionId(muxy_app_core::PaneId),
    MovePaneToTab(muxy_app_core::PaneId, muxy_app_core::ProjectId),
    MovePaneToWindow(muxy_app_core::PaneId),
    FloatPane(muxy_app_core::PaneId),
    FloatScope(muxy_app_core::TabWindowId, muxy_app_core::FloatScope),
    RestartWithProxy(muxy_app_core::PaneId, bool),
    ProxySettings,
    GitPicker(super::git::Kind),
    AiAction(muxy_desktop_core::repository_actions::Action),
    AiProvider(muxy_desktop_core::repository_actions::Action),
    PullRequest(muxy_app_core::ProjectId),
    RefreshPullRequest(muxy_app_core::ProjectId),
    Updates,
    SplitPane(muxy_app_core::PaneId, muxy_app_core::Direction),
    ToggleZoomPane(muxy_app_core::PaneId),
    EqualizeSplits(muxy_app_core::PaneId),
    ClosePane(muxy_app_core::PaneId),
    PaneAction(
        muxy_app_core::PaneId,
        super::splits::Perform,
        Option<muxy_core::shortcuts::ShortcutId>,
    ),
    TerminalCopy(muxy_app_core::PaneId),
    TerminalPaste(muxy_app_core::PaneId),
    TerminalSelectAll(muxy_app_core::PaneId),
    TerminalSelectCommandOutput(muxy_app_core::PaneId),
    CopyPath(muxy_app_core::ProjectId),
    RevealPath(muxy_app_core::ProjectId),
    EditProject(muxy_app_core::ProjectId, super::project_editor::Field),
    ProjectColor(muxy_app_core::ProjectId, usize),
    ProjectLogo(muxy_app_core::ProjectId),
    RemoveProjectLogo(muxy_app_core::ProjectId),
    RemoveProject(muxy_app_core::ProjectId),
    AddProject(muxy_app_core::ServerId),
    RestoreRemovedProject(usize),
    RemoteServers(super::server_menu::Servers, super::server_menu::Action),
    OpenRemoteCopy,
    CopyRemotePath,
    Composer(runtime::EntityId, super::composer::menu::Command),
    OpenInBrowser(muxy_app_core::PaneId, Option<usize>),
    BrowserProfile(muxy_app_core::PaneId, usize),
    BrowserInspect(muxy_app_core::PaneId),
    ManageBrowserProfiles,
    OpenProjectIn(usize),
    CreateExtension,
    ManageExtensions,
    HostFilter(muxy_app_core::settings::HostFilter),
    ToggleHost(muxy_app_core::ServerId),
    NewBrowserTab,
    ToggleAgentSessions,
    OpenSettings,
    ToggleRail,
    ExtensionItem(usize),
}

pub(crate) fn color_items(current: Option<&str>, command: impl Fn(usize) -> Command) -> Vec<Item> {
    PROJECT_COLORS
        .iter()
        .enumerate()
        .map(|(index, (name, hex))| {
            let item =
                Item::action(translate(name), command(index)).checked_if(current == Some(*hex));
            match muxy_ui::color::hex(hex) {
                Some(color) => item.swatch(color),
                None => item,
            }
        })
        .collect()
}

#[derive(Debug)]
pub(crate) struct Menu {
    pub(crate) popup: menu::Menu<Command>,
    pub(crate) over_remote_servers: bool,
    pub(crate) source: Option<runtime::SharedString>,
    pub(crate) from_keyboard: bool,
}

impl Menu {
    pub(crate) fn new(items: Vec<Item>, position: Point<Pixels>) -> Self {
        Self {
            popup: menu::Menu::new(items, position),
            over_remote_servers: false,
            source: None,
            from_keyboard: false,
        }
    }

    pub(crate) fn restores_removed_projects(&self) -> bool {
        self.popup
            .items
            .iter()
            .filter_map(Item::submenu_items)
            .flatten()
            .any(|item| matches!(item.command(), Some(Command::RestoreRemovedProject(_))))
    }
}

impl menu::Host<Command> for AppModel {
    fn menu(&mut self) -> Option<&mut menu::Menu<Command>> {
        match &mut self.overlay {
            Some(Overlay::Menu(menu)) => Some(&mut menu.popup),
            _ => None,
        }
    }

    #[allow(clippy::too_many_lines, reason = "Exhaustive menu command dispatch")]
    fn finish(&mut self, command: Option<Command>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::Menu(menu)) = &self.overlay else {
            return;
        };
        let position = menu.popup.position;
        let pointed = (!menu.from_keyboard).then_some(position);
        self.dismiss_overlay(cx);
        let Some(command) = command else {
            return;
        };
        match command {
            Command::Tab(id, action) => {
                use super::tab_menu::Action;
                match action {
                    Action::New(side) => self.new_tab_adjacent(id, side, cx),
                    Action::Rename => return self.open_tab_editor(id, position, window, cx),
                    Action::ResetTitle => {
                        self.edit_tab(|state| state.set_tab_title(id, None), cx);
                    }
                    Action::SetColor(index) => {
                        if let Some(color) = palette_color(index) {
                            self.edit_tab(|state| state.set_tab_color(id, Some(color)), cx);
                        }
                    }
                    Action::ResetColor => {
                        self.edit_tab(|state| state.set_tab_color(id, None), cx);
                    }
                    Action::TogglePin => {
                        self.edit_tab(|state| state.toggle_tab_pin(id), cx);
                    }
                    Action::Close => self.close_tab(id, cx),
                    Action::MoveToWindow => self.move_tab_to_window(id, None, None, cx),
                    Action::MoveToProject(project) => {
                        self.move_tab_to_place(id, muxy_app_core::TabPlace::end(project), cx);
                    }
                    Action::ReturnToMainWindow => {
                        if let Some(window) = self.tab(id).and_then(|tab| tab.window.as_ref()) {
                            self.return_tab_window(window.id, None, cx);
                        }
                    }
                    Action::CloseTabs(scope) => self.close_tabs(id, scope, cx),
                }
            }
            Command::FocusProject(project) => self.set_project_focus(project, cx),
            Command::SelectWorkspace(workspace) => self.select_workspace(workspace, cx),
            Command::NewWorkspace(project) => {
                return self.open_new_workspace_editor(project, position, window, cx);
            }
            Command::RenameWorkspace(id) => {
                return self.open_workspace_editor(id, position, window, cx);
            }
            Command::DeleteWorkspace(id) => self.delete_workspace(id, cx),
            Command::ToggleWorkspaceMember(workspace, project) => {
                let member = self
                    .state
                    .workspace(workspace)
                    .is_some_and(|workspace| workspace.projects.contains(&project));
                self.edit_workspaces(
                    |state| state.set_workspace_member(workspace, project, !member),
                    cx,
                );
            }
            Command::SidebarView(view) => return self.show_sidebar_view(view, window, cx),
            Command::SortProjects(order) => {
                self.set_project_order(order, cx);
            }
            Command::NewWorktree(id) => {
                self.open_git_form(id, true, cx);
                self.focus_git_form(window, cx);
                return;
            }
            Command::NewProjectTab(id) => {
                self.select_project(id, cx);
                self.new_tab(cx);
            }
            Command::Worktrees(id) => {
                self.toggle_worktree_visibility(id, cx);
            }
            Command::HideWorktree(id, hidden) => self.set_worktree_hidden(id, hidden, cx),
            Command::HiddenWorktrees(id) => return self.open_hidden_worktrees(id, cx),
            Command::RemoveWorktree(id) => {
                self.git_request(id, muxy_protocol::GitAction::InspectRemoval, cx);
            }
            Command::ProjectLayouts(project) => {
                return self.open_layout_picker(project, cx);
            }
            Command::ExistingSessions(project) => return self.open_session_picker(project, cx),
            Command::DetachTerminal(pane) => self.detach_terminal(pane, cx),
            Command::CopySessionId(pane) => self.copy_session_id(pane, cx),
            Command::MovePaneToTab(pane, project) => {
                self.move_pane_to_new_tab(pane, muxy_app_core::TabPlace::end(project), cx);
            }
            Command::MovePaneToWindow(pane) => self.move_pane_to_window(pane, None, None, cx),
            Command::FloatPane(pane) => {
                self.float_pane(pane, muxy_app_core::FloatScope::Project, cx);
            }
            Command::FloatScope(id, scope) => self.set_float_scope(id, scope, cx),
            Command::RestartWithProxy(pane, proxy) => self.restart_terminal(pane, proxy, cx),
            Command::ProxySettings => return self.open_proxy_popover(window, cx),
            Command::GitPicker(kind) => return self.show_git_picker(kind, cx),
            Command::AiAction(action) => return self.open_ai_action(action, window, cx),
            Command::AiProvider(action) => {
                return self.open_ai_provider_menu(action, window, cx);
            }
            Command::PullRequest(project) => return self.open_pull_request(project, cx),
            Command::RefreshPullRequest(project) => self.refresh_pull_request(project, cx),
            Command::Updates => return self.toggle_update_popover(window, cx),
            Command::SplitPane(id, direction) => {
                self.focus_pane(id, cx);
                if self.active_pane() == Some(id) {
                    self.split_pane(direction, cx);
                }
            }
            Command::ToggleZoomPane(id) => {
                self.focus_pane(id, cx);
                if self.active_pane() == Some(id) {
                    self.toggle_zoom_pane(cx);
                }
            }
            Command::EqualizeSplits(id) => self.equalize_splits(id, cx),
            Command::ClosePane(id) => self.close_pane(id, cx),
            Command::PaneAction(id, perform, _) => perform.run(self, id, cx),
            Command::TerminalCopy(id)
            | Command::TerminalPaste(id)
            | Command::TerminalSelectAll(id)
            | Command::TerminalSelectCommandOutput(id) => {
                if let Some(pane) = self.terminal(&id) {
                    pane.view.update(cx, |pane, cx| match command {
                        Command::TerminalCopy(_) => pane.copy_selection(cx),
                        Command::TerminalPaste(_) => pane.paste_clipboard(cx),
                        Command::TerminalSelectAll(_) => pane.select_all(cx),
                        Command::TerminalSelectCommandOutput(_) => {
                            pane.select_command_output(pointed, cx);
                        }
                        _ => {}
                    });
                }
            }
            Command::CopyPath(id) => self.copy_project_path(id, cx),
            Command::RevealPath(id) => self.reveal_project(id, cx),
            Command::EditProject(id, field) => {
                return self.open_project_editor(id, field, position, window, cx);
            }
            Command::ProjectColor(id, index) => {
                if let Some(color) = palette_color(index) {
                    self.edit_project(|state| state.set_project_color(id, color), cx);
                }
            }
            Command::ProjectLogo(id) => self.choose_project_logo(id, cx),
            Command::RemoveProjectLogo(id) => {
                self.edit_project(|state| state.set_project_logo(id, None), cx);
            }
            Command::RemoveProject(id) => self.confirm_remove_project(id, cx),
            Command::AddProject(server) => return self.open_project_picker_on(server, window, cx),
            Command::RestoreRemovedProject(index) => {
                self.restore_removed_project(index, cx);
            }
            Command::RemoteServers(servers, action) => {
                return self.perform_server_menu(servers, action, position, window, cx);
            }
            Command::OpenRemoteCopy => self.open_remote_copy(cx),
            Command::CopyRemotePath => self.copy_remote_path(cx),
            Command::Composer(id, command) => {
                if let Some(composer) = &self.composer.view
                    && composer.entity_id() == id
                {
                    composer.update(cx, |composer, cx| composer.menu_action(command, cx));
                }
                return;
            }
            Command::OpenInBrowser(pane, index) => self.open_browser_page_in(pane, index, cx),
            Command::BrowserProfile(pane, index) => {
                if let Some(profile) = self.settings_browser_profiles().into_iter().nth(index) {
                    self.switch_browser_profile(pane, profile.id, cx);
                }
            }
            Command::ManageBrowserProfiles => self.show_browser_settings(window, cx),
            Command::CreateExtension => {
                return self
                    .open_extension_agent(crate::extensions::authoring::AgentTask::Create, cx);
            }
            Command::ManageExtensions => self.show_extensions_settings(window, cx),
            Command::HostFilter(filter) => self.set_host_filter(filter, cx),
            Command::ToggleHost(server) => {
                self.toggle_host(server, cx);
                if self.overlay.is_none() {
                    self.open_host_filter(window, cx);
                }
                return;
            }
            Command::OpenProjectIn(index) => self.open_project_in(index, cx),
            Command::NewBrowserTab => self.new_browser_tab(cx),
            Command::ToggleAgentSessions => return self.toggle_agent_sessions(window, cx),
            Command::OpenSettings => return self.open_settings(window, cx),
            Command::ToggleRail => self.toggle_rail(cx),
            Command::ExtensionItem(index) => {
                if let Some(item) = self.offered_extension_item(index).cloned() {
                    self.focus_active(window, cx);
                    return self.click_extension_item(&item, window, cx);
                }
            }
            Command::BrowserInspect(pane) => {
                if let Some(view) = self.browser_view(pane)
                    && let Err(error) = view.read(cx).native.browser().open_devtools()
                {
                    self.fail(
                        tr!("Could not open the inspector: %@", error.to_string()).to_string(),
                        cx,
                    );
                }
            }
        }
        self.focus_active(window, cx);
    }
}

impl OverlayView for Menu {
    fn render(
        &self,
        mark: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        let popup = Popup {
            theme: &model.theme,
            metrics: model.metrics,
            focus: &model.overlay_focus,
        };
        let tab = self
            .popup
            .items
            .iter()
            .any(|item| matches!(item.command(), Some(Command::Tab(..))));
        let layer = popup.render(
            &self.popup,
            if tab {
                230.0
            } else if model.top_bar_menu_open() {
                super::top_bar_menu::WIDTH
            } else {
                180.0
            },
            |command, cx| command.shortcut(model, cx),
            || mark.map(|mark| mark.of(model)),
            window,
            cx,
        );
        if !self.over_remote_servers {
            return layer;
        }
        let remote = place(
            Placement::Above(model.remote_anchor.clone()),
            crate::views::remote_servers::list(model, window, cx).into_any_element(),
            mark,
            model,
            cx,
        );
        Stack::block(&model.style())
            .absolute()
            .top(Length::ZERO)
            .left(Length::ZERO)
            .fill()
            .child(remote)
            .child(backdrop(model, cx))
            .child(layer)
            .into_any_element()
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn returns_focus_to(&self, _: &AppModel, _: &App) -> Option<FocusHandle> {
        self.popup.returns_focus_to.as_ref()?.upgrade()
    }

    fn on_dismiss(&self, _: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        if self.over_remote_servers {
            Dismissal::Reopen(Box::new(Overlay::RemoteServers))
        } else {
            Dismissal::Close
        }
    }
}

fn palette_color(index: usize) -> Option<muxy_app_core::Color> {
    PROJECT_COLORS.get(index)?.1.parse().ok()
}
