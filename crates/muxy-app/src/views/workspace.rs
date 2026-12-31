use muxy_core::shortcuts::{ShortcutId, ShortcutSettings};
use muxy_ui::accessibility;
use muxy_ui::controls::ButtonKind;
use muxy_ui::empty_state;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, App, Context, FluentBuilder, Focusable, IntoElement, Render, Window, px,
};
use muxy_ui::shortcuts::{self, Binding};
use muxy_ui::{
    Align, ClickInfo, Cursor, Direction, FontFamily, Justify, Length, Paint, Sides, Space, Stack,
    TextStyle, tabs,
};

use super::{overlays, sidebar, status_bar, tab_strip, titlebar};
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::focus::Next;
use crate::model::tab_windows::Surface;
use crate::shortcuts::Registry;

pub(crate) mod commands;

muxy_ui::actions!(
    muxy,
    [
        OpenSettings,
        OpenAbout,
        ShowWelcomeTour,
        CheckForUpdates,
        MoveTabToNewWindow,
        MovePaneToNewTab,
        MovePaneToNewWindow,
        FloatPane,
        DockFloatingTerminal,
        ShowFloatingTerminalInAllProjects,
        ShowFloatingTerminalInItsProject,
        ToggleFloatingTerminals,
        InstallCommandLineTool,
        NewTab,
        ExistingTerminals,
        DetachTerminal,
        NewHomeTab,
        NewTabInProject,
        NewWorktree,
        SwitchWorktree,
        CloseTab,
        SplitRight,
        SplitDown,
        SplitLeft,
        SplitUp,
        CopySessionId,
        SwitchBranch,
        NewBranch,
        ShowGitChanges,
        CommitChanges,
        CreatePullRequest,
        ShowPullRequest,
        ShowProxySettings,
        ShowServerStatus,
        DismissNotice,
        RestartServer,
        FocusPaneLeft,
        FocusPaneRight,
        FocusPaneUp,
        FocusPaneDown,
        ToggleZoomPane,
        EqualizeSplits,
        ClosePane,
        NextTab,
        PreviousTab,
        PreviousProject,
        NextProject,
        AddProject,
        ToggleSidebar,
        FilterSidebar,
        ToggleAgentsPanel,
        ToggleAgentSessions,
        ToggleFullScreen,
        ToggleThemePicker,
        ToggleCommandPalette,
        ToggleComposer,
        EnhancePrompt,
        NavigateBack,
        NavigateForward,
        Quit,
        EndAllSessionsAndQuit,
        HideApp,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        OpenConfiguration,
        ReloadConfiguration,
        IncreaseFontSize,
        DecreaseFontSize,
        ScrollToBottom,
        Find,
        FindNext,
        FindPrevious,
        InsertPath,
        PreviousPrompt,
        NextPrompt,
        SelectCommandOutput,
        NewBrowserTab,
        BrowserFocusAddress,
        BrowserReload,
        BrowserBack,
        BrowserForward,
        BrowserZoomIn,
        BrowserZoomOut,
        BrowserZoomReset,
        BrowserCopyUrl,
        BrowserInspect,
        BrowserOpenExternally,
        CreateCustomCommand,
        CreateExtension,
        ManageExtensions,
        ShowTip,
        SwitchProject,
        SwitchWorkspace,
        ShowServers,
        ToggleStatusBar,
        ToggleTopBarButtons,
        OpenKeyboardShortcuts,
        RenameTab,
        ResetTabTitle,
        ShowTabMenu,
        ShowPaneMenu,
        ShowProjectMenu,
        ShowServersPopover,
        ToggleTabPin,
        CloseOtherTabs,
        CloseTabsToTheLeft,
        CloseTabsToTheRight,
        NewTabToTheLeft,
        NewTabToTheRight,
        MoveTabLeft,
        MoveTabRight,
        MoveTabToMainWindow,
        RenameProject,
        RemoveProject,
        CopyProjectPath,
        RevealProject,
        ApplyLayout,
        ToggleProjectFocus,
        ToggleWorktrees,
        HideWorktree,
        HiddenWorktrees,
        OpenProjectInDefaultApp,
        NewWorkspace,
        ResizePaneLeft,
        ResizePaneRight,
        ResizePaneUp,
        ResizePaneDown,
        FocusNextPane,
        FocusPreviousPane,
        ClearScreen,
        SelectAllInTerminal,
        ScrollToTop,
        ResetFontSize
    ]
);

