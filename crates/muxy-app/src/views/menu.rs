use super::overlays::{Dismissal, Mark, Overlay, OverlayView, Placement, backdrop, place};
use crate::model::AppModel;
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, ParentElement, Pixels, Point, Styled,
    Window, div,
};
use muxy_app_core::PROJECT_COLORS;
use muxy_ui::menu::{self, Popup};
mod shortcuts;
pub(crate) use menu::{
    CloseSubmenu, ConfirmHighlighted, DismissMenu, HighlightNext, HighlightPrevious, MenuIcon,
    OpenSubmenu, register_shortcuts,
};
pub(crate) use shortcuts::application_handles;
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
    Worktrees(muxy_app_core::ProjectId),
    NewWorktree(muxy_app_core::ProjectId),
    NewProjectTab(muxy_app_core::ProjectId),
    RemoveWorktree(muxy_app_core::ProjectId),
    ExistingSessions(muxy_app_core::ProjectId),
    ProjectLayouts(muxy_app_core::ProjectId),
    DetachTerminal(muxy_app_core::PaneId),
    MovePaneToTab(muxy_app_core::PaneId, muxy_app_core::ProjectId),
    MovePaneToWindow(muxy_app_core::PaneId),
    FloatPane(muxy_app_core::PaneId),
    FloatScope(muxy_app_core::TabWindowId, muxy_app_core::FloatScope),
    RestartWithProxy(muxy_app_core::PaneId, bool),
    ProxySettings,
    SplitPane(muxy_app_core::PaneId, muxy_app_core::Direction),
    ToggleZoomPane(muxy_app_core::PaneId),
    EqualizeSplits(muxy_app_core::PaneId),
    ClosePane(muxy_app_core::PaneId),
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
    Composer(gpui::EntityId, super::composer::menu::Command),
    OpenInBrowser(muxy_app_core::PaneId, Option<usize>),
    BrowserProfile(muxy_app_core::PaneId, usize),
    BrowserInspect(muxy_app_core::PaneId),
    ManageBrowserProfiles,
    OpenProjectIn(usize),
    CreateExtension,
    ManageExtensions,
    HostFilter(muxy_app_core::settings::HostFilter),
    ToggleHost(muxy_app_core::ServerId),
}

pub(crate) fn color_items(current: Option<&str>, command: impl Fn(usize) -> Command) -> Vec<Item> {
    PROJECT_COLORS
        .iter()
        .enumerate()
        .map(|(index, (name, hex))| {
            let item = Item::action(muxy_ui::l10n::translate(name), command(index))
                .checked_if(current == Some(*hex));
            match muxy_ui::theme::parse_hex(hex) {
                Some(color) => item.swatch(color.into()),
                None => item,
            }
        })
        .collect()
}

#[derive(Debug)]
pub(crate) struct Menu {
    popup: menu::Menu<Command>,
    pub(crate) over_remote_servers: bool,
}

impl std::ops::Deref for Menu {
    type Target = menu::Menu<Command>;
    fn deref(&self) -> &Self::Target {
        &self.popup
    }
}

impl std::ops::DerefMut for Menu {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.popup
    }
}

impl Menu {
    pub(crate) fn new(items: Vec<Item>, position: Point<Pixels>) -> Self {
        Self {
            popup: menu::Menu::new(items, position),
            over_remote_servers: false,
        }
    }

    pub(crate) fn restores_removed_projects(&self) -> bool {
        self.items
            .iter()
            .filter_map(Item::submenu_items)
            .flatten()
            .any(|item| matches!(item.command(), Some(Command::RestoreRemovedProject(_))))
    }
}

impl menu::Host<Command> for AppModel {
    fn menu(&mut self) -> Option<&mut menu::Menu<Command>> {
        match &mut self.overlay {
            Some(Overlay::Menu(menu)) => Some(menu),
            _ => None,
        }
    }