#[derive(Clone, PartialEq, Debug, muxy_ui::Action)]
#[action(namespace = muxy, no_json)]
pub(crate) struct SelectTab {
    pub(crate) index: usize,
}

#[derive(Clone, PartialEq, Debug, muxy_ui::Action)]
#[action(namespace = muxy, no_json)]
pub(crate) struct SelectProject {
    pub(crate) index: usize,
}

pub(crate) fn bind_keys(keymap: &impl ShortcutSettings, cx: &mut App) {
    shortcuts::register(workspace_bindings(keymap), cx);
}

fn workspace_bindings(keymap: &impl ShortcutSettings) -> Vec<Binding> {
    let mut registry = Registry::new(keymap);
    commands::bind_shortcuts(&mut registry);
    registry.register(ShortcutId::ComposerSubmit, &super::composer::Submit);
    registry.register(ShortcutId::ComposerInsert, &super::composer::Insert);
    registry.register(ShortcutId::ComposerClose, &super::composer::Close);
    for (index, id) in ShortcutId::TABS.into_iter().enumerate() {
        registry.register(id, &SelectTab { index });
    }
    for (index, id) in ShortcutId::PROJECTS.into_iter().enumerate() {
        registry.register(id, &SelectProject { index });
    }
    registry.register(ShortcutId::Copy, &muxy_ui::text_input::Copy);
    registry.register(ShortcutId::Paste, &muxy_ui::text_input::Paste);
    registry.register_ui();
    super::terminal::pane::register_shortcuts(&mut registry);
    super::settings::register_shortcuts(&mut registry);
    registry.into_bindings()
}

impl AppModel {
    fn detach_active_terminal(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_none()
            && let Some(pane) = self.active_pane()
        {
            self.detach_terminal(pane, cx);
        }
    }

    fn existing_terminals(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.dialogs.is_open()
            && let Some(project) = self.state.current_project_id()
        {
            self.open_session_picker(project, cx);
        }
    }

    fn find_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        if let Some(view) = self.active_browser() {
            view.update(cx, |view, cx| view.open_find(window, cx));
            return;
        }
        if let Some(pane) = self.active_pane().and_then(|id| self.terminal(&id)) {
            pane.view.update(cx, |pane, cx| {
                pane.open_find(&self.theme, self.metrics, window, cx);
            });
        }
    }

    fn step_find(&mut self, previous: bool, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        if let Some(view) = self.active_browser() {
            view.update(cx, |view, cx| view.step_find(previous, cx));
            return;
        }
        if let Some(pane) = self.active_pane().and_then(|id| self.terminal(&id)) {
            pane.view
                .update(cx, |pane, cx| pane.step_find(previous, cx));
        }
    }
    fn prompt_action(&mut self, previous: Option<bool>, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.dialogs.is_open() {
            return;
        }
        if let Some(pane) = self.active_pane().and_then(|id| self.terminal(&id)) {
            pane.view.update(cx, |pane, cx| match previous {
                Some(previous) => pane.jump_prompt(previous, cx),
                None => pane.select_command_output(None, cx),
            });
        }
    }
    fn zoom_terminal(&mut self, delta: f32, cx: &mut Context<Self>) {
        if let Some(pane) = self.active_pane().and_then(|pane| self.terminal(&pane)) {
            pane.view.update(cx, |pane, cx| {
                pane.terminal.zoom(delta);
                cx.notify();
            });
        }
    }

    pub(crate) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let widened = self.sidebar_wide() && !self.appearance.sidebar_expanded;
        if self.sidebar_filter.is_open() {
            let peeking = self.sidebar_peek_open();
            self.close_sidebar_filter(cx);
            if peeking {
                self.dismiss_sidebar_peek(cx);
                self.focus_active(window, cx);
                return;
            }
            if widened && !self.appearance.sidebar_auto_hide {
                self.focus_active(window, cx);
                return;
            }
        }
        if !self.appearance.sidebar_auto_hide {
            self.flip_sidebar(window, cx);
            return;
        }
        if !self.sidebar_auto_hides() {
            self.appearance.sidebar_expanded = true;
            self.save_appearance(cx);
        }
        self.dismiss_overlay(cx);
        self.toggle_sidebar_peek(cx);
    }

    fn flip_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.appearance.sidebar_expanded = !self.appearance.sidebar_expanded;
        self.save_appearance(cx);
        self.dismiss_overlay(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(crate) fn leave_keyboard_on_terminal(&mut self, window: &mut Window, cx: &mut App) {
        let composing = self
            .composer
            .view
            .as_ref()
            .is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx));
        if self.coverage().modal() || composing {
            return;
        }
        let Some(pane) = self
            .key_float()
            .and_then(|id| self.state.tab_window(id)?.2.active_pane())
            .or_else(|| self.main_active_pane())
            .and_then(|id| self.grids.get(&id))
        else {
            return;
        };
        if !pane.view.read(cx).focus.contains_focused(window, cx) {
            self.blur_webviews(cx);
            pane.focus(window, cx);
        }
    }

    pub(crate) fn focus_active(&self, window: &mut Window, cx: &mut App) {
        if let Some(view) = self.active_pane().and_then(|id| self.browser_view(id)) {
            let focus = view.read(cx).focus.clone();
            if !focus.contains_focused(window, cx) {
                self.blur_webviews(cx);
                focus.focus(window, cx);
                view.read(cx).native.focus();
            }
            return;
        }
        self.blur_webviews(cx);
        if self
            .active_pane()
            .is_some_and(|pane| self.state.is_settings_pane(pane))
            && let Some(settings) = &self.settings_tab
        {
            settings.root.update(cx, |root, cx| root.focus(window, cx));
            return;
        }
        if let Some(surface) = self
            .active_pane()
            .and_then(|id| self.webviews.panes.get(&id))
        {
            surface.view.read(cx).focus.clone().focus(window, cx);
            surface.view.read(cx).native.focus();
            return;
        }
        if let Some(pane) = self.active_pane().and_then(|id| self.grids.get(&id)) {
            pane.focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
    }
}

pub(crate) fn action_handlers(style: &muxy_ui::Style, cx: &mut Context<AppModel>) -> Stack {
    commands::action_handlers(style, cx)
        .key_context(crate::shortcuts::WORKSPACE)
        .on_modifiers_changed(cx.listener(
            |model, event: &runtime::ModifiersChangedEvent, _, cx| {
                model.update_shortcut_hints(event.modifiers, cx);
            },
        ))
        .on_action(cx.listener(
            |model, action: &crate::model::extensions::RunCommand, window, cx| {
                model.run_extension_command(&action.owner, &action.command, window, cx);
            },
        ))
        .on_action(cx.listener(
            |model, action: &crate::model::commands::RunCustomCommand, _, cx| {
                model.run_custom_command(&action.id, model.active_pane(), cx);
            },
        ))
        .on_press(
            runtime::MouseButton::Navigate(runtime::NavigationDirection::Back),
            cx.listener(|model, _, _, cx| model.navigate(false, cx)),
        )
        .on_press(
            runtime::MouseButton::Navigate(runtime::NavigationDirection::Forward),
            cx.listener(|model, _, _, cx| model.navigate(true, cx)),
        )
        .on_action(cx.listener(|model, action: &SelectProject, _, cx| {
            if let Some(project) = model.numbered_projects(cx).get(action.index).copied() {
                model.show_main_window(cx);
                model.open_listed_project(project.target, cx);
            }
        }))
        .on_action(cx.listener(|model, action: &SelectTab, _, cx| {
            if model.surface() != Surface::Main {
                return;
            }
            if let Some(tab) = model.navigation_tabs(cx).get(action.index) {
                model.select_tab(*tab, cx);
            }
        }))
        .on_action(cx.listener(titlebar::begin_window_move))
}

impl AppModel {
    pub(crate) fn sync_pane_focus(&mut self, cx: &mut Context<Self>) {
        self.acknowledge_focused_activity(cx);
        let active = self.active_pane();
        if let Some(active) = active {
            self.set_pane_completed(active, false);
        }
        let zoomed: Vec<_> = self
            .visible_tabs()
            .into_iter()
            .filter_map(|tab| self.tab(tab)?.zoomed)
            .collect();
        let coverage = self.coverage();
        if coverage.modal() {
            self.split_resize.end();
        }
        let key_float = self.key_float();
        let focused: Vec<_> = self
            .state
            .tab_windows()
            .filter(|(_, _, window)| !window.is_floating() || key_float == Some(window.id))
            .filter_map(|(_, _, window)| window.active_pane())
            .chain(self.main_active_pane().filter(|_| key_float.is_none()))
            .collect();
        for (id, pane) in &self.grids {
            if self.is_quick_terminal(*id) {
                continue;
            }
            pane.view.update(cx, |pane, cx| {
                pane.set_focused(focused.contains(id), cx);
                let radius = if zoomed.contains(id) {
                    (self.metrics.radius_lg() - px(1.0)).max(px(0.0))
                } else {
                    px(0.0)
                };
                let below_header = self.appearance.pane_headers && !self.header_above_frame(*id);
                if pane.corner_radius != radius || pane.below_header != below_header {
                    pane.corner_radius = radius;
                    pane.below_header = below_header;
                    cx.notify();
                }
                pane.set_native_visible(!coverage.hides_terminal_scroll(), cx);
            });
        }
    }
}