    fn finish(&mut self, command: Option<Command>, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Some(command) => self.perform_menu(command, window, cx),
            None => self.dismiss_overlay(cx),
        }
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
            .items
            .iter()
            .any(|item| matches!(item.command(), Some(Command::Tab(..))));
        let layer = popup.render(
            self,
            if tab { 230.0 } else { 180.0 },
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
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(remote)
            .child(backdrop(cx))
            .child(layer)
            .into_any_element()
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn returns_focus_to(&self, _: &AppModel, _: &App) -> Option<FocusHandle> {
        self.returns_focus_to.as_ref()?.upgrade()
    }

    fn on_dismiss(&self, _: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        if self.over_remote_servers {
            Dismissal::Reopen(Overlay::RemoteServers)
        } else {
            Dismissal::Close
        }
    }
}

impl AppModel {
    #[allow(clippy::too_many_lines, reason = "Exhaustive menu command dispatch")]
    fn perform_menu(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let position = match &self.overlay {
            Some(Overlay::Menu(menu)) => menu.position,
            _ => gpui::point(self.metrics.scaled(8.0), self.metrics.scaled(40.0)),
        };
        self.dismiss_overlay(cx);
        match command {
            Command::Tab(id, action) => {
                use super::tab_menu::Action;
                match action {
                    Action::New(side) => self.new_tab_adjacent(id, side, cx),
                    Action::Rename => {
                        self.open_tab_editor(id, position, window, cx);
                        return;
                    }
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
                self.open_new_workspace_editor(project, position, window, cx);
                return;
            }
            Command::RenameWorkspace(id) => {
                self.open_workspace_editor(id, position, window, cx);
                return;
            }
            Command::DeleteWorkspace(id) => self.confirm_delete_workspace(id, cx),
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
            Command::SortProjects(order) => {
                self.appearance.sidebar_project_order = order;
                self.save_appearance(cx);
                cx.notify();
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
            Command::RemoveWorktree(id) => {
                self.git_request(id, muxy_protocol::GitAction::InspectRemoval, cx);
            }
            Command::ProjectLayouts(project) => {
                self.open_layout_picker(project, window, cx);
                return;
            }
            Command::ExistingSessions(project) => {
                self.open_session_picker(project, cx);
                return;
            }
            Command::DetachTerminal(pane) => self.detach_terminal(pane, cx),
            Command::MovePaneToTab(pane, project) => {
                self.move_pane_to_new_tab(pane, muxy_app_core::TabPlace::end(project), cx);
            }
            Command::MovePaneToWindow(pane) => self.move_pane_to_window(pane, None, None, cx),
            Command::FloatPane(pane) => {
                self.float_pane(pane, muxy_app_core::FloatScope::Project, cx);
            }
            Command::FloatScope(id, scope) => self.set_float_scope(id, scope, cx),
            Command::RestartWithProxy(pane, proxy) => self.restart_terminal(pane, proxy, cx),
            Command::ProxySettings => {
                self.open_proxy_popover(window, cx);
                return;
            }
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
                            pane.select_command_output(Some(position), cx);
                        }
                        _ => {}
                    });
                }
            }
            Command::CopyPath(id) => self.copy_project_path(id, cx),
            Command::RevealPath(id) => self.reveal_project(id, cx),
            Command::EditProject(id, field) => {
                self.open_project_editor(id, field, position, window, cx);
                return;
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
            Command::AddProject(server) => {
                self.open_project_picker_on(server, window, cx);
                return;
            }
            Command::RestoreRemovedProject(index) => {
                self.restore_removed_project(index, cx);
            }
            Command::RemoteServers(servers, action) => {
                self.perform_server_menu(servers, action, position, window, cx);
                return;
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
                self.open_extension_agent(crate::extensions::authoring::AgentTask::Create, cx);
                return;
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
            Command::BrowserInspect(pane) => {
                if let Some(view) = self.browser_view(pane)
                    && let Err(error) = view.read(cx).native.browser().open_devtools()
                {
                    self.fail(error.to_string(), cx);
                }
            }
        }
        self.focus_active(window, cx);
    }
}

fn palette_color(index: usize) -> Option<muxy_app_core::Color> {
    PROJECT_COLORS.get(index)?.1.parse().ok()
}