impl AppModel {
    fn prepare_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _span = crate::profiler::span(crate::profiler::Metric::WorkspacePrepare);
        let overlay = self.overlay.is_some();
        let elsewhere = self.tab_windows.key_window().is_some() && !overlay;
        if elsewhere && self.focus_owner.wants_active_pane() {
            self.focus_owner.settle();
            if let Some(id) = self.tab_windows.key_window() {
                self.tab_windows.request_focus(id);
                cx.notify();
            }
        }
        if !overlay {
            self.focus_owner.note_origin(window, cx);
        }
        match self.focus_owner.take(overlay) {
            Some(Next::Element(focus)) => focus.focus(window, cx),
            Some(Next::ActivePane) => self.focus_active(window, cx),
            None if !overlay && self.active_pane().is_none() && window.focused(cx).is_none() => {
                self.focus_active(window, cx);
            }
            None => {}
        }
        self.hold_onboarding_focus(window, cx);
        let modal = self.coverage().modal();
        if modal && self.window_can_move() {
            self.cancel_tab_and_layout_drags(cx);
        } else if modal {
            self.cancel_titlebar_drag(cx);
        }
        if !self.sidebar_docks_expanded() || modal {
            self.finish_sidebar_resize(cx);
        }
        if !self.sidebar_auto_hides() {
            self.reset_sidebar_peek();
        }
        self.settle_sidebar_filter(window, cx);
        self.note_window_hover(window.is_window_hovered(), cx);
        let pending = self.tab_drag.pending();
        self.tab_drag
            .cancel_unavailable(self.state.current_project(), false);
        if pending && !self.tab_drag.pending() {
            cx.notify();
        }
        self.validate_layout_drag(cx);
        self.settle_move(cx);
        self.sync_recent_projects(cx);
        let here = window.window_handle().window_id();
        self.layout_drag.geometry.clear(here);
        self.move_drag.zones.note_window(window);
        self.move_drag
            .zones
            .clear(here, super::move_drag::Owner::Strip);
        if self.sidebar_panel_width() <= 0.0 || self.extension_sidebar_active() {
            self.move_drag
                .zones
                .clear(here, super::move_drag::Owner::Sidebar);
        }
        self.tab_drag.clear_bounds();
    }
}

impl Render for AppModel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawing(Surface::Main, |model| model.render_workspace(window, cx))
    }
}

impl AppModel {
    #[allow(clippy::too_many_lines, reason = "One workspace layout")]
    fn render_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> runtime::AnyElement {
        let _span = crate::profiler::span(crate::profiler::Metric::WorkspaceRender);
        self.metrics.apply_to_window(window);
        #[cfg(target_os = "macos")]
        self.sync_traffic_lights(window);
        self.sync_floating_stack(cx);
        {
            let _span = crate::profiler::span(crate::profiler::Metric::WorkspaceSyncWebviews);
            self.sync_webviews(window, cx);
        }
        self.ensure_settings_tab(window, cx);
        self.prepare_workspace(window, cx);
        self.sync_project_logos(window, cx);
        self.sync_project_icons(cx);
        #[cfg(all(target_os = "macos", not(test)))]
        self.sync_background_effects(window, cx);
        self.sync_toast(cx);
        self.sync_window_accessibility(window, cx);
        let floats = super::floating_tab::cards(self, window, cx);
        self.sync_float_focus(window, cx);
        self.top_bar_compact.set(false);
        let actions = (!self.main_top_bar_hidden()).then(|| {
            let room = tab_strip::actions_room(self, self.sidebar_width(), window);
            titlebar::actions(self, window, cx, room)
        });
        #[cfg(not(target_os = "macos"))]
        if let Some((_, width)) = &actions {
            self.fit_sidebar_to_window(window, *width, cx);
        }

        let sidebar_width = self.sidebar_width();
        let header = actions.map(|actions| {
            if self.tabs_in_top_row() {
                tab_strip::tab_strip(self, sidebar_width, window, actions, cx)
            } else {
                group_titlebar(self, sidebar_width, actions.0)
            }
        });
        let content = super::splits::render(self, window, cx).unwrap_or_else(|| empty(self, cx));
        let content = self.webview_panel_content(content, window, cx);
        let content = super::agents_panel::right_panel_content(content, self, window, cx);
        let content = super::agent_sessions::panel_content(content, self, window, cx);
        let content = self.composer_content(content, window, cx);
        let content = super::rail::content(content, self, cx);
        let workspace = action_handlers(&self.style(), cx)
            .when_some(self.split_resize.cursor(window), Stack::window_cursor)
            .on_press_capture(cx.listener(|model, _, _, cx| {
                model.enter_main_unless_overlay(cx);
            }))
            .capture_key_down(cx.listener(|model, event, window, cx| {
                model.enter_main_unless_overlay(cx);
                model.cancel_drag_on_escape(event, window, cx);
            }))
            .track_focus(&self.focus)
            .relative()
            .fill()
            .text_paint(Paint::Fg)
            .text_style(TextStyle::default().family(FontFamily::Ui))
            .text_style(TextStyle::default().line_height(Length::relative(1.2)))
            .when(sidebar_width > 0.0, |body| {
                body.child(self.cached_sidebar())
            })
            .child(
                Stack::new(&self.style())
                    .direction(Direction::Column)
                    .flexible()
                    .min_width(Length::ZERO)
                    .min_height(Length::ZERO)
                    .when_some(header, |column, header| {
                        column.child(
                            Stack::new(&self.style())
                                .direction(Direction::Column)
                                .fixed()
                                .background(Paint::Bg)
                                .map(|column| {
                                    titlebar::top_corners(
                                        column,
                                        window,
                                        sidebar_width <= 0.0,
                                        true,
                                    )
                                })
                                .child(header)
                                .child(
                                    Stack::block(&self.style())
                                        .height(Length::px(1.0))
                                        .fixed()
                                        .background(Paint::Border),
                                ),
                        )
                    })
                    .child(
                        Stack::block(&self.style())
                            .test_selector(|| "workspace-content".into())
                            .flexible()
                            .min_height(Length::ZERO)
                            .clip(true)
                            .child(content),
                    )
                    .when(self.appearance.status_bar_visible, |column| {
                        column.child(status_bar::status_bar(self, cx))
                    })
                    .when(
                        !self.appearance.status_bar_visible && self.status_popover_open(),
                        |column| column.child(muxy_ui::unseen(status_bar::status_bar(self, cx))),
                    ),
            )
            .child(sidebar_divider(self, sidebar_width))
            .child(titlebar::navigation(self, sidebar_width, window, cx))
            .when(self.sidebar_docks_expanded(), |body| {
                body.child(sidebar::resize_handle(self, cx))
            })
            .when(self.sidebar_resize.is_some(), |body| {
                body.child(
                    Stack::block(&self.style())
                        .absolute()
                        .inset(Sides::ALL, Length::ZERO)
                        .cursor(Cursor::ResizeLeftRight)
                        .occlude(true),
                )
            })
            .child(super::floating::layer(self, floats, window, cx))
            .children(sidebar::island(self, window, cx))
            .child(super::move_drag::pane_input(self, cx))
            .children(super::move_drag::overlay(self, window, cx))
            .child(self.floating_composer(window, cx))
            .children(super::tips::toast(self, window, cx))
            .children(super::banners::render(self, window, cx))
            .when(
                self.settings_picker_open() && self.overlay.is_none(),
                |body| {
                    body.children(self.settings_tab.as_ref().map(|settings| {
                        titlebar::overlay(&self.style(), settings.overlay.clone(), window)
                    }))
                },
            )
            .when(self.tab_windows.overlay == Surface::Main, |body| {
                body.child(titlebar::overlay(
                    &self.style(),
                    overlays::layer(self, window, cx),
                    window,
                ))
            })
            .child(self.apply_webview_regions(cx));
        #[cfg(target_os = "linux")]
        let workspace = titlebar::frame::render(
            workspace,
            &self.style(),
            (sidebar_width > 0.0).then_some((px(sidebar_width), self.sidebar_background())),
            matches!(self.overlay, Some(overlays::Overlay::Onboarding))
                .then(|| muxy_ui::popover::modal_backdrop(&self.theme).a),
            window,
        );
        crate::profiler::workspace(workspace).into_any_element()
    }
}

fn sidebar_divider(model: &AppModel, sidebar_width: f32) -> Stack {
    let top = if sidebar_width >= titlebar::navigation_width(model) {
        0.0
    } else {
        f32::from(model.metrics.title_bar_height())
    };
    Stack::block(&model.style())
        .absolute()
        .top(Length::px(top))
        .bottom(Length::ZERO)
        .left(Length::px(sidebar_width - 1.0))
        .width(Length::px(1.0))
        .background(Paint::Border)
}

fn group_titlebar(model: &AppModel, sidebar_width: f32, actions: Stack) -> runtime::AnyElement {
    let project = model.state.current_project();
    titlebar::background(&model.style(), "project-titlebar")
        .align(Align::Center)
        .fixed()
        .height(Length::scaled(32.0))
        .padding_on(
            Sides::LEFT,
            Space::px(
                (titlebar::navigation_width(model) - sidebar_width).max(0.0)
                    + f32::from(model.metrics.scaled(12.0)),
            ),
        )
        .child(
            tabs::title(
                &model.style(),
                project.map_or_else(String::new, |project| project.name.clone()),
            )
            .test_selector(|| "project-title".into())
            .flexible()
            .text_paint(Paint::FgMuted),
        )
        .child(actions)
        .into_any_element()
}

fn empty(model: &AppModel, cx: &mut Context<AppModel>) -> runtime::AnyElement {
    let style = &model.style();
    let (title, detail, actions) = match model.state.current_project() {
        Some(project) if project.status() == muxy_app_core::ProjectStatus::Missing => (
            tr!("Project folder is missing"),
            tr!("This project’s folder could not be found. Remove the project to clear its tabs."),
            remove_project_button(project.id, model, cx)
                .into_iter()
                .collect(),
        ),
        None => (
            tr!("No projects"),
            tr!("Add a project or open a terminal in your home folder."),
            vec![
                empty_button(
                    "empty-add-project",
                    &tr!("Add Project"),
                    ShortcutId::AddProject,
                    ButtonKind::Primary,
                    model,
                    cx.listener(|model, _, window, cx| model.open_project_picker(window, cx)),
                ),
                empty_button(
                    "empty-new-home-tab",
                    &tr!("New Home Tab"),
                    ShortcutId::NewHomeTab,
                    ButtonKind::Secondary,
                    model,
                    cx.listener(|model, _, _, cx| {
                        model.new_home_tab(muxy_app_core::ServerId::local(), cx);
                    }),
                ),
            ],
        ),
        Some(project) => (
            tr!("No tabs in %@", &project.name),
            tr!("Open a new terminal tab to start working in this project."),
            vec![empty_button(
                "empty-new-tab",
                &tr!("New Tab"),
                ShortcutId::NewTab,
                ButtonKind::Primary,
                model,
                cx.listener(|model, _, _, cx| model.new_tab(cx)),
            )],
        ),
    };
    Stack::new(style)
        .direction(Direction::Column)
        .relative()
        .background(Paint::Bg)
        .fill()
        .when(model.main_top_bar_hidden(), |page| {
            page.child(
                titlebar::background(style, "empty-titlebar")
                    .absolute()
                    .top(Length::ZERO)
                    .left(Length::ZERO)
                    .right(Length::ZERO)
                    .height(Length::scaled(32.0)),
            )
        })
        .align(Align::Center)
        .justify(Justify::Center)
        .child(empty_state::message(
            style,
            Icon::Window,
            accessibility::label("empty-title", title),
            accessibility::label("empty-detail", detail),
            actions,
        ))
        .into_any_element()
}

fn remove_project_button(
    id: muxy_app_core::ProjectId,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Option<runtime::AnyElement> {
    (!model.state.server_requires_project(id)).then(|| {
        empty_button(
            "empty-remove-project",
            &tr!("Remove Project"),
            ShortcutId::RemoveProject,
            ButtonKind::Secondary,
            model,
            cx.listener(move |model, _, _, cx| model.confirm_remove_project(id, cx)),
        )
    })
}

fn empty_button(
    id: &'static str,
    label: &str,
    shortcut: ShortcutId,
    kind: ButtonKind,
    model: &AppModel,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> runtime::AnyElement {
    empty_state::action(
        &model.style(),
        id,
        label,
        kind,
        model
            .settings
            .keymap
            .chord(shortcut)
            .map(ToString::to_string),
        on_click,
    )
    .test_selector(move || id.into())
    .into_any_element()
}
