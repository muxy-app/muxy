mod active;
mod adoption;
pub(crate) mod agent_sessions;
pub(crate) mod agents_panel;
pub(crate) mod ai;
mod background;
pub(crate) mod banners;
pub(crate) mod browsers;
pub(crate) mod capabilities;
mod catalog;
mod client_access;
mod close_check;
pub(crate) mod commands;
mod composer;
mod coverage;
mod diagnostics;
pub(crate) mod dialogs;
pub(crate) mod extensions;
pub(crate) mod floating;
pub(crate) mod focus;
pub(crate) mod git;
mod insert_path;
mod language;
mod layout;
mod links;
mod menu_bar;
pub(crate) mod onboarding;
mod pairing;
mod recent;
pub(crate) use pairing::{PairField, PairingForm};
mod pane_runtime;
pub(crate) mod preferences;
pub(crate) mod project_apps;
mod project_folder;
pub(crate) mod project_icons;
pub(crate) mod project_layouts;
pub(crate) mod proxy;
pub(crate) mod quick_terminal;
mod reconnect;
pub(crate) mod remote_files;
mod remote_servers;
mod remote_updates;
mod saves;
pub(crate) use remote_servers::{
    ConnectionTest, FormError, Install, PendingRemote, RemoteIntent, RemoteServer, ServerField,
    ServerFields, by_group, join_destination, released_version, split_destination,
};
pub(crate) use remote_updates::Outdated;
mod server_groups;
mod server_status;
mod servers;
mod shortcut_conflicts;
pub(crate) use server_status::ServerStatus;
mod session_links;
pub(crate) mod sidebar_peek;
pub(crate) mod tab_list;
pub(crate) mod tab_windows;
mod tabs;
mod terminal_areas;
pub(crate) mod tips;
mod updates;
pub(crate) use updates::UpdateAction;
mod webviews;
mod window_accessibility;
mod workspaces;
mod worktrees;
pub(crate) use worktrees::removes_worktree;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use muxy_app_core::terminal::{HistoryRequest, SearchRequest};
use muxy_app_core::{
    AppState, Direction, PaneContent, PaneId, ProjectId, ProjectStatus, ServerId, TabId,
    WindowBounds, restore,
};
use muxy_client::ClientEvent;
use muxy_desktop_core::picker::search::SearchService;
use muxy_protocol::{ExitReason, ProgressState, SessionId, SessionInfo, Size};
use muxy_ui::runtime::{
    self, AppContext, Context, Entity, FocusHandle, Subscription, Task, Window,
};
use muxy_ui::task::{after, each};

use crate::boot::{Boot, CloseCheckId, Update, Work, failed_exit, missing_session};
use crate::l10n::tr;
use crate::navigation::{Location, Step};
use crate::views::overlays::Overlay;
use crate::views::project_picker::PendingFolder;
use crate::views::terminal::colors::Palette;
use crate::views::terminal::pane::{PaneEvent, PaneState, Screen, TerminalPane};
use close_check::CloseCheck;
use muxy_ui::theme::{Metrics, Theme};

pub(crate) struct PaneView {
    pub(crate) view: Entity<TerminalPane>,
    _subscription: Subscription,
}

impl PaneView {
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut runtime::App) {
        self.view.read(cx).focus.clone().focus(window, cx);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ConnectionState {
    Connecting,
    Ready,
    Disconnected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Quitting {
    Idle,
    Preserve,
    EndAll,
    Update,
}

struct CloseRequest {
    tab: TabId,
    tabs: Vec<TabId>,
    panes: Vec<PaneId>,
    ending: Vec<(PaneId, ServerId, SessionId)>,
    checking: usize,
    busy: Vec<(PaneId, String)>,
    whole_tab: bool,
    behavior: muxy_app_core::settings::CloseBehavior,
    restart: Option<bool>,
    dialog: Option<dialogs::DialogId>,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent window state flags"
)]
pub(crate) struct AppModel {
    pub(crate) extensions: extensions::Runtime,
    pub(crate) hovered_row: Option<crate::views::sidebar::filter::ListRow>,
    pub(crate) sidebar_view: Entity<crate::views::cached::CachedView<Self>>,
    pub(crate) webviews: webviews::Webviews,
    pub(crate) browsers: browsers::Browsers,
    pub(crate) panels: muxy_ui::panel::PanelHost,
    pub(crate) floating: floating::Floating,
    pub(crate) composer: composer::ComposerRuntime,
    pub(crate) git: git::GitState,
    pub(crate) ai: ai::Runtime,
    pub(crate) servers: servers::Servers,
    pub(crate) proxy: proxy::ProxyState,
    project_layouts: project_layouts::ProjectLayouts,
    pub(crate) project_apps: project_apps::ProjectApps,
    pub(crate) existing_sessions: crate::views::session_picker::ExistingSessions,
    pub(crate) quick: quick_terminal::QuickTerminalRuntime,
    pub(crate) window: runtime::AnyWindowHandle,
    pub(crate) state: AppState,
    pub(crate) grids: HashMap<PaneId, PaneView>,
    folder_requests: u64,
    pub(crate) error: Option<String>,
    error_detail: Option<String>,
    error_serial: u64,
    errors_raised: u64,
    error_outage: bool,
    kept_problems: Vec<banners::KeptProblem>,
    problem_serial: u64,
    pub(crate) notice: Option<String>,
    notice_body: Option<String>,
    notice_kind: muxy_ui::toast::ToastKind,
    notice_serial: u64,
    notice_hovered: bool,
    pub(crate) focus: FocusHandle,
    pub(crate) appearance: muxy_app_core::settings::Appearance,
    pub(crate) settings: muxy_app_core::settings::Settings,
    terminal: muxy_app_core::settings::TerminalSettings,
    server_preferences: preferences::ServerPreferences,
    client_access: client_access::ClientAccess,
    server_probe: Option<(String, ConnectionTest)>,
    server_probe_generation: u64,
    pub(crate) pairing: pairing::Pairing,
    server_anchor: muxy_ui::popover::PopoverAnchor,
    pub(crate) remote_anchor: muxy_ui::popover::PopoverAnchor,
    pub(crate) remote_popover: crate::views::remote_servers::PopoverKeys,
    pub(crate) extensions_anchor: muxy_ui::popover::PopoverAnchor,
    pub(crate) host_filter_anchor: muxy_ui::popover::PopoverAnchor,
    pub(crate) status_more_anchor: muxy_ui::popover::PopoverAnchor,
    pub(crate) new_tab_anchor: muxy_ui::popover::PopoverAnchor,
    pub(crate) top_bar_menu: crate::views::top_bar_menu::TopBarMenu,
    pub(crate) truncations: crate::views::truncation::Truncations,
    pub(crate) top_bar_compact: std::cell::Cell<bool>,
    pub(crate) tab_strips: crate::views::tab_strip::TabStrips,
    pub(crate) sidebar_filter: crate::views::sidebar::filter::SidebarFilter,
    pub(crate) remote_selection: Vec<ServerId>,
    pub(crate) remote_selection_anchor: Option<ServerId>,
    pub(crate) servers_page: crate::views::servers_page::ServersPage,
    pub(crate) pending_remote: Option<PendingRemote>,
    pub(crate) pending_folders: Vec<PendingFolder>,
    session_links: session_links::SessionLinks,
    pub(crate) remote_links: remote_files::RemoteLinks,
    pub(crate) tips: tips::Tips,
    pub(crate) onboarding: onboarding::Onboarding,
    pub(crate) settings_tab: Option<preferences::SettingsTabState>,
    pane_runtime: HashMap<PaneId, pane_runtime::PaneRuntime>,
    terminal_preview: Option<preferences::TerminalPreview>,
    terminal_background: preferences::TerminalBackground,
    pub(crate) theme: Rc<Theme>,
    pub(crate) themes: crate::theme::Catalog,
    pub(crate) metrics: Metrics,
    #[cfg(target_os = "macos")]
    traffic_lights: Option<runtime::Point<runtime::Pixels>>,
    pub(crate) palette: Palette,
    pub(crate) dark: bool,
    pub(crate) overlay: Option<Overlay>,
    pub(crate) overlay_focus: FocusHandle,
    pub(crate) focus_owner: focus::FocusOwner,
    pub(crate) split_resize: crate::views::splits::SplitResizeState,
    pub(crate) sidebar_resize: Option<crate::views::sidebar::SidebarResize>,
    pub(crate) sidebar_peek: sidebar_peek::SidebarPeek,
    #[cfg(not(target_os = "macos"))]
    pub(crate) sidebar_available_width: runtime::Pixels,
    pub(crate) agent_sessions: agent_sessions::AgentSessions,
    pub(crate) agents_panel: agents_panel::AgentsPanel,
    pub(crate) tab_drag: crate::views::tab_strip::TabDragState,
    pub(crate) tab_windows: tab_windows::TabWindows,
    pub(crate) move_drag: crate::views::move_drag::MoveDragState,
    pub(crate) layout_drag: crate::views::splits::drag::LayoutDragState,
    pub(crate) project_icons: project_icons::ProjectIcons,
    pub(crate) project_logo_task: Option<Task<()>>,
    pub(crate) project_logos: crate::views::project_editor::logo::Cache,
    pub(crate) expanded_worktrees: HashSet<ProjectId>,
    settled_project: Option<ProjectId>,
    pub(crate) shown_selection: Option<(ProjectId, Option<TabId>)>,
    pub(crate) shortcut_hints: crate::views::shortcut_hints::ShortcutHints,
    pub(crate) list_drag: crate::views::tab_sidebar::drag::ListDrag,
    pub(crate) main_content: Rc<std::cell::Cell<Option<runtime::Bounds<runtime::Pixels>>>>,
    #[cfg(target_os = "macos")]
    pub(crate) window_drag: Option<muxy_ui::window_drag::WindowDrag>,
    #[cfg(test)]
    pub(crate) window_moves_begun: usize,
    pub(crate) picker_search: SearchService,
    pub(crate) navigation: crate::navigation::Navigation,
    pub(crate) configuration_error: Option<String>,
    dismissed_banners: [Option<String>; 2],
    pub(crate) problem_toasts: Vec<banners::Toast>,
    pub(crate) notice_toast: Option<banners::Toast>,
    pub(crate) toast_covers: banners::Covers,
    problem_task: Option<Task<()>>,
    notice_task: Option<Task<()>>,
    language_task: Option<Task<()>>,
    path: PathBuf,
    terminal_areas: HashMap<Option<muxy_app_core::TabWindowId>, Size>,
    deferred_save: Option<Task<()>>,
    saves: saves::Saves,
    webview_shortcuts: Option<Rc<Vec<runtime::Keystroke>>>,
    pub(crate) spinners: crate::views::tab_activity::Spinners,
    pending: HashMap<PaneId, ServerId>,
    detached_pending: HashSet<PaneId>,
    pending_close: Option<CloseCheckId>,
    close_request: Option<CloseRequest>,
    pub(crate) dialogs: dialogs::Dialogs,
    pub(crate) fresh_launch: bool,
    pub(crate) window_active: bool,
    window_accessibility: window_accessibility::WindowAccessibility,
    notifications: muxy_ui::notifications::Notifications,
    menu_bar: muxy_ui::menu_bar::MenuBar,
    menu_bar_state: Option<muxy_ui::menu_bar::State>,
    pub(crate) capabilities: muxy_core::capability::Capabilities,
    flushing: HashSet<ServerId>,
    quitting: Quitting,
    updates: updates::Updater,
    _events: Task<()>,
    _appearance: Subscription,
    _bounds: Subscription,
    _activation: Subscription,
    _changes: Subscription,
    _quit: Subscription,
}

impl AppModel {
    pub(crate) fn terminal(&self, id: &PaneId) -> Option<&PaneView> {
        self.grids.get(id)
    }

    pub(crate) fn style(&self) -> muxy_ui::Style {
        muxy_ui::Style::new(self.theme.clone(), self.metrics)
    }

    pub(crate) fn dialog_parent(
        &self,
        window: runtime::AnyWindowHandle,
    ) -> muxy_ui::dialog::Parent {
        muxy_ui::dialog::Parent::new(window, self.style())
    }

    pub(crate) fn refresh_theme(&mut self, cx: &mut Context<Self>) {
        self.refresh_metrics();
        let previous_colors = self.palette.terminal_colors();
        let (theme, palette) = self
            .themes
            .resolve(self.appearance.theme(self.dark), self.dark);
        self.theme = theme;
        self.palette = palette.with_options(&self.terminal.options);
        if previous_colors != self.palette.terminal_colors() {
            for server in self.servers.ids() {
                if self.ready(server) {
                    self.send(server, Work::Colors(self.palette.terminal_colors()), cx);
                }
            }
        }
        for (id, pane) in &self.grids {
            if self.is_quick_terminal(*id) {
                continue;
            }
            pane.view.update(cx, |pane, cx| {
                pane.set_palette(&self.palette);
                pane.update_find_appearance(&self.theme, self.metrics, cx);
                pane.update_insert_path_appearance(&self.theme, self.metrics, cx);
                cx.notify();
            });
        }
        self.refresh_quick_terminal(cx);
        self.sync_sidebar_filter_style(cx);
        if let Some(input) = self.agent_sessions.input.as_ref() {
            input.update(cx, |input, cx| {
                input.set_style(
                    muxy_ui::text_input::InputStyle::compact(&self.theme, &self.metrics),
                    cx,
                );
            });
        }
        for input in [
            self.servers_page.search_input(),
            self.servers_page.port_input(),
        ]
        .into_iter()
        .flatten()
        {
            input.update(cx, |input, cx| {
                input.set_style(
                    muxy_ui::controls::ControlSize::Medium.input_style(&self.style()),
                    cx,
                );
            });
        }
        if let Some(view) = &self.composer.view {
            view.update(cx, |view, cx| {
                view.appearance(self.theme.clone(), self.metrics, cx);
            });
        }
        self.sync_preferences(cx);
        if let Some(Overlay::ExtensionAgent(open)) = &self.overlay {
            let (theme, metrics) = (self.theme.clone(), self.metrics);
            open.picker
                .update(cx, |picker, cx| picker.set_appearance(theme, metrics, cx));
        }
        if let Some(Overlay::NewTab(open)) = &self.overlay {
            let (theme, metrics) = (self.theme.clone(), self.metrics);
            open.picker
                .update(cx, |picker, cx| picker.set_appearance(theme, metrics, cx));
        }
        if let Some(Overlay::FileOpener(open)) = &self.overlay {
            open.picker.update(cx, |picker, cx| {
                picker.set_appearance(self.theme.clone(), self.metrics, cx);
            });
        }
        if let Some(Overlay::Commands(open)) = &self.overlay {
            let active = self
                .themes
                .active_name(self.appearance.theme(open.dark), open.dark);
            open.picker.update(cx, |palette, cx| {
                palette.set_appearance(self.theme.clone(), self.metrics, cx);
                if palette.is_page(crate::views::theme_picker::PAGE_ID) {
                    palette.set_current(&active, cx);
                }
            });
        }
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn sync_traffic_lights(&mut self, window: &Window) {
        let position =
            crate::views::titlebar::traffic_light_position(self.metrics, window.scale_factor());
        if self.traffic_lights != Some(position) {
            window.set_traffic_light_position(position);
            self.traffic_lights = Some(position);
        }
    }

    fn refresh_metrics(&mut self) {
        let metrics = Metrics::new(self.appearance.interface_size.multiplier());
        if metrics == self.metrics {
            return;
        }
        self.metrics = metrics;
        self.agent_sessions.list.remeasure();
        self.servers_page.set_metrics(metrics);
    }

    pub(crate) fn reload_configuration(&mut self, cx: &mut Context<Self>) {
        if self.terminal_preview.is_some() {
            return;
        }
        let result = muxy_app_core::settings::TerminalSettings::load_native(
            &self.path.with_file_name("terminal.toml"),
        )
        .and_then(|terminal| {
            self.settings.validate_command_shortcuts(&terminal)?;
            Ok(terminal)
        });
        match result {
            Ok(terminal) => self.adopt_terminal(terminal, cx),
            Err(error) => self.configuration_failed(&error.to_string(), cx),
        }
    }

    pub(crate) fn configuration_failed(&mut self, error: &str, cx: &mut Context<Self>) {
        self.set_configuration_error(Some(
            tr!("Could not reload configuration: %@", error).to_string(),
        ));
        cx.notify();
    }

    pub(crate) fn adopt_terminal(
        &mut self,
        terminal: muxy_app_core::settings::TerminalSettings,
        cx: &mut Context<Self>,
    ) {
        let themes = crate::theme::Catalog::load(&self.path.with_file_name("themes"));
        self.terminal = terminal;
        self.themes = themes;
        self.set_configuration_error(None);
        for pane in self.grids.values() {
            let zoom = pane.view.read(cx).zoomed_font_size();
            pane.view.update(cx, |pane, cx| {
                pane.terminal = self.terminal.clone();
                pane.configured_font_size = self.terminal.font_size;
                if let Some(size) = zoom {
                    pane.terminal.font_size = size;
                }
                cx.notify();
            });
        }
        self.refresh_theme(cx);
    }

    pub(crate) fn reload_themes(&mut self, cx: &mut Context<Self>) {
        let previous = self.themes.errors.join("; ");
        self.themes = crate::theme::Catalog::load(&self.path.with_file_name("themes"));
        let errors = self.themes.errors.join("; ");
        if errors != previous {
            self.resolve_error(&previous);
        }
        if !errors.is_empty() {
            self.fail(errors, cx);
        }
        self.refresh_theme(cx);
    }

    pub(crate) fn save_appearance(&mut self, cx: &mut Context<Self>) {
        match self.appearance.save_changes(
            &self.settings.appearance,
            &self.path.with_file_name("settings.toml"),
        ) {
            Ok(saved) => {
                let theme_changed = self.appearance.dark_theme != saved.dark_theme
                    || self.appearance.light_theme != saved.light_theme
                    || self.appearance.interface_size != saved.interface_size;
                self.appearance = saved;
                self.settings.appearance = self.appearance.clone();
                self.sync_agents_panel(cx);
                self.sync_agent_sessions(cx);
                self.filter_agent_sessions(cx);
                if theme_changed {
                    self.refresh_theme(cx);
                }
            }
            Err(error) => {
                self.appearance = self.settings.appearance.clone();
                if self
                    .state
                    .current_project()
                    .is_some_and(|project| !self.project_shown(project))
                {
                    self.appearance.sidebar_focus = false;
                }
                self.refresh_theme(cx);
                self.fail(
                    tr!("Could not save appearance: %@", error.to_string()).to_string(),
                    cx,
                );
            }
        }
        self.sync_preferences(cx);
    }

    pub(crate) fn navigate(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle {
            return;
        }
        self.record_location();
        match self.navigation_step(forward) {
            Some(Step::Page) => {
                if let Some(view) = self.active_browser() {
                    view.update(cx, |view, cx| {
                        if forward {
                            view.go_forward(cx);
                        } else {
                            view.go_back(cx);
                        }
                    });
                }
            }
            Some(Step::Location(index, location)) => {
                let before = self.current_location();
                let held = self.navigation.hold();
                let windowed = location
                    .tab
                    .and_then(|tab| self.tab(tab))
                    .is_some_and(muxy_app_core::Tab::detached);
                if !windowed {
                    self.show_main_window(cx);
                }
                match location.tab {
                    Some(tab) => self.select_tab(tab, cx),
                    None => self.select_project(location.project, cx),
                }
                self.navigation.release(held);
                if let Some(after) = self.current_location()
                    && Some(after) != before
                {
                    self.navigation.arrive(index, after);
                }
                self.focus_owner.request_active_pane();
                cx.notify();
            }
            None => {}
        }
    }

    pub(crate) fn can_navigate(&self, forward: bool) -> bool {
        self.navigation_step(forward).is_some()
    }

    fn navigation_step(&self, forward: bool) -> Option<Step> {
        let page = self.active_pane().is_some_and(|pane| {
            self.browsers
                .views
                .get(&pane)
                .is_some_and(|surface| surface.page_history(forward))
        });
        self.navigation
            .step(forward, page, self.current_location(), |location| {
                self.resolve_location(location)
            })
    }

    pub(crate) fn current_location(&self) -> Option<Location> {
        if let Some((project, tab, window)) = self
            .tab_windows
            .key()
            .and_then(|id| self.state.tab_window(id))
            && (!window.is_floating() || self.float_shown(window.id))
        {
            return Some(Location {
                project: project.id,
                tab: Some(tab.id),
            });
        }
        let project = self.state.current_project()?;
        if project.status() != ProjectStatus::Available || !self.project_shown(project) {
            return None;
        }
        let tab = if self.main_visible_tabs().is_empty() {
            None
        } else {
            self.state.window().selected_tab.get(&project.id).copied()
        };
        Some(Location {
            project: project.id,
            tab,
        })
    }

    fn resolve_location(&self, location: Location) -> Option<Location> {
        let project = self.state.project(location.project)?;
        if project.status() != ProjectStatus::Available
            || !self.project_shown(project)
            || self.hidden_worktree(project)
        {
            return None;
        }
        let Some(tab) = location.tab else {
            let selected = self.state.window().selected_tab.get(&project.id);
            let tab = selected.filter(|tab| project.listed_tabs().any(|item| item.id == **tab));
            return Some(Location {
                project: project.id,
                tab: tab.copied(),
            });
        };
        let tab = project.tabs.iter().find(|item| item.id == tab)?;
        let reachable = tab
            .window
            .as_ref()
            .is_none_or(|window| window.active_pane().is_some());
        reachable.then_some(location)
    }

    pub(crate) fn record_location(&mut self) {
        if let Some(location) = self.current_location() {
            self.navigation.record(location);
        }
    }

    pub(crate) fn navigating<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
    ) -> R {
        let held = self.navigation.hold();
        let result = change(self, cx);
        self.navigation.release(held);
        self.record_location();
        result
    }

    fn activation_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_active = window.is_window_active();
        if !self.window_active {
            self.dismiss_sidebar_peek(cx);
            self.leave_keyboard_on_terminal(window, cx);
        }
        if self.window_active {
            let surface = self
                .focused_float(window, cx)
                .map_or(tab_windows::Surface::Main, tab_windows::Surface::Tab);
            self.enter_surface(surface);
        }
        self.update_shortcut_hints(
            if self.window_active {
                window.modifiers()
            } else {
                runtime::Modifiers::default()
            },
            cx,
        );
        cx.notify();
        self.acknowledge_focused_activity(cx);
        if window.is_window_active() {
            if self.path.with_file_name("terminal.toml").exists() {
                self.reload_configuration(cx);
            }
            self.notifications.refresh();
            self.refresh_git(cx);
            self.refresh_project_statuses(cx);
            self.project_icons.refresh();
            self.reconnect_waiting(cx);
        } else {
            self.cancel_titlebar_drag(cx);
            self.finish_sidebar_resize(cx);
            self.finish_split_resize(self.window.window_id(), cx);
        }
        if let Some(pane) = self.active_pane().and_then(|id| self.terminal(&id)) {
            pane.view.update(cx, |pane, cx| {
                pane.focus_changed(window.is_window_active(), cx);
            });
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Application startup wires independent state and subscriptions"
    )]
    pub(crate) fn new(boot: Boot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stopped_in_background = boot.stopped_in_background;
        let show_onboarding = boot.show_onboarding;
        let events = each(cx, boot.updates, Self::receive);
        let appearance = cx.observe_window_appearance(window, |model: &mut Self, window, cx| {
            model.dark = crate::theme::is_dark(window);
            model.refresh_theme(cx);
        });
        let dark = crate::theme::is_dark(window);
        let bounds = cx.observe_window_bounds(window, |model: &mut Self, window, cx| {
            model.save_bounds(window, cx);
        });
        let activation = cx.observe_window_activation(window, Self::activation_changed);
        let changes = cx.observe_in(&cx.entity(), window, |model: &mut Self, _, window, cx| {
            model.sync_pane_focus(cx);
            model.update_worktree_switcher(cx);
            model.update_hidden_worktrees(cx);
            model.update_new_tab_list(cx);
            model.schedule_extension_events(window, cx);
            model.sync_onboarding(cx);
            model.sync_menu_bar();
            model.sync_badge();
        });
        let quit = cx.on_app_quit(|model: &mut Self, cx| {
            #[cfg(not(test))]
            crate::ai::terminate_all();
            model.menu_bar.remove();
            model.split_resize.end();
            model.save_before_exit(cx)
        });
        let theme_directory = boot.state_path.with_file_name("themes");
        let kept = crate::theme::keep_retired(
            &theme_directory,
            [
                boot.settings.appearance.dark_theme.as_str(),
                boot.settings.appearance.light_theme.as_str(),
                boot.settings.quick_terminal.dark_theme.as_str(),
                boot.settings.quick_terminal.light_theme.as_str(),
            ],
        );
        let mut themes = crate::theme::Catalog::load(&theme_directory);
        if let Err(error) = kept {
            themes.errors.push(
                tr!(
                    "Could not keep your theme as a custom theme: %@",
                    error.to_string()
                )
                .to_string(),
            );
        }
        let (theme, palette) = themes.resolve(boot.settings.appearance.theme(dark), dark);
        let palette = palette.with_options(&boot.terminal.options);
        let metrics = Metrics::new(boot.settings.appearance.interface_size.multiplier());
        let configuration_error = boot.import_message;
        let theme_error = (!themes.errors.is_empty()).then(|| themes.errors.join("; "));
        cx.on_release(|model: &mut Self, cx| {
            model.project_icons.release(cx);
            for (_, (_, image)) in model.project_logos.drain() {
                image.remove_asset(cx);
            }
        })
        .detach();
        #[cfg(not(test))]
        let (notifications, opened) = muxy_ui::notifications::Notifications::start();
        #[cfg(test)]
        let (notifications, opened) = muxy_ui::notifications::Notifications::absent();
        #[cfg(not(test))]
        let (menu_bar, menu_bar_actions) = muxy_ui::menu_bar::MenuBar::start();
        #[cfg(test)]
        let (menu_bar, menu_bar_actions) = muxy_ui::menu_bar::MenuBar::absent();
        #[cfg(test)]
        muxy_ui::dialog::simulate(cx);
        Self::follow_notifications(opened, cx);
        Self::follow_menu_bar(menu_bar_actions, cx);
        muxy_ui::webview::set_data_directory(&boot.state_path.with_file_name("webviews"));
        #[cfg(not(test))]
        muxy_desktop_core::javascript::set_data_directory(
            &boot.state_path.with_file_name("webviews").join("scripts"),
        );
        let mut capabilities = capabilities::backends();
        #[cfg(not(test))]
        capabilities.set(
            muxy_core::capability::Feature::QuickTerminal,
            capabilities::from_ui(muxy_ui::drop_down_panel::platform::capability(window)),
        );
        capabilities.set(
            muxy_core::capability::Feature::Notifications,
            capabilities::from_ui(notifications.capability()),
        );
        let mut model = Self {
            extensions: extensions::Runtime::new(
                boot.state_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new(".")),
            ),
            hovered_row: None,
            sidebar_view: crate::views::cached::CachedView::new(
                |model, window, cx| crate::views::sidebar::sidebar(model, window, cx),
                cx,
            ),
            webviews: webviews::Webviews::default(),
            browsers: browsers::Browsers::default(),
            panels: muxy_ui::panel::PanelHost::default(),
            floating: floating::Floating::default(),
            composer: composer::ComposerRuntime::new(boot.composer),
            git: git::GitState::default(),
            ai: ai::Runtime::default(),
            servers: servers::Servers::new(
                boot.workers,
                boot.work,
                boot.state_path
                    .with_file_name(format!("askpass-{}.sock", std::process::id())),
                boot.state_path.with_file_name("paired-servers.toml"),
            ),
            proxy: proxy::ProxyState::load(boot.state_path.with_file_name("proxy.toml")),
            existing_sessions: crate::views::session_picker::ExistingSessions::default(),
            quick: quick_terminal::QuickTerminalRuntime::new(&boot.settings.quick_terminal, cx),
            window: window.window_handle(),
            state: boot.state,
            grids: HashMap::new(),
            folder_requests: 0,
            error: theme_error,
            error_detail: None,
            error_serial: 0,
            errors_raised: 0,
            error_outage: false,
            kept_problems: Vec::new(),
            problem_serial: 0,
            notice: None,
            notice_body: None,
            notice_kind: muxy_ui::toast::ToastKind::Success,
            notice_serial: 0,
            notice_hovered: false,
            focus: cx.focus_handle(),
            appearance: boot.settings.appearance.clone(),
            project_logo_task: None,
            project_logos: HashMap::new(),
            project_icons: project_icons::ProjectIcons::default(),
            expanded_worktrees: HashSet::new(),
            settled_project: None,
            shown_selection: None,
            shortcut_hints: crate::views::shortcut_hints::ShortcutHints::default(),
            settings: boot.settings,
            terminal: boot.terminal,
            server_preferences: preferences::ServerPreferences::default(),
            client_access: client_access::ClientAccess::default(),
            server_probe: None,
            server_probe_generation: 0,
            pairing: pairing::Pairing::default(),
            server_anchor: Rc::default(),
            remote_anchor: Rc::default(),
            remote_popover: crate::views::remote_servers::PopoverKeys::default(),
            extensions_anchor: Rc::default(),
            host_filter_anchor: Rc::default(),
            status_more_anchor: Rc::default(),
            new_tab_anchor: Rc::default(),
            top_bar_menu: crate::views::top_bar_menu::TopBarMenu::default(),
            truncations: crate::views::truncation::Truncations::default(),
            top_bar_compact: std::cell::Cell::new(false),
            tab_strips: crate::views::tab_strip::TabStrips::default(),
            sidebar_filter: crate::views::sidebar::filter::SidebarFilter::new(cx),
            remote_selection: Vec::new(),
            remote_selection_anchor: None,
            servers_page: crate::views::servers_page::ServersPage::new(metrics),
            pending_remote: None,
            pending_folders: Vec::new(),
            session_links: session_links::SessionLinks::default(),
            remote_links: remote_files::RemoteLinks::default(),
            tips: tips::Tips::default(),
            onboarding: onboarding::Onboarding::default(),
            settings_tab: None,
            pane_runtime: HashMap::new(),
            terminal_preview: None,
            terminal_background: preferences::TerminalBackground::default(),
            project_layouts: project_layouts::ProjectLayouts::default(),
            project_apps: project_apps::ProjectApps::default(),
            theme,
            themes,
            metrics,
            #[cfg(target_os = "macos")]
            traffic_lights: None,
            palette,
            dark,
            overlay: None,
            overlay_focus: cx.focus_handle(),
            focus_owner: focus::FocusOwner::default(),
            split_resize: crate::views::splits::SplitResizeState::default(),
            sidebar_resize: None,
            sidebar_peek: sidebar_peek::SidebarPeek::default(),
            #[cfg(not(target_os = "macos"))]
            sidebar_available_width: runtime::px(f32::MAX),
            agent_sessions: agent_sessions::AgentSessions::new(cx),
            agents_panel: agents_panel::AgentsPanel::new(cx),
            tab_drag: crate::views::tab_strip::TabDragState::default(),
            tab_windows: tab_windows::TabWindows::default(),
            move_drag: crate::views::move_drag::MoveDragState::default(),
            layout_drag: crate::views::splits::drag::LayoutDragState::default(),
            list_drag: crate::views::tab_sidebar::drag::ListDrag::default(),
            main_content: Rc::default(),
            #[cfg(target_os = "macos")]
            window_drag: muxy_ui::window_drag::WindowDrag::new(window),
            #[cfg(test)]
            window_moves_begun: 0,
            picker_search: SearchService::default(),
            navigation: crate::navigation::Navigation::default(),
            configuration_error,
            dismissed_banners: [None, None],
            problem_toasts: Vec::new(),
            notice_toast: None,
            toast_covers: banners::Covers::default(),
            problem_task: None,
            notice_task: None,
            language_task: None,
            path: boot.state_path,
            terminal_areas: HashMap::new(),
            deferred_save: None,
            saves: saves::Saves::default(),
            webview_shortcuts: None,
            spinners: crate::views::tab_activity::Spinners::default(),
            pending: HashMap::new(),
            detached_pending: HashSet::new(),
            pending_close: None,
            close_request: None,
            dialogs: dialogs::Dialogs::default(),
            fresh_launch: boot.fresh,
            window_active: window.is_window_active(),
            window_accessibility: window_accessibility::WindowAccessibility::default(),
            capabilities,
            notifications,
            menu_bar,
            menu_bar_state: None,
            flushing: HashSet::new(),
            quitting: Quitting::Idle,
            updates: updates::Updater::default(),
            _events: events,
            _appearance: appearance,
            _bounds: bounds,
            _activation: activation,
            _changes: changes,
            _quit: quit,
        };
        model.migrate_sidebar_servers(cx);
        model.reveal_restored_server(cx);
        model.settle_selection(cx);
        model.sync_agents_panel(cx);
        model.sync_menu_bar();
        model.ensure_servers_search(cx);
        model.bind_extension_keys(cx);
        model.refresh_installed_extensions(cx);
        #[cfg(not(test))]
        model.refresh_extension_workspace(cx);
        model.start_webview_demo(cx);
        #[cfg(not(test))]
        model.discover_ai_providers(cx);
        #[cfg(not(test))]
        Self::discover_project_apps(cx);
        model.sync_visible(cx);
        model.sync_pane_focus(cx);
        model.save_bounds(window, cx);
        model.save(cx);
        model.focus.focus(window, cx);
        model.record_location();
        Self::start_diagnostics(cx);
        model.start_update_checks(cx);
        model.start_tips(window, cx);
        model.sync_ssh_proxy(cx);
        model.start_servers(cx);
        if stopped_in_background {
            model.explain_background_stop(cx);
        }
        if show_onboarding {
            model.open_onboarding(cx);
        }
        model
    }

    pub(crate) fn active_tab(&self) -> Option<TabId> {
        if let tab_windows::Surface::Tab(id) = self.surface() {
            return self.window_tab(id);
        }
        let project = self.state.current_project()?;
        let selected = self.state.window().selected_tab.get(&project.id).copied()?;
        if project.status() == ProjectStatus::Missing {
            return None;
        }
        Some(selected)
    }

    pub(crate) fn active_pane(&self) -> Option<PaneId> {
        if let tab_windows::Surface::Tab(id) = self.surface() {
            return self
                .state
                .tab_window(id)
                .and_then(|(_, _, window)| window.active_pane());
        }
        self.active_tab()?;
        self.state.window().active_pane
    }

    pub(crate) fn visible_tabs(&self) -> Vec<TabId> {
        let Some(active) = self.active_tab() else {
            return Vec::new();
        };
        if self.surface() != tab_windows::Surface::Main {
            return vec![active];
        }
        self.state
            .current_project_id()
            .map_or_else(Vec::new, |id| self.state.visible_tabs(id))
    }

    pub(crate) fn main_visible_tabs(&self) -> Vec<TabId> {
        let Some(project) = self.state.current_project() else {
            return Vec::new();
        };
        if project.status() == ProjectStatus::Missing
            || !self.state.window().selected_tab.contains_key(&project.id)
        {
            return Vec::new();
        }
        self.state.visible_tabs(project.id)
    }

    pub(crate) fn main_active_pane(&self) -> Option<PaneId> {
        if self.main_visible_tabs().is_empty() {
            return None;
        }
        self.state.window().active_pane
    }

    pub(crate) fn tab_shown(&self, tab: TabId) -> bool {
        self.main_visible_tabs().contains(&tab)
            || self
                .tab(tab)
                .and_then(|tab| tab.window.as_ref())
                .is_some_and(|window| !window.is_floating() || self.float_shown(window.id))
    }

    pub(crate) fn visible_panes(&self) -> Vec<PaneId> {
        self.visible_tabs()
            .into_iter()
            .filter_map(|id| self.tab(id))
            .flat_map(muxy_app_core::Tab::visible_panes)
            .collect()
    }

    fn inherited_directory(&self, source: PaneId, cx: &runtime::App) -> Option<PathBuf> {
        if self.settings.panes.new_pane_directory
            != muxy_app_core::settings::NewPaneDirectory::Current
        {
            return None;
        }
        self.terminal(&source)
            .and_then(|pane| pane.view.read(cx).directory())
    }

    pub(crate) fn new_tab_directory(
        &self,
        project: ProjectId,
        cx: &runtime::App,
    ) -> Option<PathBuf> {
        let source = self.active_pane()?;
        if self.state.pane_project(source)?.id != project {
            return None;
        }
        self.inherited_directory(source, cx)
    }

    pub(crate) fn split_pane(&mut self, edge: Direction, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle || self.close_request.is_some() {
            return;
        }
        let Some(source) = self.active_pane() else {
            return;
        };
        let Some(directory) = self.inherited_directory(source, cx).or_else(|| {
            self.state
                .pane_project(source)
                .or_else(|| self.state.current_project())
                .map(|project| project.directory.clone())
        }) else {
            return;
        };
        let mut size = self
            .terminal(&source)
            .and_then(|pane| pane.view.read(cx).viewport())
            .unwrap_or(Size { cols: 80, rows: 24 });
        match edge.axis() {
            muxy_app_core::Axis::Horizontal => size.cols = (size.cols / 2).max(1),
            muxy_app_core::Axis::Vertical => size.rows = (size.rows / 2).max(1),
        }
        let proxy = self.pane_uses_proxy(source).then_some(true);
        let split = self.transact(
            |state| {
                let pane = state.split_pane(source, edge)?;
                state.plan_creation(pane, Some(&directory), proxy);
                Ok::<_, muxy_app_core::AppError>(pane)
            },
            cx,
        );
        let pane = match split {
            Ok(Some(pane)) => pane,
            Ok(None) => return,
            Err(error) => {
                self.fail(error.to_string(), cx);
                return;
            }
        };
        self.split_resize.end();
        self.sync_visible(cx);
        self.focus_owner.request_active_pane();
        let server = self.state.pane_server(pane).unwrap_or_else(ServerId::local);
        match self.connection(server) {
            ConnectionState::Ready => self.start_attach(pane, size, cx),
            ConnectionState::Disconnected => self.connect_server(server, cx),
            ConnectionState::Connecting => {}
        }
        cx.notify();
    }

    pub(crate) fn focus_pane(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        self.navigating(cx, |model, cx| model.switch_pane(pane, cx));
    }

    fn switch_pane(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(id) = self.state.pane_window(pane) {
            if self.quitting == Quitting::Idle
                && self.float_shown(id)
                && self.key_float() != Some(id)
            {
                self.enter_surface(tab_windows::Surface::Tab(id));
                cx.notify();
            }
            if self.quitting == Quitting::Idle
                && self
                    .state
                    .tab_window(id)
                    .is_some_and(|(_, _, window)| window.active_pane() != Some(pane))
                && self.state.focus_pane(pane).is_ok()
            {
                self.tab_windows.request_focus(id);
                self.changed(cx);
            }
            return;
        }
        if self.quitting != Quitting::Idle
            || self
                .state
                .pane_tab(pane)
                .is_none_or(|tab| !self.tab_shown(tab))
        {
            return;
        }
        if self.key_float().is_some() {
            self.enter_surface(tab_windows::Surface::Main);
            cx.notify();
        }
        if self.main_active_pane() == Some(pane) {
            return;
        }
        if self.state.focus_pane(pane).is_ok() {
            self.focus_owner.request_active_pane();
            self.changed(cx);
        }
    }

    pub(crate) fn focus_direction(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let Some(pane) = self.active_pane() else {
            return;
        };
        if let Some(neighbor) = self.state.neighbor(pane, direction) {
            self.focus_pane(neighbor, cx);
            return;
        }
        let Some(project) = self.state.current_project() else {
            return;
        };
        if let Some(tab) = project.groups().and_then(|groups| {
            let group = groups.group_of(self.active_tab()?)?.id();
            let neighbor = groups.layout().neighbor(group, direction)?;
            groups
                .group(neighbor)
                .map(muxy_app_core::TabGroup::selected)
        }) {
            self.select_tab(tab, cx);
        }
    }

    pub(crate) fn toggle_zoom_pane(&mut self, cx: &mut Context<Self>) {
        if self.quitting == Quitting::Idle
            && let Some(pane) = self.active_pane()
            && self.state.toggle_zoom(pane).is_ok()
        {
            self.split_resize.end();
            self.focus_owner.request_active_pane();
            self.changed(cx);
        }
    }

    pub(crate) fn equalize_splits(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if self.quitting == Quitting::Idle && self.state.equalize_splits(pane).is_ok() {
            self.changed(cx);
        }
    }

    pub(crate) fn tab_project(&self, tab: TabId) -> Option<&muxy_app_core::Project> {
        self.state
            .projects()
            .iter()
            .find(|project| project.tabs.iter().any(|candidate| candidate.id == tab))
    }

    pub(crate) fn open_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if self.quitting == Quitting::Idle && self.state.show_missing_project(project).is_ok() {
            if let Some(server) = self.state.project_server(project) {
                self.reveal_server(server, cx);
            }
            self.dismiss_overlay(cx);
            self.changed(cx);
        } else {
            self.select_project(project, cx);
        }
    }

    pub(crate) fn select_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        crate::diagnostics::event(
            "project.select",
            format_args!(
                "from={:?} to={project:?} quitting={:?}",
                self.state.current_project_id(),
                self.quitting
            ),
        );
        if self.quitting != Quitting::Idle {
            return;
        }
        if self.state.select_project(project).is_ok()
            && let Some(server) = self
                .state
                .current_project()
                .map(|project| project.server_id)
        {
            self.reveal_server(server, cx);
            self.dismiss_overlay(cx);
            self.changed(cx);
            self.focus_owner.request_active_pane();
            self.connect_on_demand(server, cx);
        }
    }

    pub(crate) fn navigation_projects(&self) -> Vec<ProjectId> {
        self.listed_parents()
            .into_iter()
            .filter(|project| project.status() == ProjectStatus::Available)
            .map(|project| project.id)
            .collect()
    }

    pub(crate) fn cycle_project(&mut self, forward: bool, cx: &mut Context<Self>) {
        let projects = self.numbered_projects(cx);
        if projects.is_empty() {
            return;
        }
        let current = self
            .state
            .current_project()
            .map(muxy_app_core::Project::root_id);
        let next = projects
            .iter()
            .position(|project| Some(project.root) == current)
            .map_or(0, |index| {
                if forward {
                    (index + 1) % projects.len()
                } else {
                    (index + projects.len() - 1) % projects.len()
                }
            });
        let project = projects[next];
        let preferred = self.preferred_worktree(project.root);
        let target = if self.tab_view() && !self.lists_tabs_of(preferred, cx) {
            project.target
        } else {
            preferred
        };
        self.open_listed_project(target, cx);
    }

    pub(crate) fn add_project(
        &mut self,
        directory: PathBuf,
        cx: &mut Context<Self>,
    ) -> Option<ProjectId> {
        self.add_project_on(ServerId::local(), directory, false, cx)
    }

    pub(crate) fn add_project_on(
        &mut self,
        server: ServerId,
        directory: PathBuf,
        initial_terminal: bool,
        cx: &mut Context<Self>,
    ) -> Option<ProjectId> {
        self.create_project(
            server,
            initial_terminal,
            |state| state.add_project(server, directory),
            cx,
        )
    }

    pub(crate) fn restore_removed_project(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(removed) = self.state.removed_projects().get(index) {
            let server = removed.server_id;
            self.create_project(
                server,
                true,
                |state| state.restore_removed_project(index),
                cx,
            );
        }
    }

    fn create_project(
        &mut self,
        server: ServerId,
        initial_terminal: bool,
        create: impl FnOnce(&mut AppState) -> Result<ProjectId, muxy_app_core::AppError>,
        cx: &mut Context<Self>,
    ) -> Option<ProjectId> {
        self.reveal_server(server, cx);
        let mut added = None;
        if !self.edit_project(
            |state| {
                let project = create(state)?;
                if initial_terminal {
                    state.open_terminal_tab(project)?;
                }
                added = Some(project);
                Ok(())
            },
            cx,
        ) {
            return None;
        }
        let project = added?;
        self.hide_new_project_worktrees(project, cx);
        if initial_terminal && self.connection(server) == ConnectionState::Disconnected {
            self.connect_server(server, cx);
        }
        Some(project)
    }

    pub(crate) fn edit_project(
        &mut self,
        edit: impl FnOnce(&mut AppState) -> Result<(), muxy_app_core::AppError>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.quitting != Quitting::Idle {
            return false;
        }
        let waiting = self.waiting_project_edits();
        match self.transact(edit, cx) {
            Ok(Some(())) => {}
            Ok(None) => return false,
            Err(error) => {
                self.fail(error.to_string(), cx);
                return false;
            }
        }
        self.record_location();
        self.replay_projects(cx);
        self.connect_for_project_edits(&waiting, cx);
        self.sync_visible(cx);
        self.focus_owner.request_active_pane();
        cx.notify();
        true
    }

    fn waiting_project_edits(&self) -> Vec<(ServerId, usize)> {
        self.servers
            .ids()
            .into_iter()
            .map(|server| (server, self.state.project_intents(server).len()))
            .collect()
    }

    fn connect_for_project_edits(&mut self, before: &[(ServerId, usize)], cx: &mut Context<Self>) {
        let waiting: Vec<_> = self
            .servers
            .ids()
            .into_iter()
            .filter(|server| {
                let earlier = before
                    .iter()
                    .find_map(|(listed, count)| (listed == server).then_some(*count))
                    .unwrap_or(0);
                !server.is_local() && self.state.project_intents(*server).len() > earlier
            })
            .collect();
        for server in waiting {
            self.connect_on_demand(server, cx);
        }
    }

    pub(crate) fn import_legacy_projects(
        &mut self,
        import: &crate::backup::LegacyProjects,
        cx: &mut Context<Self>,
    ) -> Result<(usize, usize), String> {
        let merged = import
            .state
            .merge_configuration(&self.state)
            .map_err(|error| error.to_string())?;
        let added = (
            merged.projects().len() - self.state.projects().len(),
            merged.workspaces().len() - self.state.workspaces().len(),
        );
        self.keep_legacy_preferences(muxy_app_core::backup::remap_project_settings(
            import.settings.clone(),
            &import.state,
            &merged,
        ))?;
        let previous = std::mem::replace(&mut self.state, merged);
        if let Err(error) = self.write_now(self.state.clone(), cx) {
            self.state = previous;
            return Err(error.to_string());
        }
        self.replay_projects(cx);
        self.sync_visible(cx);
        cx.notify();
        Ok(added)
    }

    fn keep_legacy_preferences(
        &mut self,
        legacy: muxy_app_core::settings::Settings,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("settings.toml");
        let mut settings = self.settings.clone();
        for (project, location) in legacy.worktrees.projects {
            settings
                .worktrees
                .projects
                .entry(project)
                .or_insert(location);
        }
        if settings.worktrees != self.settings.worktrees {
            settings
                .save_worktrees(&path)
                .map_err(|error| error.to_string())?;
            self.settings.worktrees = settings.worktrees;
        }
        for (project, prompt) in legacy.ai.project_pr_prompts {
            if !self.settings.ai.project_pr_prompts.contains_key(&project) {
                self.settings.ai = muxy_app_core::settings::Settings::save_ai_entry(
                    &path,
                    "project_pr_prompts",
                    &project,
                    Some(&prompt),
                )
                .map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    pub(crate) fn move_project(&mut self, from: ProjectId, to: ProjectId, cx: &mut Context<Self>) {
        if let Some(index) = self
            .state
            .projects()
            .iter()
            .position(|project| project.id == to)
        {
            self.edit_project(|state| state.move_project(from, index), cx);
        }
    }

    pub(crate) fn remove_project_confirmed(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(server) = self.state.project_server(project) else {
            return false;
        };
        if !self.edit_project(
            |state| {
                for session in state.remove_project(project)? {
                    state.queue_discard(server, session);
                }
                Ok(())
            },
            cx,
        ) {
            return false;
        }
        self.discard_pending(server, cx);
        self.forget_expired_calls(cx);
        true
    }

    pub(crate) fn refresh_project_statuses(&mut self, cx: &mut Context<Self>) {
        self.state.refresh_project_statuses();
        for server in self.servers.ids() {
            self.check_remote_projects(server, cx);
        }
        self.sync_visible(cx);
        cx.notify();
    }

    pub(crate) fn new_tab(&mut self, cx: &mut Context<Self>) {
        let surface = self.surface();
        let project = match surface {
            tab_windows::Surface::Tab(id) => self
                .state
                .tab_window(id)
                .map(|(project, ..)| project.id)
                .or_else(|| self.state.current_project_id()),
            tab_windows::Surface::Main => self.state.current_project_id(),
        };
        let Some(project) = project else {
            if surface == tab_windows::Surface::Main
                && let Some(server) = self.shown_servers().first().copied()
            {
                self.new_home_tab(server, cx);
            }
            return;
        };
        let directory = self.new_tab_directory(project, cx);
        if surface != tab_windows::Surface::Main {
            self.raise_main_window(cx);
        }
        self.open_new_tab(project, directory.as_deref(), cx);
    }

    pub(crate) fn new_tab_in(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let directory = self.new_tab_directory(project, cx);
        self.open_new_tab(project, directory.as_deref(), cx);
    }

    pub(crate) fn new_home_tab(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle {
            return;
        }
        if !server.is_local() && self.state.server_home_directory(server).is_none() {
            if self.server_name(server).is_none() {
                return;
            }
            self.reveal_server(server, cx);
            self.connect_for(server, RemoteIntent::HomeTab, cx);
            cx.notify();
            return;
        }
        if !server.is_local() {
            self.pending_remote = None;
        }
        self.open_home_tab_in(server, None, cx);
    }

    pub(crate) fn open_new_tab(
        &mut self,
        project: ProjectId,
        directory: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let server = self.state.project_server(project);
        if let Some(server) = server {
            self.reveal_server(server, cx);
        }
        match self.state.open_terminal_tab(project) {
            Ok(_) => {
                if let Some(pane) = self.state.window().active_pane {
                    self.state.plan_creation(pane, directory, None);
                }
                self.changed(cx);
                self.focus_owner.request_active_pane();
            }
            Err(error) => self.fail(error.to_string(), cx),
        }
        if let Some(server) = server
            && self.connection(server) == ConnectionState::Disconnected
        {
            self.connect_server(server, cx);
        }
    }

    pub(crate) fn new_home_tab_at(
        &mut self,
        server: ServerId,
        directory: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_home_tab_in(server, Some(directory), cx)
    }

    fn open_home_tab_in(
        &mut self,
        server: ServerId,
        directory: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.reveal_server(server, cx);
        let created = self.state.home_project(server).is_none();
        if !self.edit_tab(
            |state| {
                state.open_home_tab(server)?;
                if let Some(directory) = directory {
                    let pane = state.window().active_pane.ok_or_else(|| {
                        muxy_app_core::AppError::InvalidState("terminal has no active pane".into())
                    })?;
                    state.prepare_creation(pane, directory);
                }
                Ok(())
            },
            cx,
        ) {
            return false;
        }
        if created {
            self.replay_projects(cx);
        }
        self.changed(cx);
        self.focus_owner.request_active_pane();
        if self.connection(server) == ConnectionState::Disconnected {
            self.connect_server(server, cx);
        }
        true
    }

    pub(crate) fn select_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.navigating(cx, |model, cx| model.switch_tab(tab, cx));
    }

    fn switch_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if let Some(pane) = self
            .tab(tab)
            .and_then(|tab| tab.window.as_ref())
            .and_then(muxy_app_core::TabWindow::active_pane)
        {
            self.raise_pane_window(pane, cx);
            return;
        }
        if self.key_float().is_some() {
            self.enter_surface(tab_windows::Surface::Main);
            self.focus_owner.request_active_pane();
            cx.notify();
        }
        if self.active_tab() == Some(tab) {
            return;
        }
        let Some(project) = self.tab_project(tab).map(|project| project.id) else {
            return;
        };
        let elsewhere = self.state.current_project_id() != Some(project);
        match self.state.select_tab(project, tab) {
            Ok(()) => {
                if let Some(server) = self.state.project_server(project) {
                    if elsewhere {
                        self.reveal_server(server, cx);
                    }
                    self.changed(cx);
                    self.focus_owner.request_active_pane();
                    self.connect_on_demand(server, cx);
                }
            }
            Err(error) => self.fail(error.to_string(), cx),
        }
    }

    pub(crate) fn cycle_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.surface() != tab_windows::Surface::Main {
            return;
        }
        if let Some(tab) = self.neighboring_tab(forward, cx) {
            self.select_tab(tab, cx);
        }
    }

    pub(crate) fn move_tab(&mut self, from: TabId, to: TabId, cx: &mut Context<Self>) {
        let Some(project) = self.state.current_project() else {
            return;
        };
        let project_id = project.id;
        let positions = (
            project.tabs.iter().position(|tab| tab.id == from),
            project.tabs.iter().position(|tab| tab.id == to),
        );
        if let (Some(from), Some(to)) = positions {
            match self.state.move_tab(project_id, from, to) {
                Ok(()) => {
                    self.changed(cx);
                }
                Err(error) => self.fail(error.to_string(), cx),
            }
        }
    }

    pub(crate) fn close_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.begin_close_tabs(vec![tab], None, None, cx);
    }

    pub(crate) fn close_pane(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(tab) = self.state.pane_tab(pane) {
            self.begin_close_tabs(vec![tab], Some(pane), None, cx);
        }
    }

    pub(crate) fn quitting(&self) -> bool {
        self.quitting != Quitting::Idle
    }

    pub(crate) fn can_detach_terminal(&self, pane: PaneId) -> bool {
        self.quitting == Quitting::Idle
            && self.close_request.is_none()
            && self.pending_close.is_none()
            && !self.dialogs.is_open()
            && self.state.pane_tab(pane).is_some()
            && self.state.pane_session(pane).is_some()
    }

    pub(crate) fn detach_terminal(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if !self.can_detach_terminal(pane) {
            return;
        }
        match self.transact(|state| state.detach_pane(pane), cx) {
            Ok(Some(())) => {}
            Ok(None) => return,
            Err(error) => {
                self.fail(error.to_string(), cx);
                return;
            }
        }
        if self.pending.contains_key(&pane) {
            self.detached_pending.insert(pane);
        }
        self.record_location();
        self.split_resize.end();
        self.dismiss_overlay(cx);
        self.focus_owner.request_active_pane();
        self.sync_visible(cx);
        cx.notify();
    }

    fn begin_close_tabs(
        &mut self,
        tabs: Vec<TabId>,
        pane: Option<PaneId>,
        restart: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        if self.quitting != Quitting::Idle
            || self.close_request.is_some()
            || self.pending_close.is_some()
        {
            return;
        }
        let Some(tab) = tabs.first().copied() else {
            return;
        };
        let Some(project) = self.tab_project(tab) else {
            return;
        };
        if project.status() == ProjectStatus::Missing {
            return;
        }
        let targets: Vec<_> = project
            .tabs
            .iter()
            .filter(|target| tabs.contains(&target.id))
            .collect();
        if targets.len() != tabs.len() {
            return;
        }
        if restart.is_none()
            && targets.iter().any(|target| {
                target.pinned && !target.detached() && (pane.is_none() || target.panes.len() == 1)
            })
        {
            self.show_refusal(tr!("Unpin the tab to close it").to_string(), cx);
            return;
        }
        let panes = pane.map_or_else(
            || {
                targets
                    .iter()
                    .flat_map(|target| target.layout.leaves())
                    .collect()
            },
            |pane| vec![pane],
        );
        let ending = self.state.sessions_ended_by_closing(&panes);
        self.close_request = Some(CloseRequest {
            tab,
            tabs,
            panes,
            ending,
            checking: 0,
            busy: Vec::new(),
            whole_tab: pane.is_none(),
            behavior: if restart.is_some() {
                muxy_app_core::settings::CloseBehavior::CloseSession
            } else {
                self.settings.window.close_behavior
            },
            restart,
            dialog: None,
        });
        self.check_webview_closes(cx);
    }

    fn check_next_close(&mut self, cx: &mut Context<Self>) {
        while let Some(request) = &self.close_request {
            if request.behavior == muxy_app_core::settings::CloseBehavior::Detach
                || !self.settings.window.confirm_running_process
            {
                self.close_confirmed(cx);
                return;
            }
            if request.checking == request.ending.len() {
                if request.busy.is_empty() {
                    self.close_confirmed(cx);
                } else {
                    let tab = request.tab;
                    self.ask_close(tab, cx);
                }
                return;
            }
            let (pane, server, session) = request.ending[request.checking];
            match self.check_close(server, pane, session, cx) {
                CloseCheck::Asked(check) => {
                    self.pending_close = Some(check);
                    return;
                }
                CloseCheck::Unsent => {
                    self.close_request = None;
                    return;
                }
                CloseCheck::Running(program) => {
                    if let Some(request) = &mut self.close_request {
                        request.busy.push((pane, program));
                        request.checking += 1;
                    }
                }
                CloseCheck::Safe => {
                    if let Some(request) = &mut self.close_request {
                        request.checking += 1;
                    }
                }
            }
        }
    }

    pub(crate) fn close_question(&self) -> (String, String, String) {
        let Some(request) = &self.close_request else {
            return crate::views::confirm::close_question(false, true, "", 1, &[], 0);
        };
        let title = |id: TabId| {
            self.tab(id)
                .map_or_default(|tab| tab.title(self.state.shown_pane(tab)).trim().to_owned())
        };
        let mut busy_tabs = Vec::new();
        let busy: Vec<_> = request
            .busy
            .iter()
            .map(|(pane, program)| {
                let tab = request.tabs.iter().copied().find(|&id| {
                    self.tab(id)
                        .is_some_and(|tab| tab.panes.iter().any(|item| item.id == *pane))
                });
                if let Some(tab) = tab
                    && !busy_tabs.contains(&tab)
                {
                    busy_tabs.push(tab);
                }
                (program.clone(), tab.map_or_default(title))
            })
            .collect();
        crate::views::confirm::close_question(
            request.restart.is_some(),
            request.whole_tab,
            &title(request.tab),
            request.tabs.len(),
            &busy,
            busy_tabs.len(),
        )
    }

    fn ask_close(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let dialog = self.confirm_close(tab, cx);
        if let Some(request) = &mut self.close_request {
            request.dialog = Some(dialog);
        }
    }

    pub(crate) fn finish_close_confirmation(
        &mut self,
        tab: TabId,
        response: Result<muxy_ui::dialog::ConfirmationResponse, String>,
        cx: &mut Context<Self>,
    ) {
        self.focus_owner.request_active_pane();
        let Some(request) = self
            .close_request
            .as_mut()
            .filter(|request| request.tab == tab)
        else {
            return;
        };
        request.dialog = None;
        match response {
            Ok(muxy_ui::dialog::ConfirmationResponse::Confirmed { dont_ask_again }) => {
                if dont_ask_again
                    && let Err(error) = self.settings.set_confirm_running_process(
                        false,
                        &self.path.with_file_name("settings.toml"),
                    )
                {
                    self.fail(
                        tr!(
                            "Could not save close confirmation preference: %@",
                            error.to_string()
                        )
                        .to_string(),
                        cx,
                    );
                }
                if let Some(request) = &mut self.close_request {
                    request.checking = request.ending.len();
                    request.busy.clear();
                }
                self.check_next_close(cx);
            }
            Ok(muxy_ui::dialog::ConfirmationResponse::Cancelled) => {
                self.close_request = None;
            }
            Err(error) => {
                self.close_request = None;
                self.fail(
                    tr!("Could not show close confirmation: %@", &error).to_string(),
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn close_confirmed(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.close_request.take() else {
            return;
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        let Some(project) = self.tab_project(request.tab) else {
            return;
        };
        if project.status() == ProjectStatus::Missing
            || request.tabs.iter().any(|id| {
                self.tab(*id).is_none_or(|tab| {
                    request.restart.is_none()
                        && tab.pinned
                        && !tab.detached()
                        && (request.whole_tab || tab.panes.len() == 1)
                })
            })
        {
            return;
        }
        let (project_id, server) = (project.id, project.server_id);
        let previous = self.state.clone();
        let closing: Vec<_> = request
            .panes
            .iter()
            .filter_map(|pane| self.state.pane_session(*pane).map(|(_, session)| session))
            .collect();
        let detach = request.behavior == muxy_app_core::settings::CloseBehavior::Detach;
        let restart = request.restart.map(|proxy| {
            let pane = request.panes[0];
            let view = self.terminal(&pane).map(|pane| pane.view.read(cx));
            let directory = view
                .and_then(TerminalPane::directory)
                .unwrap_or_else(|| project.directory.clone());
            let size = view
                .and_then(TerminalPane::viewport)
                .unwrap_or(Size { cols: 80, rows: 24 });
            (proxy, directory, size)
        });
        let mut restarted = None;
        let result = if let Some((proxy, directory, _)) = &restart {
            self.state.restart_terminal(request.panes[0]).map(|pane| {
                self.state
                    .plan_creation(pane, Some(directory), Some(*proxy));
                restarted = Some(pane);
            })
        } else if detach {
            request
                .panes
                .iter()
                .try_for_each(|pane| self.state.detach_pane(*pane))
        } else if request.whole_tab {
            request
                .tabs
                .iter()
                .try_for_each(|tab| self.state.close_tab(project_id, *tab))
        } else {
            self.state.close_pane(request.panes[0])
        };
        for session in closing {
            if !detach && !self.state.session_references(server).contains(&session) {
                self.state.queue_discard(server, session);
            }
        }
        if result.is_err() || !self.save_now(cx) {
            self.state = previous;
            return;
        }
        if let (Some(pane), Some((_, _, size))) = (restarted, restart) {
            self.sync_visible(cx);
            self.discard_pending(server, cx);
            match self.connection(server) {
                ConnectionState::Ready => self.start_attach(pane, size, cx),
                ConnectionState::Disconnected => self.connect_server(server, cx),
                ConnectionState::Connecting => {}
            }
            self.focus_owner.request_active_pane();
            cx.notify();
            return;
        }
        if detach {
            self.detached_pending.extend(
                request
                    .panes
                    .iter()
                    .filter(|pane| self.pending.contains_key(pane))
                    .copied(),
            );
        }
        self.record_location();
        self.split_resize.end();
        self.focus_owner.request_active_pane();
        self.sync_visible(cx);
        self.discard_pending(server, cx);
        cx.notify();
    }

    pub(crate) fn save_before_exit(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = ()> + use<> {
        self.flush_preferences(cx);
        self.flush_quick_terminal_placement(cx);
        self.save_now(cx);
        let composer = self.flush_composer(cx);
        let extensions = self.extension_writes_done();
        async move {
            composer.await;
            extensions.await;
        }
    }

    pub(crate) fn quit(&mut self, cx: &mut Context<Self>) {
        crate::diagnostics::event(
            "quit.request",
            format_args!(
                "quitting={:?} pending={:?} discarding={:?}",
                self.quitting, self.pending, self.servers.local.discarding
            ),
        );
        if self.quitting != Quitting::Idle || !self.preferences_before_quit(cx) {
            return;
        }
        self.restore_client_access_before_quit(cx);
        self.quitting = Quitting::Preserve;
        if !self.flush_servers(cx) {
            self.quitting = Quitting::Idle;
        }
    }

    pub(crate) fn end_all_and_quit(&mut self, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle || !self.end_all_ready(cx) {
            return;
        }
        self.dismiss_overlay(cx);
        let quick = self.quick.panel.map(runtime::AnyWindowHandle::from);
        let window = cx
            .active_window()
            .filter(|window| Some(*window) != quick)
            .unwrap_or(self.window);
        self.ask_once(
            dialogs::Question::EndAll,
            window,
            async |parent, cx| crate::views::confirm::prompt_end_all(parent, cx).await,
            |model, response, cx| match response {
                Ok(true) => model.end_all_sessions(cx),
                Ok(false) => model.focus_owner.request_active_pane(),
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
    }

    fn end_all_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if self.ready(ServerId::local()) {
            return true;
        }
        self.fail(
            tr!("Connect to the server before ending all sessions").to_string(),
            cx,
        );
        false
    }

    pub(crate) fn end_all_sessions(&mut self, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle
            || !self.preferences_before_quit(cx)
            || !self.end_all_ready(cx)
        {
            return;
        }
        let local = ServerId::local();
        self.restore_client_access_before_quit(cx);
        let mut sessions = self.state.session_references(local);
        sessions.extend(self.state.pending_discards(local));
        self.quitting = Quitting::EndAll;
        if !self.send(local, Work::EndAll(sessions), cx) {
            self.quitting = Quitting::Idle;
        }
    }

    fn is_terminal(&self, id: PaneId) -> bool {
        self.state
            .pane(id)
            .is_some_and(|pane| matches!(pane.content, PaneContent::Terminal { .. }))
    }

    fn discard_pending(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if !self.ready(server) || !self.confirmed(server) {
            return;
        }
        let mut unsaved = false;
        for operation in self.state.pending_cancellations(server).to_vec() {
            if !self
                .saves
                .on_disk(|saved| saved.pending_cancellations(server).contains(&operation))
            {
                unsaved = true;
                continue;
            }
            let cancelling = self
                .servers
                .get_mut(server)
                .is_some_and(|runtime| runtime.catalog.cancelling.insert(operation));
            if cancelling && !self.send(server, Work::CancelCreation(operation), cx) {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.catalog.cancelling.remove(&operation);
                }
                break;
            }
        }
        self.sync_references(cx);
        self.state.prepare_closes(server);
        for session in self.state.pending_discards(server).to_vec() {
            let Some(operation) = self.state.close_operation(server, session) else {
                continue;
            };
            if !self
                .saves
                .on_disk(|saved| saved.close_operation(server, session) == Some(operation))
            {
                unsaved = true;
                continue;
            }
            let discarding = self
                .servers
                .get_mut(server)
                .is_some_and(|runtime| runtime.discarding.insert(session));
            if discarding && !self.send(server, Work::Discard(session, operation), cx) {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.discarding.remove(&session);
                }
                break;
            }
        }
        if unsaved {
            self.saves.clean_up_later(server);
            self.save(cx);
        }
    }

    fn discard_created(&mut self, server: ServerId, session: SessionId, cx: &mut Context<Self>) {
        self.state.queue_discard(server, session);
        self.save(cx);
        self.discard_pending(server, cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.state.reveal_current_project();
        self.sync_extension_events(cx);
        self.split_resize.end();
        self.record_location();
        self.save(cx);
        self.sync_visible(cx);
        cx.notify();
    }

    pub(crate) fn save_split_resize(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        cx.notify();
    }

    fn transact<T, E>(
        &mut self,
        edit: impl FnOnce(&mut AppState) -> Result<T, E>,
        cx: &mut Context<Self>,
    ) -> Result<Option<T>, E> {
        let previous = self.state.clone();
        let value = match edit(&mut self.state) {
            Ok(value) => value,
            Err(error) => {
                self.state = previous;
                return Err(error);
            }
        };
        if self.save_now(cx) {
            self.sync_session_names(cx);
            Ok(Some(value))
        } else {
            self.state = previous;
            Ok(None)
        }
    }

    fn save_bounds(&mut self, window: &Window, cx: &mut Context<Self>) {
        let bounds = window.window_bounds().get_bounds();
        let bounds = WindowBounds {
            x: f64::from(f32::from(bounds.origin.x)),
            y: f64::from(f32::from(bounds.origin.y)),
            width: f64::from(f32::from(bounds.size.width)),
            height: f64::from(f32::from(bounds.size.height)),
        };
        let before = self.state.window().bounds;
        self.window_resized(None, before, bounds);
        if before != Some(bounds) && self.state.set_window_bounds(Some(bounds)).is_ok() {
            self.save_soon(cx);
        }
    }

    fn name_untitled(&mut self, pane: PaneId) -> bool {
        let untitled = self
            .state
            .pane(pane)
            .is_some_and(|placed| placed.title.is_empty());
        untitled && self.state.set_pane_title(pane, String::new()).is_ok()
    }

    fn name_untitled_later(pane: PaneId, cx: &mut Context<Self>) {
        after(
            cx,
            crate::views::terminal::pane::TITLE_HOLD_LIMIT,
            move |model, cx| {
                if model.terminal(&pane).is_none() && model.name_untitled(pane) {
                    cx.notify();
                }
            },
        )
        .detach();
    }

    fn save_soon(&mut self, cx: &mut Context<Self>) {
        self.deferred_save = Some(after(
            cx,
            std::time::Duration::from_millis(200),
            move |model, cx| {
                model.save(cx);
            },
        ));
    }

    fn sync_references(&mut self, cx: &mut Context<Self>) {
        for server in self.servers.ids() {
            let references = self.state.session_references(server);
            self.note_shown_sessions(server, &references, cx);
            if !self.ready(server) {
                continue;
            }
            if self
                .servers
                .get(server)
                .is_some_and(|runtime| runtime.references.as_ref() != Some(&references))
                && self.send(server, Work::References(references.clone()), cx)
                && let Some(runtime) = self.servers.get_mut(server)
            {
                runtime.references = Some(references);
            }
        }
        self.sync_session_names(cx);
        self.report_worktree_tabs(cx);
    }

    fn sync_session_names(&mut self, cx: &mut Context<Self>) {
        for server in self.servers.ids() {
            if !self.ready(server) || !self.identified(server) {
                continue;
            }
            let wanted = self.state.session_names(server);
            let given = self.state.given_session_names(server);
            let Some(runtime) = self.servers.get_mut(server) else {
                continue;
            };
            runtime
                .names_asked
                .retain(|session, _| wanted.contains_key(session) || given.contains_key(session));
            let changes: Vec<_> = wanted
                .iter()
                .map(|(session, name)| (*session, Some(name.clone())))
                .chain(
                    given
                        .keys()
                        .filter(|session| !wanted.contains_key(session))
                        .map(|session| (*session, None)),
                )
                .filter(|(session, name)| runtime.names_asked.get(session) != Some(name))
                .collect();
            for (session, name) in changes {
                let replacing = name
                    .is_none()
                    .then(|| given.get(&session).cloned())
                    .flatten();
                let work = Work::SessionName {
                    session,
                    name: name.clone(),
                    replacing,
                };
                if !self.send(server, work, cx) {
                    break;
                }
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.names_asked.insert(session, name);
                }
            }
        }
    }

    fn receive_session_named(
        &mut self,
        server: ServerId,
        session: SessionId,
        name: Option<String>,
        result: Result<(), muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        let name = match result {
            Ok(()) => name,
            Err(muxy_client::ClientError::Server(reply))
                if reply.code == muxy_protocol::ErrorCode::UnknownSession =>
            {
                None
            }
            Err(_) => return,
        };
        if self.state.given_session_names(server).get(&session) != name.as_ref() {
            self.state.record_session_name(server, session, name);
            self.save(cx);
        }
    }

    fn sync_visible(&mut self, cx: &mut Context<Self>) {
        if self.quick.visible && self.state.quick_terminal().is_none() {
            self.hide_quick_terminal(true, cx);
        }
        self.settle_selection(cx);
        self.tab_strips.retain(&self.state);
        if self.appearance.sidebar_focus
            && self
                .state
                .current_project()
                .is_none_or(|project| !self.project_shown(project))
        {
            self.set_project_focus(None, cx);
        }
        self.sync_agent_sessions(cx);
        self.sync_composer(cx);
        self.sync_project_layouts(cx);
        self.sync_clients_page(false, cx);
        self.sync_settings_tab(cx);
        self.sync_git(cx);
        self.sync_references(cx);
        self.refresh_existing_sessions(cx);
        let visible = self.attached_panes();
        let hidden: Vec<_> = self
            .grids
            .keys()
            .copied()
            .filter(|id| !visible.contains(id))
            .collect();
        for id in hidden {
            if let Some(pane) = self.grids.remove(&id) {
                let zoom = pane.view.read(cx).zoomed_font_size();
                self.set_pane_zoom(id, zoom);
                let (held, metadata) = pane.view.update(cx, |pane, _| {
                    (pane.take_held_title(), pane.session_metadata())
                });
                match held {
                    Some(title) if title.is_empty() => Self::name_untitled_later(id, cx),
                    Some(title) => {
                        let _ = self.state.set_pane_title(id, title);
                    }
                    None => {}
                }
                if let Some(metadata) = metadata {
                    self.keep_hidden_metadata(id, metadata);
                }
                pane.view.update(cx, |pane, cx| {
                    pane.set_focused(false, cx);
                    pane.set_native_visible(false, cx);
                });
                if let Some((server, channel)) = pane.view.read(cx).attachment()
                    && self.ready(server)
                {
                    self.send(server, Work::Detach(channel), cx);
                }
                let (grid, scroll) = pane.view.update(cx, |pane, _| {
                    (
                        pane.grid.take().map(Screen::into_grid),
                        std::mem::take(&mut pane.scroll),
                    )
                });
                if let Some(grid) = grid {
                    self.keep_hidden_screen(id, grid, scroll);
                }
                self.set_pane_loaded(id, false);
            }
        }
        let panes: HashSet<_> = self.state.panes().map(|placed| placed.pane.id).collect();
        self.pane_runtime.retain(|id, _| panes.contains(id));
        for server in self.servers.ids() {
            let sessions = self.state.session_references(server);
            if let Some(runtime) = self.servers.get_mut(server) {
                runtime.progress.retain(|id, _| sessions.contains(id));
            }
            self.sync_activity_panes(server, sessions);
        }
        for id in visible {
            if self.grids.contains_key(&id) {
                continue;
            }
            if !self.is_terminal(id) {
                continue;
            }
            self.create_terminal_view(id, cx);
        }
        self.ensure_visible(cx);
        self.sync_floats();
        self.sync_tab_windows(cx);
    }

    #[allow(clippy::too_many_lines, reason = "The pane event table stays together")]
    fn create_terminal_view(&mut self, id: PaneId, cx: &mut Context<Self>) {
        let mut terminal = self.terminal.clone();
        if let Some(font_size) = self.pane_zoom(id) {
            terminal.font_size = font_size;
        }
        let open_context = self.opener_context(id);
        let (snapshot, scroll) = self.take_hidden_screen(id);
        let metadata = self.hidden_metadata(id);
        let starting = self.state.pane_session(id).is_none();
        let state = self.pane_state(id);
        let palette = self
            .is_quick_terminal(id)
            .then(|| self.quick_theme())
            .flatten()
            .map_or(self.palette, |(_, palette)| palette);
        let view = cx.new(|cx| {
            let mut pane = TerminalPane::with_style(palette, terminal, self.style(), cx);
            pane.native_vibrancy =
                self.terminal_background.available && !self.is_quick_terminal(id);
            pane.configured_font_size = self.terminal.font_size;
            pane.copy_on_select = self.settings.clipboard.copy_on_select;
            pane.open_context = open_context;
            pane.grid = snapshot.map(Screen::Detached);
            if let Some(metadata) = metadata {
                pane.show_metadata(metadata);
            }
            if starting {
                pane.hold_title(cx);
            }
            pane.set_state(state, cx);
            if state == PaneState::Live {
                pane.scroll = scroll;
            }
            pane
        });
        let subscription = cx.subscribe(&view, move |model, _, event, cx| match event {
            PaneEvent::Title(title) => {
                let _ = model.state.set_pane_title(id, title.clone());
                model.sync_extension_events(cx);
                cx.notify();
            }
            PaneEvent::OpenLink(target) => model.open_terminal_link(id, target.clone(), cx),
            PaneEvent::ResolveLink(candidate) => {
                model.resolve_remote_link(id, candidate.clone(), cx);
            }
            PaneEvent::Upload(upload) => model.upload_to_pane(id, upload.clone(), cx),
            PaneEvent::ContextMenu(position) => {
                if model.is_quick_terminal(id) {
                    model.quick_terminal_menu(*position, cx);
                } else {
                    model.terminal_menu(id, *position, cx);
                }
            }
            PaneEvent::SelectionCopied => {
                model.show_notice(tr!("Copied to clipboard").to_string(), cx);
            }
            PaneEvent::ScrolledToTop if model.is_quick_terminal(id) => {
                model.refresh_quick_terminal(cx);
            }
            PaneEvent::Bell | PaneEvent::HeaderBackground | PaneEvent::ScrolledToTop => cx.notify(),
            PaneEvent::Focused => {
                model.blur_webviews(cx);
                if !model.is_quick_terminal(id) {
                    model.focus_pane(id, cx);
                }
            }
            PaneEvent::Navigate(forward) => model.navigate(*forward, cx),
            PaneEvent::History(request) => model.fetch_history(id, *request, cx),
            PaneEvent::ImageFrames { image, keys } => {
                model.fetch_image_frames(id, *image, keys.clone(), cx);
            }
            PaneEvent::Ack(channel, seq) => {
                model.send_channel(id, Work::Ack(*channel, *seq), cx);
            }
            PaneEvent::Search(request) => model.search(id, request.clone(), cx),
            PaneEvent::BrowsePaths => model.browse_paths(id, cx),
            PaneEvent::PathChosen(path) => model.remember_chosen_path(id, path, cx),
            PaneEvent::Viewport(size) => model.viewport(id, *size, cx),
            PaneEvent::Input(channel, bytes) => {
                crate::diagnostics::event(
                    "terminal.input",
                    format_args!(
                        "pane={id} channel={channel:?} length={} quitting={:?} retained={}",
                        bytes.len(),
                        model.quitting,
                        model.pane_retained(id)
                    ),
                );
                model.send_channel(id, Work::Input(*channel, bytes.clone()), cx);
            }
            PaneEvent::TerminalInput(channel, input) => {
                model.send_channel(id, Work::TerminalInput(*channel, input.clone()), cx);
            }
            PaneEvent::ClearScreen(channel) => {
                model.send_channel(id, Work::ClearScreen(*channel), cx);
            }
            PaneEvent::CellSize(channel, cell) => {
                model.send_channel(id, Work::CellSize(*channel, *cell), cx);
            }
            PaneEvent::Mouse(channel, event) => {
                model.send_channel(id, Work::Mouse(*channel, *event), cx);
            }
        });
        self.grids.insert(
            id,
            PaneView {
                view,
                _subscription: subscription,
            },
        );
        if !self.is_quick_terminal(id) && self.state.pane_tab(id) == self.active_tab() {
            self.focus_owner.request_active_pane();
        }
    }

    fn send_channel(&mut self, pane: PaneId, work: Work, cx: &mut Context<Self>) {
        if self.quitting == Quitting::Idle
            && !self.pane_retained(pane)
            && let Some((server, _)) = self.attachment(pane, cx)
        {
            self.send(server, work, cx);
        }
    }

    fn pane_state(&self, id: PaneId) -> PaneState {
        let server = self.state.pane_server(id).unwrap_or_else(ServerId::local);
        match self.connection(server) {
            ConnectionState::Connecting => PaneState::Connecting,
            ConnectionState::Disconnected => PaneState::Disconnected,
            ConnectionState::Ready => {
                self.pane_failure(id)
                    .map_or(PaneState::Live, |reason| PaneState::Exited {
                        reason: Some(reason),
                        unavailable: false,
                    })
            }
        }
    }

    pub(crate) fn status(&self, cx: &runtime::App) -> PaneState {
        match self.connection(self.status_server()) {
            ConnectionState::Connecting => PaneState::Connecting,
            ConnectionState::Disconnected => PaneState::Disconnected,
            ConnectionState::Ready => self
                .active_pane()
                .and_then(|id| self.terminal(&id))
                .map_or(PaneState::Live, |pane| pane.view.read(cx).state),
        }
    }

    fn apply_restore(
        &mut self,
        server: ServerId,
        sessions: &[SessionInfo],
        cx: &mut Context<Self>,
    ) {
        let ended_quick = server
            .is_local()
            .then(|| self.restore_quick_terminal(sessions, cx))
            .flatten();
        self.state.settle_session_moves(server, sessions);
        let mut plan = restore::plan(&self.state, server, sessions);
        if !self.server_supports(server, muxy_protocol::Feature::SESSION_MOVE) {
            for (moved, _) in plan.moves.drain(..) {
                plan.close.extend(
                    self.state
                        .session_panes(moved.server, moved.session)
                        .map(|pane| (pane, moved.session)),
                );
            }
        }
        for (moved, origin) in std::mem::take(&mut plan.moves) {
            self.resend_session_move(moved, origin, cx);
        }
        let active = self.active_pane();
        for (pane, _) in plan.close {
            if let Err(error) = self.state.close_ended_pane(pane) {
                self.fail(error.to_string(), cx);
                return;
            }
        }
        if active != self.active_pane() {
            self.focus_owner.request_active_pane();
        }
        self.save(cx);
        self.discard_pending(server, cx);
        self.forget_pane_loads(server);
        self.pending.retain(|_, owner| *owner != server);
        for (pane, session) in plan.restart.into_iter().chain(ended_quick) {
            self.pending.insert(pane, server);
            self.send(server, Work::ReadEndReason { pane, session }, cx);
        }
        for (id, pane) in &self.grids {
            if self.state.pane_server(*id) != Some(server) {
                continue;
            }
            let state = self.pane_state(*id);
            pane.view.update(cx, |pane, cx| pane.set_state(state, cx));
        }
        let mut starting = plan.create;
        starting.extend(
            plan.attach
                .into_iter()
                .filter_map(|(pane, _)| self.state.startup_command(pane).is_some().then_some(pane)),
        );
        for pane in starting {
            let size = self
                .terminal(&pane)
                .and_then(|pane| pane.view.read(cx).viewport())
                .unwrap_or(Size { cols: 80, rows: 24 });
            self.start_attach(pane, size, cx);
        }
        self.sync_visible(cx);
        if server.is_local() {
            self.refresh_quick_terminal(cx);
        }
    }

    fn ensure_visible(&mut self, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle {
            return;
        }
        for id in self.attached_panes() {
            let server = self.state.pane_server(id).unwrap_or_else(ServerId::local);
            if self.pending.contains_key(&id) || !self.ready(server) || !self.confirmed(server) {
                continue;
            }
            if self.pane_retained(id) {
                if !self.pane_loaded(id)
                    && let Some((_, session)) = self.state.pane_session(id)
                {
                    self.pending.insert(id, server);
                    self.send(server, Work::ReadSaved { pane: id, session }, cx);
                }
            } else if let Some(pane) = self.terminal(&id)
                && pane.view.read(cx).channel().is_none()
                && let Some(size) = pane.view.read(cx).viewport().or_else(|| {
                    self.state
                        .pane_session(id)
                        .is_none()
                        .then(|| self.estimated_viewport(id))
                        .flatten()
                })
            {
                self.start_attach(id, size, cx);
            }
        }
    }

    fn start_attach(&mut self, pane: PaneId, size: Size, cx: &mut Context<Self>) {
        let Some(server) = self.state.pane_server(pane) else {
            return;
        };
        let restoring = self
            .servers
            .get(server)
            .is_none_or(|runtime| runtime.catalog.restore.is_some());
        crate::diagnostics::event(
            "terminal.attach",
            format_args!(
                "pane={pane} server={server} size={size:?} pending={} intents={} restore={restoring} replacing={}",
                self.pending.contains_key(&pane),
                self.state.project_intents(server).len(),
                self.updates.replacing()
            ),
        );
        if self.pending.contains_key(&pane)
            || self.pane_retained(pane)
            || !self.state.project_intents(server).is_empty()
            || restoring
        {
            return;
        }
        if server.is_local() && self.updates.replacing() {
            self.updates.queued_attaches.insert(pane, size);
            return;
        }
        if !self.is_terminal(pane) {
            return;
        }
        let Some(project) = self.state.pane_project(pane) else {
            return;
        };
        if project.status() == ProjectStatus::Missing {
            return;
        }
        let directory = if self.is_quick_terminal(pane) {
            self.state
                .pane_home(pane)
                .unwrap_or_else(|| project.directory.clone())
        } else {
            project.directory.clone()
        };
        let project_id = project.id;
        let directory = self.state.prepare_creation(pane, &directory);
        let session = self.state.pane_session(pane).map(|(_, session)| session);
        let environment = if session.is_none() {
            self.creation_environment(pane, server)
        } else {
            BTreeMap::new()
        };
        let proxy = self.pane_uses_proxy(pane);
        if !self.saves.on_disk(|saved| {
            saved.creation_prepared(pane, &directory)
                && saved.pane(pane).is_some_and(|pane| pane.proxy == proxy)
        }) {
            self.save(cx);
            if session.is_none() {
                self.saves.attach_later(pane, size);
                return;
            }
        }
        self.saves.attach_sent(pane);
        let colors = (session.is_none() && self.is_quick_terminal(pane))
            .then(|| self.quick_theme())
            .flatten()
            .map(|(_, palette)| palette.terminal_colors());
        let directory = PathBuf::from(directory);
        if self.pending.insert(pane, server).is_some() {
            return;
        }
        let resume_from = session
            .is_none()
            .then(|| self.state.resume_source(pane))
            .flatten();
        self.send(
            server,
            Work::Attach {
                tag: crate::boot::attach_tag(),
                pane,
                project: project_id,
                session,
                directory,
                size,
                environment,
                colors,
                resume_from,
            },
            cx,
        );
    }

    fn viewport(&mut self, id: PaneId, size: Size, cx: &mut Context<Self>) {
        self.remember_terminal_area(id, size, cx);
        let attachment = self.attachment(id, cx);
        let server = attachment.map_or_else(
            || self.state.pane_server(id).unwrap_or_else(ServerId::local),
            |(server, _)| server,
        );
        crate::diagnostics::event(
            "terminal.viewport",
            format_args!(
                "pane={id} server={server} size={size:?} connection={:?} quitting={:?}",
                self.connection(server),
                self.quitting
            ),
        );
        if !self.ready(server) || self.quitting != Quitting::Idle {
            return;
        }
        if let Some((server, channel)) = attachment {
            self.send(server, Work::Resize(channel, size), cx);
        } else {
            self.ensure_visible(cx);
        }
    }

    fn fetch_image_frames(
        &mut self,
        pane: PaneId,
        image: u32,
        keys: Vec<u64>,
        cx: &mut Context<Self>,
    ) {
        let attached = self
            .attachment(pane, cx)
            .filter(|(server, _)| self.quitting == Quitting::Idle && self.ready(*server));
        let Some((server, channel)) = attached else {
            if let Some(pane) = self.terminal(&pane) {
                pane.view.update(cx, |pane, cx| {
                    pane.receive_image_frames(image, &keys, None, cx);
                });
            }
            return;
        };
        self.send(
            server,
            Work::ImageFrames {
                pane,
                channel,
                image,
                keys,
            },
            cx,
        );
    }

    fn fetch_history(&mut self, pane: PaneId, request: HistoryRequest, cx: &mut Context<Self>) {
        let Some((server, session)) = self.state.pane_session(pane) else {
            return;
        };
        if self.quitting != Quitting::Idle || !self.ready(server) {
            return;
        }
        let channel = self
            .attachment(pane, cx)
            .filter(|(owner, _)| *owner == server)
            .map(|(_, channel)| channel);
        if channel.is_none() && !self.pane_retained(pane) {
            return;
        }
        self.send(
            server,
            Work::History {
                pane,
                session,
                channel,
                request,
            },
            cx,
        );
    }

    fn search(&mut self, pane: PaneId, request: SearchRequest, cx: &mut Context<Self>) {
        let Some((server, session)) = self.state.pane_session(pane) else {
            return;
        };
        if self.quitting != Quitting::Idle || !self.ready(server) {
            return;
        }
        let channel = self
            .attachment(pane, cx)
            .filter(|(owner, _)| *owner == server)
            .map(|(_, channel)| channel);
        let source = match channel {
            Some(channel) => muxy_protocol::SearchSource::Live(channel),
            None if self.pane_retained(pane) => muxy_protocol::SearchSource::Saved(session),
            None => return,
        };
        self.send(
            server,
            Work::Search {
                pane,
                source,
                request,
            },
            cx,
        );
    }

    fn receive_connected(
        &mut self,
        server: ServerId,
        sessions: &[SessionInfo],
        cx: &mut Context<Self>,
    ) {
        if self
            .state
            .current_project()
            .is_some_and(|project| project.server_id == server)
        {
            self.git.reset_context();
        }
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        runtime.connection = ConnectionState::Ready;
        runtime.catalog.identified = false;
        runtime.failure = None;
        runtime.install = None;
        runtime.retry.connected();
        let failure = runtime.error.take();
        let navigation = runtime.activity.navigation.take();
        runtime.activity = activity::ActivityView::default();
        runtime.activity.navigation = navigation;
        runtime.references = None;
        runtime.names_asked.clear();
        runtime.sessions_revision = 0;
        runtime.last_channel = 0;
        self.forget_server_sessions(server, cx);
        self.close_password_prompt(server, cx);
        self.sync_preferences(cx);
        if let Some(failure) = &failure {
            self.resolve_error(failure);
        }
        if server.is_local() {
            self.resolve_outage_errors();
        }
        if let Some(message) = self.unreadable_message(server) {
            self.server_problem(server, message, cx);
        }
        if server.is_local() {
            self.forget_quick_colors();
        }
        if !self.send(server, Work::Colors(self.palette.terminal_colors()), cx) {
            return;
        }
        self.extension_client(server, cx);
        self.refresh_activity(server, cx);
        self.sync_references(cx);
        self.refresh_session_picker(cx);
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.catalog.pending = false;
            runtime.catalog.replaying = false;
            runtime.catalog.restore = Some(sessions.to_vec());
        }
        self.discard_pending(server, cx);
        self.refresh_catalog(server, cx);
        if server.is_local() && self.settings_tab.is_some() {
            self.read_server_settings(cx);
        }
        if server.is_local() {
            self.sync_clients_page(true, cx);
            self.settle_restored_access(cx);
        }
        cx.notify();
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Exhaustive routing of client worker results"
    )]
    fn receive(
        &mut self,
        (server, generation, update): (ServerId, u64, Update),
        cx: &mut Context<Self>,
    ) {
        if self.generation(server) != generation {
            return;
        }
        let local = server.is_local();
        match update {
            Update::ProjectLayouts {
                project,
                request,
                result,
            } => self.receive_project_layouts(project, request, result, cx),
            Update::ProjectLayout {
                project,
                request,
                layout,
                result,
            } => self.receive_project_layout(project, request, &layout, result, cx),
            Update::Activity(result) => self.receive_activity(server, result, cx),
            Update::ActivityClaimed(result) => self.deliver_activity(server, result),
            Update::ActivityAcknowledged { ids, result } => {
                self.activity_acknowledged(server, &ids, result, cx);
            }
            Update::Git { request, result } => self.receive_git(&request, result, cx),
            Update::ProjectSessions { project, result } => {
                self.receive_session_page(project, result, cx);
            }
            Update::SessionLocated { session, result } => {
                if local
                    && self.unowned_quick_session() == Some(session)
                    && let Ok(owner) = &result
                {
                    if let Some(info) = owner {
                        self.state
                            .settle_session_moves(server, std::slice::from_ref(info));
                        self.save(cx);
                        self.ensure_visible(cx);
                    } else {
                        self.close_ended_quick_terminal(cx);
                    }
                }
                self.receive_located_session(server, session, result, cx);
            }
            Update::CreationCancelled { operation, result } => {
                self.receive_creation_cancelled(server, operation, result, cx);
            }
            Update::Catalog(result) => self.receive_catalog(server, result, cx),
            Update::WorktreeTabsRejected(error) => {
                Self::worktree_tabs_rejected(server, &error, cx);
            }
            Update::WorktreeHidden {
                project,
                hidden,
                result,
            } => self.receive_worktree_hidden(server, project, hidden, result, cx),
            Update::ProjectDirectory { token, result } => {
                self.receive_project_folder(server, token, result, cx);
            }
            Update::RestoreSessions(result) if local => self.receive_restore_sessions(result, cx),
            Update::ProjectMutated { operation, result } => {
                self.receive_project_mutation(server, operation, result, cx);
            }
            Update::ServerInfo(info, features) => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.info = Some(info.clone());
                    runtime.features = features;
                }
                self.report_worktree_tabs(cx);
                if local {
                    self.receive_server_info(info, cx);
                } else {
                    self.receive_remote_info(server, cx);
                }
            }
            Update::ServerChecked(result) if local => self.receive_server_update(result, cx),
            Update::ServerSettings(result) if local => self.receive_server_settings(result, cx),
            Update::RemoteAccess(result) if local => self.receive_remote_access(result, cx),
            Update::Pairing(result) if local => self.receive_pairing(result, cx),
            Update::ServerStopped { restart, result } => {
                self.receive_server_stopped(server, restart, result, cx);
            }
            Update::PreparedForInstall(result) if local => {
                self.receive_update_prepared(result, cx);
            }
            Update::RestartedIfIdle(result) => self.receive_idle_restart(server, &result, cx),
            Update::Search {
                pane,
                request,
                result,
            } => self.receive_search(pane, &request, result, cx),
            Update::Connected(sessions) => {
                if local {
                    self.updates.sessions = sessions.len();
                }
                self.receive_connected(server, &sessions, cx);
                if local {
                    self.reconcile_server_update(cx);
                }
            }
            Update::ConnectFailed(error, reason) => {
                if local {
                    self.update_connect_failed();
                }
                let unasked = self
                    .servers
                    .get(server)
                    .is_some_and(|runtime| runtime.retry.unasked);
                self.disconnect(server, cx);
                let error = self
                    .name_unpaired(server, reason)
                    .or_else(|| self.name_refused_password(server, reason))
                    .unwrap_or(error);
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.failure = reason;
                    runtime.error = Some(error.clone());
                }
                if reason == Some(muxy_client::RemoteReason::AuthenticationFailed) {
                    self.servers.passwords.forget(server);
                }
                if reason == Some(muxy_client::RemoteReason::Incompatible) {
                    self.explain_incompatible(server, cx);
                }
                self.schedule_reconnect(server, reason, cx);
                if self.asking_password_for(server) {
                    if reason == Some(muxy_client::RemoteReason::AuthenticationFailed) {
                        self.retype_password(server, cx);
                    }
                } else {
                    if let Some(pending) = self
                        .pending_remote
                        .filter(|pending| pending.server == server)
                    {
                        self.pending_remote = None;
                        self.report_dropped_request(pending, &error, cx);
                    }
                    self.forget_session_link(server);
                }
                self.resume_folders(server, cx);
                self.sync_preferences(cx);
                if local {
                    self.refresh_quick_terminal(cx);
                    if !unasked {
                        self.fail(error, cx);
                    }
                }
            }
            Update::Attached {
                pane,
                session,
                attachment,
                created,
            } => {
                self.receive_attached(server, pane, session, attachment, created, cx);
            }
            Update::AttachFailed {
                pane,
                session,
                created,
                error,
            } => self.receive_attach_failed(server, pane, session, created, &error, cx),
            Update::Saved { pane, result } => self.receive_saved(pane, result, cx),
            Update::EndReason {
                pane,
                session,
                result,
            } => self.receive_end_reason(server, pane, session, &result, cx),
            Update::History {
                pane,
                request,
                result,
            } => {
                if let Some(pane) = self.terminal(&pane) {
                    pane.view
                        .update(cx, |pane, cx| pane.receive_history(request, result, cx));
                }
            }
            Update::ImageFrames {
                pane,
                image,
                keys,
                result,
            } => {
                if let Some(pane) = self.terminal(&pane) {
                    pane.view.update(cx, |pane, cx| {
                        pane.receive_image_frames(image, &keys, result.ok(), cx);
                    });
                }
            }
            Update::ReferencesSynced(Err(muxy_client::ClientError::Disconnected)) => {
                self.disconnect(server, cx);
            }
            Update::ReferencesSynced(Err(error)) => {
                self.disconnect(server, cx);
                self.server_problem(
                    server,
                    tr!("Could not register open terminals: %@", error.to_string()).to_string(),
                    cx,
                );
            }
            Update::Discarded { session, result } => {
                self.receive_discarded(server, session, result, cx);
            }
            Update::SessionNamed {
                session,
                name,
                result,
            } => self.receive_session_named(server, session, name, result, cx),
            Update::SessionMoved { session, result } => {
                self.session_moved(server, session, result, cx);
            }
            Update::CloseChecked {
                check,
                session,
                result,
            } => self.receive_close_checked(check, session, result, cx),
            Update::EndedAll(result) if local => self.finish_end_all(result, cx),
            Update::Flushed if self.quitting == Quitting::Preserve => {
                if self.flushed(server, cx) {
                    if self.save_now(cx) {
                        cx.quit();
                    } else {
                        self.quitting = Quitting::Idle;
                    }
                }
            }
            Update::Flushed if self.quitting == Quitting::Update => {
                self.flush_before_update(server, cx);
            }
            Update::ReferencesSynced(Ok(()))
            | Update::RestoreSessions(_)
            | Update::Flushed
            | Update::ServerChecked(_)
            | Update::ServerSettings(_)
            | Update::RemoteAccess(_)
            | Update::Pairing(_)
            | Update::PreparedForInstall(_)
            | Update::EndedAll(_) => {}
            Update::CloseSessionPanes(session) => self.close_ended_session(server, session, cx),
            Update::Event(event) => self.receive_event(server, event, cx),
            Update::Error(error) => self.server_problem(server, error, cx),
        }
        cx.notify();
    }

    fn receive_attached(
        &mut self,
        server: ServerId,
        pane: PaneId,
        session: SessionId,
        attachment: muxy_client::Attachment,
        created: bool,
        cx: &mut Context<Self>,
    ) {
        crate::diagnostics::event(
            "terminal.attached",
            format_args!(
                "pane={pane} server={server} session={session:?} channel={:?} created={created} visible={} detached_pending={}",
                attachment.terminal.channel(),
                self.terminal(&pane).is_some(),
                self.detached_pending.contains(&pane)
            ),
        );
        self.pending.remove(&pane);
        self.state.forget_starting_proxy(pane);
        if let Some(runtime) = self.servers.get_mut(server) {
            runtime.last_channel = runtime.last_channel.max(attachment.terminal.channel().0);
        }
        let detached = self.detached_pending.remove(&pane);
        if detached {
            if let Some(runtime) = self.servers.get_mut(server) {
                runtime.references = None;
            }
            self.sync_references(cx);
        }
        if self.state.pane_server(pane) != Some(server)
            || self.state.set_pane_session(pane, Some(session)).is_err()
        {
            if created && !detached {
                self.discard_created(server, session, cx);
            } else {
                self.send(server, Work::Detach(attachment.terminal.channel()), cx);
                self.dismiss_session(server, session, cx);
            }
            return;
        }
        if server.is_local() && self.is_quick_terminal(pane) {
            self.refresh_quick_terminal(cx);
        }
        let command = self.state.take_startup_command(pane);
        let saved = if command.is_some() {
            self.save_now(cx)
        } else {
            self.save(cx);
            false
        };
        self.sync_references(cx);
        if let Some(command) = command
            && (!saved
                || !self.send(
                    server,
                    Work::Input(
                        attachment.terminal.channel(),
                        format!("{command}\r").into_bytes(),
                    ),
                    cx,
                ))
        {
            let _ = self.state.set_startup_command(pane, &command);
            self.save(cx);
        }
        if let Some(input) = self.take_pending_agent_switch(pane) {
            self.send(
                server,
                Work::Input(attachment.terminal.channel(), input),
                cx,
            );
        }
        if let Some(view) = self.terminal(&pane).map(|pane| pane.view.clone()) {
            let channel = attachment.terminal.channel();
            let size = view.update(cx, |pane, cx| pane.attach(server, attachment, cx));
            if let Some(size) = size {
                self.send(server, Work::Resize(channel, size), cx);
            }
        } else {
            self.send(server, Work::Detach(attachment.terminal.channel()), cx);
            let metadata = muxy_protocol::SessionMetadata {
                title: attachment.title,
                directory: attachment.directory,
                process: attachment.process,
            };
            let _ = self.state.set_pane_title(
                pane,
                muxy_app_core::title::derive(
                    &metadata.title,
                    metadata.process.as_ref(),
                    &metadata.directory,
                ),
            );
            self.keep_hidden_metadata(pane, metadata);
            self.refresh_hidden_screen(pane, attachment.terminal.grid);
        }
    }

    fn receive_attach_failed(
        &mut self,
        server: ServerId,
        pane: PaneId,
        session: Option<SessionId>,
        created: bool,
        error: &muxy_client::ClientError,
        cx: &mut Context<Self>,
    ) {
        crate::diagnostics::event(
            "terminal.attach_failed",
            format_args!(
                "pane={pane} server={server} session={session:?} created={created} error_kind={:?}",
                std::mem::discriminant(error)
            ),
        );
        self.pending.remove(&pane);
        let detached = self.detached_pending.remove(&pane);
        if detached {
            if let Some(runtime) = self.servers.get_mut(server) {
                runtime.references = None;
            }
            self.sync_references(cx);
        }
        if let Some(session) = session {
            self.state.forget_starting_proxy(pane);
            if self.state.pane_server(pane) != Some(server)
                || self.state.set_pane_session(pane, Some(session)).is_err()
            {
                if created && !detached {
                    self.discard_created(server, session, cx);
                } else {
                    self.dismiss_session(server, session, cx);
                }
                return;
            }
            self.save(cx);
        }
        if self.state.pane_tab(pane).is_none() && !self.is_quick_terminal(pane) {
            return;
        }
        self.name_untitled(pane);
        if session.is_none()
            && matches!(error, muxy_client::ClientError::Server(reply) if reply.code == muxy_protocol::ErrorCode::BadPath)
            && self.state.pane_session(pane).is_none()
            && self.state.starts_outside_project(pane)
        {
            self.renew_ended_pane(server, pane, false, cx);
        } else if missing_session(error) {
            let Some((_, session)) = self.state.pane_session(pane) else {
                return;
            };
            if self.pane_retained(pane) {
                self.ensure_visible(cx);
            } else {
                self.set_pane_vanished(pane);
                self.pending.insert(pane, server);
                self.send(server, Work::ReadEndReason { pane, session }, cx);
            }
        } else {
            self.fail(self.server_message(server, &error.to_string()), cx);
        }
    }

    fn receive_tab_close_checked(
        &mut self,
        session: SessionId,
        running: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
        self.pending_close = None;
        let Some(request) = &self.close_request else {
            return;
        };
        let shown = request
            .ending
            .get(request.checking)
            .filter(|&&(pane, server, checked)| {
                checked == session && self.state.pane_session(pane) == Some((server, session))
            })
            .map(|&(pane, _, _)| pane);
        let Some(pane) = shown else {
            self.close_request = None;
            return;
        };
        match running {
            Ok(Some(program)) => {
                if let Some(request) = &mut self.close_request {
                    request.busy.push((pane, program));
                }
                self.advance_close(cx);
            }
            Ok(None) => self.advance_close(cx),
            Err(message) => {
                self.close_request = None;
                self.fail(message, cx);
            }
        }
    }

    fn advance_close(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = &mut self.close_request {
            request.checking += 1;
        }
        self.check_next_close(cx);
    }

    fn receive_end_reason(
        &mut self,
        server: ServerId,
        pane: PaneId,
        session: SessionId,
        result: &Result<muxy_protocol::SavedScreen, muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        self.pending.remove(&pane);
        if self.state.pane_session(pane) != Some((server, session)) {
            return;
        }
        if !self.ready(server) {
            return;
        }
        let vanished = self.take_pane_vanished(pane);
        if self.pane_retained(pane) {
            self.ensure_visible(cx);
            return;
        }
        let ended_this_run = result.as_ref().is_ok_and(|screen| screen.ended_this_run);
        match result.as_ref().map(|screen| screen.reason) {
            Ok(Some(reason))
                if failed_exit(reason)
                    && (vanished || ended_this_run || matches!(reason, ExitReason::Exited(_))) =>
            {
                self.keep_failed_session(server, session, reason, cx);
            }
            Ok(Some(ExitReason::Exited(_) | ExitReason::Ended)) => {
                self.close_ended_session(server, session, cx);
            }
            _ if vanished || self.is_quick_terminal(pane) => {
                self.close_ended_session(server, session, cx);
            }
            _ => self.renew_ended_pane(server, pane, true, cx),
        }
    }

    fn renew_ended_pane(
        &mut self,
        server: ServerId,
        pane: PaneId,
        last_folder: bool,
        cx: &mut Context<Self>,
    ) {
        let size = self
            .terminal(&pane)
            .and_then(|pane| pane.view.read(cx).viewport())
            .unwrap_or(Size { cols: 80, rows: 24 });
        let active = self.active_pane();
        let local = server.is_local();
        let renewed = match self
            .state
            .renew_ended_terminal(pane, |folder| last_folder && (!local || folder.is_dir()))
        {
            Ok(renewed) => renewed,
            Err(error) => {
                self.fail(error.to_string(), cx);
                return;
            }
        };
        if active != self.active_pane() {
            self.focus_owner.request_active_pane();
        }
        self.changed(cx);
        if self
            .state
            .pane_project(renewed)
            .is_some_and(|project| project.status() == ProjectStatus::Available)
        {
            self.start_attach(renewed, size, cx);
        }
    }

    fn receive_saved(
        &mut self,
        pane: PaneId,
        result: Result<muxy_protocol::SavedScreen, muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        self.pending.remove(&pane);
        if self.state.pane_tab(pane).is_none() && !self.is_quick_terminal(pane) {
            return;
        }
        self.set_pane_loaded(pane, true);
        if let Some(view) = self.terminal(&pane).map(|pane| pane.view.clone()) {
            match result {
                Ok(screen) => view.update(cx, |pane, cx| pane.restore(screen, cx)),
                Err(error) => {
                    let reason = self.pane_failure(pane);
                    view.update(cx, |pane, cx| {
                        pane.set_state(
                            PaneState::Exited {
                                reason,
                                unavailable: true,
                            },
                            cx,
                        );
                    });
                    if !matches!(&error, muxy_client::ClientError::Server(reply) if reply.code == muxy_protocol::ErrorCode::SavedContentUnavailable)
                    {
                        self.fail(
                            tr!("Could not restore terminal output: %@", error.to_string())
                                .to_string(),
                            cx,
                        );
                    }
                }
            }
        } else {
            self.set_pane_loaded(pane, false);
        }
    }

    fn receive_progress(
        &mut self,
        server: ServerId,
        session: SessionId,
        progress: muxy_protocol::SessionProgress,
        cx: &mut Context<Self>,
    ) {
        if !self.state.session_references(server).contains(&session) {
            return;
        }
        let Some(runtime) = self.servers.get_mut(server) else {
            return;
        };
        let previous = runtime
            .progress
            .insert(session, progress)
            .unwrap_or_default();
        if progress.completed > previous.completed
            && !runtime
                .activity
                .snapshot
                .agents
                .iter()
                .any(|agent| agent.session == session)
        {
            let active = self.active_pane();
            let panes: Vec<_> = self.state.session_panes(server, session).collect();
            for pane in panes {
                let shown_quick = self.quick.visible && self.is_quick_terminal(pane);
                if Some(pane) != active && !shown_quick {
                    self.set_pane_completed(pane, true);
                }
            }
        }
        cx.notify();
    }

    fn receive_session_metadata(
        &mut self,
        server: ServerId,
        session: SessionId,
        metadata: &muxy_protocol::SessionMetadata,
        cx: &mut Context<Self>,
    ) {
        let title = muxy_app_core::title::derive(
            &metadata.title,
            metadata.process.as_ref(),
            &metadata.directory,
        );
        self.keep_session_metadata(server, session, metadata, cx);
        let panes: Vec<_> = self.state.session_panes(server, session).collect();
        if panes.is_empty() {
            return;
        }
        let mut moved = false;
        for pane in panes {
            let held = self
                .terminal(&pane)
                .map(|terminal| terminal.view.read(cx).title_held());
            if held != Some(true) {
                let _ = self.state.set_pane_title(pane, title.clone());
            }
            if held.is_none() {
                self.keep_hidden_metadata(pane, metadata.clone());
            }
            moved |= self.state.remember_directory(pane, &metadata.directory);
        }
        if moved {
            self.save_soon(cx);
        }
        self.sync_extension_events(cx);
        cx.notify();
    }

    fn receive_event(&mut self, server: ServerId, event: ClientEvent, cx: &mut Context<Self>) {
        let local = server.is_local();
        match event {
            ClientEvent::SessionMetadata { session, metadata } => {
                self.receive_session_metadata(server, session, &metadata, cx);
            }
            ClientEvent::ActivityChanged { revision } => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.activity.dirty = runtime.activity.dirty.max(revision);
                }
                self.refresh_activity(server, cx);
            }
            ClientEvent::Progress { session, progress } => {
                self.receive_progress(server, session, progress, cx);
            }
            ClientEvent::FilesChanged { project, changes } => {
                self.extension_files_changed(project, changes, cx);
            }
            ClientEvent::GitChanged { project } => {
                self.extension_git_changed(project, cx);
                self.git_invalidated(project, cx);
            }
            ClientEvent::SessionsChanged { revision } => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.sessions_revision = runtime.sessions_revision.max(revision);
                }
                self.refresh_existing_sessions(cx);
            }
            ClientEvent::CatalogChanged { revision } => {
                if let Some(runtime) = self.servers.get_mut(server) {
                    runtime.catalog.dirty = runtime.catalog.dirty.max(revision);
                }
                self.refresh_catalog(server, cx);
                self.refresh_session_picker(cx);
            }
            ClientEvent::RemoteAccessChanged { .. } if local => self.remote_access_changed(cx),
            ClientEvent::Frame { channel, frame } => {
                let seq = match self.attached_pane(server, channel, cx) {
                    Some((id, pane)) => {
                        let agent_running = self.pane_agent(id).is_some();
                        pane.update(cx, |pane, cx| {
                            pane.agent_running = agent_running;
                            pane.apply(&frame, cx)
                        })
                    }
                    None => self
                        .servers
                        .get(server)
                        .is_some_and(|runtime| channel.0 <= runtime.last_channel)
                        .then_some(frame.seq),
                };
                if let Some(seq) = seq {
                    self.send(server, Work::Ack(channel, seq), cx);
                }
            }
            ClientEvent::SessionEnded { session, reason } => {
                if local {
                    self.updates.sessions = self.updates.sessions.saturating_sub(1);
                }
                if reason == ExitReason::ServerStopped {
                    self.forget_session_activity(server, session, cx);
                } else if failed_exit(reason) {
                    self.keep_failed_session(server, session, reason, cx);
                } else {
                    self.close_ended_session(server, session, cx);
                }
                self.refresh_session_picker(cx);
                if local {
                    self.reconcile_server_update(cx);
                } else {
                    self.restart_for_update(server, cx);
                }
            }
            ClientEvent::ServerRestarting if local => self.expect_server_restart(),
            ClientEvent::RemoteAccessChanged { .. }
            | ClientEvent::ServerRestarting
            | ClientEvent::Attached { .. } => {}
            ClientEvent::Disconnected if local => self.receive_disconnect(cx),
            ClientEvent::Disconnected => {
                self.disconnect(server, cx);
                self.schedule_reconnect(server, None, cx);
            }
            ClientEvent::Metadata { channel, event } => {
                if let Some(pane) = self.attached_view(server, channel, cx) {
                    pane.update(cx, |pane, cx| pane.metadata(event, cx));
                }
            }
            ClientEvent::ClipboardWrite { channel, write } => {
                if let Some(pane) = self.attached_view(server, channel, cx)
                    && let Some(text) = write.take()
                {
                    pane.update(cx, |pane, cx| {
                        pane.metadata(muxy_protocol::MetadataEvent::ClipboardWrite(text), cx);
                    });
                }
            }
        }
    }

    fn attached_pane(
        &self,
        server: ServerId,
        channel: muxy_protocol::ChannelId,
        cx: &runtime::App,
    ) -> Option<(PaneId, Entity<TerminalPane>)> {
        self.grids
            .iter()
            .find(|(_, pane)| pane.view.read(cx).attachment() == Some((server, channel)))
            .map(|(id, pane)| (*id, pane.view.clone()))
    }
    fn attached_view(
        &self,
        server: ServerId,
        channel: muxy_protocol::ChannelId,
        cx: &runtime::App,
    ) -> Option<Entity<TerminalPane>> {
        self.grids
            .values()
            .find(|pane| pane.view.read(cx).attachment() == Some((server, channel)))
            .map(|pane| pane.view.clone())
    }

    fn keep_failed_session(
        &mut self,
        server: ServerId,
        session: SessionId,
        reason: ExitReason,
        cx: &mut Context<Self>,
    ) {
        self.forget_session_activity(server, session, cx);
        if let Some(progress) = self
            .servers
            .get_mut(server)
            .and_then(|runtime| runtime.progress.get_mut(&session))
            && progress
                .progress
                .is_some_and(|current| current.state != ProgressState::Error)
        {
            progress.progress = None;
        }
        let panes: Vec<_> = self
            .state
            .session_panes(server, session)
            .filter(|pane| !self.pane_retained(*pane))
            .collect();
        for pane in panes {
            if let Err(error) = self.state.set_pane_failure(pane, reason) {
                self.fail(error.to_string(), cx);
                continue;
            }
            self.set_pane_loaded(pane, false);
            if let Some(view) = self.terminal(&pane).map(|pane| pane.view.clone()) {
                let state = self.pane_state(pane);
                view.update(cx, |pane, cx| pane.set_state(state, cx));
            }
        }
        self.save(cx);
        self.ensure_visible(cx);
        cx.notify();
    }

    fn close_ended_session(
        &mut self,
        server: ServerId,
        session: SessionId,
        cx: &mut Context<Self>,
    ) {
        self.forget_session_activity(server, session, cx);
        if !self.state.session_references(server).contains(&session) {
            return;
        }
        if server.is_local()
            && self
                .state
                .quick_terminal()
                .is_some_and(|pane| pane.session() == Some(session))
        {
            self.close_ended_quick_terminal(cx);
        }
        let active = self.active_pane();
        if let Err(error) = self.state.close_session_panes(server, session) {
            self.fail(error.to_string(), cx);
            return;
        }
        if self.close_request.as_ref().is_some_and(|request| {
            request
                .panes
                .iter()
                .any(|pane| self.state.pane_tab(*pane).is_none())
        }) && let Some(request) = self.close_request.take()
        {
            self.pending_close = None;
            if let Some(dialog) = request.dialog {
                self.dismiss_dialog(dialog, cx);
            }
        }
        if active != self.active_pane() {
            self.focus_owner.request_active_pane();
        }
        self.changed(cx);
        self.discard_pending(server, cx);
    }

    fn receive_search(
        &mut self,
        pane: PaneId,
        request: &SearchRequest,
        result: Result<muxy_protocol::SearchPage, muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.terminal(&pane) {
            pane.view
                .update(cx, |pane, cx| pane.receive_search(request, result, cx));
        }
    }

    fn finish_end_all(
        &mut self,
        result: Result<(), muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        self.quitting = Quitting::Idle;
        if let Err(error) = result {
            self.fail(
                tr!("Could not end all sessions: %@", error.to_string()).to_string(),
                cx,
            );
            self.ensure_visible(cx);
            return;
        }
        let local = ServerId::local();
        let cleared = self.transact(
            |state| {
                state.clear_terminal_panes(local)?;
                for session in state.pending_discards(local).to_vec() {
                    state.complete_discard(local, session);
                }
                Ok::<_, muxy_app_core::AppError>(())
            },
            cx,
        );
        match cleared {
            Ok(Some(())) => cx.quit(),
            Ok(None) => self.sync_visible(cx),
            Err(error) => self.fail(
                tr!("Could not clear terminal panes: %@", error.to_string()).to_string(),
                cx,
            ),
        }
    }

    pub(crate) fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.set_banner_error(Some(error));
        cx.notify();
    }
}

impl Drop for AppModel {
    fn drop(&mut self) {
        self.saves.write_last(&self.path, &self.state);
        self.stop_workers();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    mod capabilities;
    mod webviews;
    use muxy_protocol::ExitReason;
    mod active;
    mod activity;
    mod adoption;
    mod agent_sessions;
    mod agents_panel;
    mod ai;
    mod background;
    #[cfg(not(windows))]
    mod browsers;
    mod commands;
    mod composer;
    mod coverage;
    mod detach;
    mod dialogs;
    mod extension_authoring;
    mod failed_exits;
    #[cfg(not(windows))]
    mod file_openers;
    mod find;
    mod floating;
    mod floating_tabs;
    mod focus;
    mod git;
    mod hidden_worktrees;
    mod insert_path;
    mod layout_drag;
    mod links;
    #[cfg(unix)]
    mod manage_servers;
    mod menu_bar;
    mod menu_keys;
    mod names;
    mod navigation;
    mod new_tab;
    mod new_tab_list;
    #[cfg(target_os = "macos")]
    mod no_top_bar;
    mod notices;
    mod onboarding;
    mod pane_titles;
    mod preferences;
    mod project_apps;
    mod project_folder;
    mod project_layouts;
    mod project_order;
    mod projects;
    mod proxy;
    mod quick_terminal;
    #[cfg(unix)]
    mod remote_parity;
    mod saves;
    #[cfg(target_os = "macos")]
    mod screenshots;
    mod servers;
    mod session_links;
    mod session_names;
    mod session_ownership;
    mod session_show;
    mod sidebar_filter;
    mod sidebar_layout;
    mod sidebar_peek;
    mod splits;
    mod status_and_sidebar;
    mod support;
    mod tab_groups;
    mod tab_list;
    mod tab_list_drag;
    mod tab_menu;
    mod tab_sidebar;
    mod tab_strip;
    mod tab_windows;
    mod tips;
    #[cfg(target_os = "macos")]
    mod top_bar_menu;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    mod updates;
    mod window_title;
    pub(in crate::model) mod worktrees;

    use std::io;
    use std::time::Duration;

    use muxy_app_core::store;
    use muxy_ui::runtime::{Keystroke, Modifiers, TestAppContext, VisualTestContext, px, size};

    use super::*;
    pub(crate) use support::*;

    pub(in crate::model) fn local_home_directory() -> muxy_protocol::ServerPath {
        muxy_protocol::ServerPath::from(
            muxy_core::paths::home_dir()
                .expect("home directory")
                .as_path(),
        )
    }

    pub(in crate::model) fn first_project(state: &AppState) -> &muxy_app_core::Project {
        &state.projects()[0]
    }

    pub(in crate::model) fn project_id(state: &AppState) -> ProjectId {
        state.projects()[0].id
    }

    pub(in crate::model) fn home_project(state: &AppState) -> &muxy_app_core::Project {
        state.home_project(ServerId::local()).expect("home project")
    }

    pub(in crate::model) fn send_local_catalog(model: &mut AppModel, cx: &mut Context<AppModel>) {
        let page = muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::from_u128(1),
            home_directory: local_home_directory(),
            revision: model.state.catalog_revision(ServerId::local()) + 1,
            projects: model
                .state
                .projects()
                .iter()
                .filter(|project| project.server_id.is_local())
                .map(muxy_app_core::Project::descriptor)
                .collect(),
            next: None,
        };
        model.receive_catalog(ServerId::local(), Ok(page), cx);
    }

    fn acknowledge_close(model: &mut AppModel, cx: &mut Context<AppModel>) {
        while let Some(check) = model.pending_close {
            let request = model.close_request.as_ref().expect("close request");
            let (pane, _, session) = request.ending[request.checking];
            let process = model
                .terminal(&pane)
                .and_then(|pane| pane.view.read(cx).process.clone());
            model.receive(
                (
                    ServerId::local(),
                    model.servers.local.generation,
                    Update::CloseChecked {
                        check,
                        session,
                        result: Ok(process),
                    },
                ),
                cx,
            );
        }
    }

    fn ended_screen(reason: ExitReason) -> muxy_protocol::SavedScreen {
        muxy_protocol::SavedScreen {
            reason: Some(reason),
            ..saved_screen()
        }
    }

    fn saved_screen() -> muxy_protocol::SavedScreen {
        muxy_protocol::SavedScreen {
            graphics: muxy_protocol::Graphics::default(),
            size: Size { cols: 80, rows: 24 },
            rows: (0..24)
                .map(|index| muxy_protocol::Row {
                    index,
                    runs: if index == 0 {
                        vec![muxy_protocol::Run {
                            text: "final marker".into(),
                            width: 12,
                            style: muxy_protocol::Style::default(),
                        }]
                    } else {
                        vec![]
                    },
                })
                .collect(),
            cursor: muxy_protocol::Cursor {
                shape: muxy_protocol::CursorShape::default(),
                row: 0,
                col: 12,
                visible: true,
            },
            reason: Some(ExitReason::Exited(0)),
            ended_this_run: false,
        }
    }

    fn missing_session_error() -> muxy_client::ClientError {
        muxy_client::ClientError::Server(muxy_protocol::ErrorReply {
            code: muxy_protocol::ErrorCode::UnknownSession,
            message: "session exited before attachment".into(),
        })
    }

    #[muxy_ui::test]
    fn exit_before_first_attachment_closes_and_persists_the_tab(cx: &mut TestAppContext) {
        let (boot, requests) = stub_boot(state_with_project());
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            model.new_tab(cx);
            let pane = model.active_pane().expect("pane");
            let session = SessionId::new(42).expect("session");
            model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::AttachFailed {
                        pane,
                        session: Some(session),
                        created: true,
                        error: missing_session_error(),
                    },
                ),
                cx,
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::EndReason {
                        pane,
                        session,
                        result: Ok(ended_screen(ExitReason::Exited(0))),
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs, []);
            assert!(model.terminal(&pane).is_none());
            let work: Vec<_> = drain_work(&requests);
            assert!(
                !work
                    .iter()
                    .any(|work| matches!(work, Work::ReadSaved { .. } | Work::Discard(..)))
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Saved {
                        pane,
                        result: Ok(saved_screen()),
                    },
                ),
                cx,
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Attached {
                        pane,
                        session,
                        attachment: attachment(),
                        created: false,
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs, []);
            let restored = saved_state(model, cx);
            assert_eq!(first_project(&restored).tabs, []);
            assert_eq!(
                restore::plan(&restored, ServerId::local(), &[]),
                restore::RestorePlan::default()
            );
        });
    }

    #[muxy_ui::test]
    fn disconnected_close_removes_the_tab_and_retries_cleanup_after_reload(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        let tab = state.open_terminal_tab(project_id(&state)).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("session");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        let saved = view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::Disconnected),
                ),
                cx,
            );
            model.close_tab(tab, cx);
            assert_eq!(first_project(&model.state).tabs, []);
            assert!(model.error.is_none());
            assert_eq!(model.state.pending_discards(ServerId::local()), &[session]);
            assert!(
                !requests
                    .try_iter()
                    .any(|(_, work)| matches!(work, Work::Discard(_, _)))
            );
            saved_state(model, cx)
        });
        let (boot, requests) = stub_boot(saved);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project: ProjectId::from_u128(1),
                        id: session,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            assert_eq!(first_project(&model.state).tabs, []);
            let work: Vec<_> = drain_work(&requests);
            assert!(
                work.iter()
                    .any(|work| matches!(work, Work::Discard(id, _) if *id == session))
            );
            assert!(!work.iter().any(|work| matches!(work, Work::Attach { .. })));
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Discarded {
                        session,
                        result: Ok(()),
                    },
                ),
                cx,
            );
            assert_eq!(
                saved_state(model, cx).pending_discards(ServerId::local()),
                []
            );
        });
    }

    #[muxy_ui::test]
    fn connected_close_removes_tab_immediately_and_survives_a_lost_reply(cx: &mut TestAppContext) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let tab = state.open_terminal_tab(home).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("session");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let other = state.open_terminal_tab(home).expect("other tab");
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project: home,
                        id: session,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            model.settings.window.confirm_running_process = false;
            model.close_tab(tab, cx);
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert_eq!(model.active_tab(), Some(other));
            assert_eq!(
                store::load(&model.path)
                    .expect("persisted close")
                    .pending_discards(ServerId::local()),
                &[session]
            );
            assert!(
                requests
                    .try_iter()
                    .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Discarded {
                        session,
                        result: Err(muxy_client::ClientError::Disconnected),
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert_eq!(model.state.pending_discards(ServerId::local()), &[session]);
            assert!(model.error.is_none());
            model.connect(cx);
            connect_local(model, cx);
            assert!(
                requests
                    .try_iter()
                    .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
            );
            model.receive(
                (
                    ServerId::local(),
                    2,
                    Update::Discarded {
                        session,
                        result: Ok(()),
                    },
                ),
                cx,
            );
            assert_eq!(model.state.pending_discards(ServerId::local()), []);
        });
    }

    #[muxy_ui::test]
    fn dismissed_cleanup_failure_stays_dismissed_across_retries_and_clears_on_success(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let tab = state.open_terminal_tab(home).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("session");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        state.open_terminal_tab(home).expect("other tab");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project: home,
                        id: session,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            model.settings.window.confirm_running_process = false;
            model.close_tab(tab, cx);
            let discarded = |result| (ServerId::local(), 1, Update::Discarded { session, result });
            model.receive(discarded(Err(muxy_client::ClientError::Timeout)), cx);
            assert!(model.visible_error().is_some());
            model.dismiss_problem(cx);
            assert!(model.visible_error().is_none());
            model.receive(
                discarded(Err(muxy_client::ClientError::Protocol("stale".into()))),
                cx,
            );
            assert!(model.visible_error().is_none());
            assert_eq!(model.state.pending_discards(ServerId::local()), &[session]);
            model.receive(discarded(Ok(())), cx);
            assert_eq!(model.state.pending_discards(ServerId::local()), []);
            assert!(model.error.is_none());
        });
    }

    #[muxy_ui::test]
    fn reconnecting_lets_a_pending_cleanup_failure_be_reported_again(cx: &mut TestAppContext) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let tab = state.open_terminal_tab(home).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("session");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        state.open_terminal_tab(home).expect("other tab");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project: home,
                        id: session,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            model.settings.window.confirm_running_process = false;
            model.close_tab(tab, cx);
            let discarded = |result| (ServerId::local(), 1, Update::Discarded { session, result });
            model.receive(discarded(Err(muxy_client::ClientError::Timeout)), cx);
            assert!(
                model
                    .servers
                    .get(ServerId::local())
                    .is_some_and(|runtime| runtime.catalog.cleanup_failure.is_some())
            );
            model.disconnect(ServerId::local(), cx);
            model.connect_server(ServerId::local(), cx);
            assert!(
                model
                    .servers
                    .get(ServerId::local())
                    .is_some_and(|runtime| runtime.catalog.cleanup_failure.is_none())
            );
        });
    }

    #[muxy_ui::test]
    fn session_status_changes_preserve_the_final_rows_in_the_viewport(cx: &mut TestAppContext) {
        let mut state = state_with_project();
        state.open_terminal_tab(project_id(&state)).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("session");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        cx.simulate_resize(size(px(800.0), px(600.0)));
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project: ProjectId::from_u128(1),
                        id: session,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            attach(model, pane, attachment(), cx);
        });
        cx.run_until_parked();
        let terminal = view.read_with(cx, |model, _| {
            model.terminal(&pane).expect("terminal").view.clone()
        });
        let live = terminal.read_with(cx, |pane, _| pane.viewport().expect("viewport"));
        assert!(crate::views::disconnected::label(PaneState::Live).is_none());
        terminal.update(cx, |pane, cx| {
            let mut screen = saved_screen();
            screen.size = live;
            screen.cursor.row = live.rows - 1;
            screen.rows = (0..live.rows)
                .map(|index| muxy_protocol::Row {
                    index,
                    runs: vec![muxy_protocol::Run {
                        text: format!("row-{index:03}"),
                        width: 7,
                        style: muxy_protocol::Style::default(),
                    }],
                })
                .collect();
            pane.restore(screen, cx);
        });
        for state in [
            PaneState::Exited {
                reason: Some(ExitReason::Exited(0)),
                unavailable: false,
            },
            PaneState::Disconnected,
            PaneState::Connecting,
        ] {
            terminal.update(cx, |pane, cx| pane.set_state(state, cx));
            cx.run_until_parked();
            terminal.read_with(cx, |pane, _| {
                assert_eq!(pane.viewport(), Some(live));
                let grid = pane.grid.as_ref().expect("saved grid");
                assert_eq!(grid.size, live);
                assert_eq!(
                    grid.row_text(usize::from(live.rows - 1)),
                    format!("row-{:03}", live.rows - 1)
                );
            });
        }
    }

    #[muxy_ui::test]
    fn metadata_titles_and_close_confirmation_follow_the_attached_process(cx: &mut TestAppContext) {
        let close = muxy_core::shortcuts::ShortcutId::ClosePane
            .definition()
            .keys[0];
        let (boot, requests) = stub_boot(state_with_project());
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            model.new_tab(cx);
            let pane = model.active_pane().expect("pane");
            let mut attachment = attachment();
            attachment.title = "◐".into();
            attachment.process = Some(muxy_protocol::ForegroundProcess {
                name: "sleep".into(),
                is_shell: false,
            });
            attachment.terminal.grid.prompts.insert(0);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Attached {
                        pane,
                        session: SessionId::new(42).expect("session"),
                        attachment,
                        created: true,
                    },
                ),
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |model, _| first_project(&model.state).tabs[0]
                .title(model.state.window().active_pane)
                .to_owned()),
            "sleep"
        );
        view.update(cx, |model, cx| {
            model.receive_event(
                ServerId::local(),
                ClientEvent::Metadata {
                    channel: muxy_protocol::ChannelId(1),
                    event: muxy_protocol::MetadataEvent::Title("◐ hello 🚀".into()),
                },
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |model, _| first_project(&model.state).tabs[0]
                .title(model.state.window().active_pane)
                .to_owned()),
            "hello"
        );
        cx.simulate_keystrokes(close);
        view.update(cx, acknowledge_close);
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            assert!(model.dialogs.is_open());
            assert!(model.overlay.is_none());
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert_eq!(model.state.pending_discards(ServerId::local()), []);
        });
        let (title, message) = cx.pending_prompt().expect("close question");
        assert_eq!(title, "Close Pane?");
        assert!(message.contains("\u{201c}sleep\u{201d}"), "{message}");
        cx.simulate_keystrokes(close);
        view.update(cx, acknowledge_close);
        cx.run_until_parked();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert!(view.read_with(cx, |model, _| !model.dialogs.is_open()));
        assert!(view.read_with(cx, |model, _| model.settings.window.confirm_running_process));
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(_, _)))
        );
        cx.simulate_keystrokes(close);
        view.update(cx, acknowledge_close);
        cx.run_until_parked();
        cx.simulate_prompt_answer("Close Pane");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert!(view.read_with(cx, |model, _| first_project(&model.state).tabs.is_empty()));
        assert_eq!(
            requests
                .try_iter()
                .filter(|(_, work)| matches!(work, Work::Discard(_, _)))
                .count(),
            1
        );
    }

    #[muxy_ui::test]
    fn closing_before_reattachment_checks_metadata_after_switch_and_reconnect(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let first = state.open_terminal_tab(home).expect("first");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("session");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        state.open_terminal_tab(home).expect("second");
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        for generation in 1..=2 {
            view.update(cx, |model, cx| {
                if generation == 2 {
                    let mut attachment = attachment();
                    attachment.process = Some(muxy_protocol::ForegroundProcess {
                        name: "sh".into(),
                        is_shell: true,
                    });
                    attach(model, pane, attachment, cx);
                    model.receive(local(1, Update::Event(ClientEvent::Disconnected)), cx);
                    model.connect(cx);
                }
                let connected = Update::Connected(vec![SessionInfo {
                    project: ProjectId::from_u128(1),
                    id: session,
                    directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                }]);
                model.receive(local(generation, connected), cx);
                acknowledge_catalog(model, cx);
                model.select_tab(first, cx);
                let terminal = model.terminal(&pane).expect("terminal");
                assert!(terminal.view.read(cx).channel().is_none());
                model.close_tab(first, cx);
                model.close_tab(first, cx);
                let check = model.pending_close.expect("close check");
                assert_eq!(first_project(&model.state).tabs.len(), 2);
                assert_eq!(model.state.pending_discards(ServerId::local()), []);
                let work: Vec<_> = drain_work(&requests);
                assert!(!work.iter().any(|work| matches!(work, Work::Discard(_, _))));
                assert_eq!(
                    work.iter()
                        .filter(
                            |work| matches!(work, Work::CheckClose { check: sent, .. } if *sent == check)
                        )
                        .count(),
                    1
                );
                model.receive(
                    (
                        ServerId::local(),
                        generation,
                        Update::CloseChecked {
                            check,
                            session,
                            result: Ok(Some(muxy_protocol::ForegroundProcess {
                                name: "sleep".into(),
                                is_shell: false,
                            })),
                        },
                    ),
                    cx,
                );
                assert!(model.dialogs.is_open());
            });
            cx.run_until_parked();
            let (title, message) = cx.pending_prompt().expect("close question");
            assert!(title.starts_with("Close"), "{title}");
            assert!(message.contains("\u{201c}sleep\u{201d}"), "{message}");
            cx.simulate_prompt_answer("Cancel");
            cx.run_until_parked();
            assert!(!cx.has_pending_prompt());
            view.read_with(cx, |model, _| {
                assert_eq!(first_project(&model.state).tabs.len(), 2);
                assert_eq!(model.state.pending_discards(ServerId::local()), []);
                assert!(!model.dialogs.is_open());
            });
        }
    }

    #[muxy_ui::test]
    fn restore_renews_dead_tabs_in_their_folder_and_rejects_stale_connections(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        state.open_terminal_tab(project_id(&state)).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("ID");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let folder = crate::test_support::project_directory();
        assert!(state.remember_directory(pane, &folder.as_path().into()));
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        let renewed = view.update(cx, |model, cx| {
            connect_local(model, cx);
            assert_eq!(
                model.state.pane_session(pane),
                Some((ServerId::local(), session))
            );
            assert!(requests.try_iter().any(|(_, work)| matches!(
                work,
                Work::ReadEndReason { pane: asked, session: ended }
                    if asked == pane && ended == session
            )));
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::EndReason {
                        pane,
                        session,
                        result: Ok(ended_screen(ExitReason::ServerStopped)),
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            let renewed = first_project(&model.state).tabs[0].panes[0].id;
            assert_ne!(renewed, pane);
            assert!(model.state.pane_tab(pane).is_none());
            assert_eq!(model.active_pane(), Some(renewed));
            assert_eq!(
                first_project(&saved_state(model, cx)).tabs[0].panes[0].id,
                renewed
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::Disconnected),
                ),
                cx,
            );
            model.connect(cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::ConnectFailed("stale".into(), None),
                ),
                cx,
            );
            assert_eq!(model.servers.local.connection, ConnectionState::Connecting);
            connect_local(model, cx);
            assert_eq!(model.servers.local.connection, ConnectionState::Ready);
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert_eq!(first_project(&model.state).tabs[0].panes[0].id, renewed);
            model.finish_saves(cx);
            renewed
        });
        let attaches: Vec<_> = requests
            .try_iter()
            .filter_map(|(_, work)| match work {
                Work::Attach {
                    pane,
                    session,
                    directory,
                    ..
                } => Some((pane, session, directory)),
                _ => None,
            })
            .collect();
        assert_ne!(attaches, []);
        assert!(
            attaches
                .iter()
                .all(|attach| *attach == (renewed, None, folder.clone()))
        );
    }

    #[muxy_ui::test]
    fn a_server_stop_keeps_panes_until_they_start_again_and_an_exit_still_closes(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        let home = project_id(&state);
        state.open_terminal_tab(home).expect("tab");
        let left = state.window().active_pane.expect("pane");
        let right = state.split_pane(left, Direction::Right).expect("split");
        let stopped = SessionId::new(42).expect("ID");
        let exited = SessionId::new(43).expect("ID");
        state
            .set_pane_session(left, Some(stopped))
            .expect("session");
        state
            .set_pane_session(right, Some(exited))
            .expect("session");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(
                        [stopped, exited]
                            .map(|id| SessionInfo {
                                project: home,
                                id,
                                directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                            })
                            .to_vec(),
                    ),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::SessionEnded {
                        session: exited,
                        reason: ExitReason::Exited(0),
                    }),
                ),
                cx,
            );
            assert_eq!(
                first_project(&model.state).tabs[0].layout.leaves(),
                vec![left]
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::SessionEnded {
                        session: stopped,
                        reason: ExitReason::ServerStopped,
                    }),
                ),
                cx,
            );
            assert_eq!(
                first_project(&model.state).tabs[0].layout.leaves(),
                vec![left]
            );
            assert_eq!(
                model.state.pane_session(left),
                Some((ServerId::local(), stopped))
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::Disconnected),
                ),
                cx,
            );
            model.connect(cx);
            connect_local(model, cx);
            assert_eq!(
                first_project(&model.state).tabs[0].layout.leaves(),
                vec![left]
            );
            model.receive(
                (
                    ServerId::local(),
                    2,
                    Update::EndReason {
                        pane: left,
                        session: stopped,
                        result: Ok(ended_screen(ExitReason::ServerStopped)),
                    },
                ),
                cx,
            );
            let leaves = first_project(&model.state).tabs[0].layout.leaves();
            assert_eq!(leaves.len(), 1);
            assert_ne!(leaves[0], left);
        });
    }

    #[muxy_ui::test]
    fn an_unreadable_end_reason_renews_and_a_missing_folder_falls_back_once(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        state.open_terminal_tab(project_id(&state)).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("ID");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let folder = std::env::temp_dir().join("muxy-renew-elsewhere");
        std::fs::create_dir_all(&folder).expect("folder");
        assert!(state.remember_directory(pane, &folder.as_path().into()));
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::EndReason {
                        pane,
                        session,
                        result: Err(muxy_client::ClientError::Timeout),
                    },
                ),
                cx,
            );
            let renewed = first_project(&model.state).tabs[0].panes[0].id;
            assert_ne!(renewed, pane);
            assert!(model.state.starts_outside_project(renewed));
            let bad_path = || {
                muxy_client::ClientError::Server(muxy_protocol::ErrorReply {
                    code: muxy_protocol::ErrorCode::BadPath,
                    message: "not a directory".into(),
                })
            };
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::AttachFailed {
                        pane: renewed,
                        session: None,
                        created: false,
                        error: bad_path(),
                    },
                ),
                cx,
            );
            let fallback = first_project(&model.state).tabs[0].panes[0].id;
            assert_ne!(fallback, renewed);
            assert!(!model.state.starts_outside_project(fallback));
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::AttachFailed {
                        pane: fallback,
                        session: None,
                        created: false,
                        error: bad_path(),
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs[0].panes[0].id, fallback);
        });
        let _ = std::fs::remove_dir(folder);
    }

    #[muxy_ui::test]
    fn restore_closes_only_the_pane_with_invalid_session_membership(cx: &mut TestAppContext) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let session = SessionId::new(42).expect("session");
        state.open_terminal_tab(home).expect("tab");
        let valid = state.window().active_pane.expect("pane");
        state
            .set_pane_session(valid, Some(session))
            .expect("session");
        let other = state
            .add_project(ServerId::local(), crate::test_support::project_directory())
            .expect("project");
        state.open_terminal_tab(other).expect("tab");
        let invalid = state.window().active_pane.expect("pane");
        state
            .set_pane_session(invalid, Some(session))
            .expect("session");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.apply_restore(
                ServerId::local(),
                &[SessionInfo {
                    project: home,
                    id: session,
                    directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                }],
                cx,
            );
            assert_eq!(
                model.state.pane_session(valid),
                Some((ServerId::local(), session))
            );
            assert!(model.state.pane_tab(invalid).is_none());
            assert!(
                !model
                    .state
                    .pending_discards(ServerId::local())
                    .contains(&session)
            );
        });
    }

    #[muxy_ui::test]
    fn session_exit_closes_duplicate_and_hidden_panes_preserving_live_splits(
        cx: &mut TestAppContext,
    ) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let dead = SessionId::new(42).expect("ID");
        let live = SessionId::new(43).expect("ID");
        state.open_terminal_tab(home).expect("tab");
        let first = state.window().active_pane.expect("pane");
        state.set_pane_session(first, Some(dead)).expect("session");
        let neighbor = state.split_pane(first, Direction::Right).expect("split");
        state
            .set_pane_session(neighbor, Some(live))
            .expect("session");
        state.open_terminal_tab(home).expect("tab");
        state
            .set_pane_session(state.window().active_pane.expect("pane"), Some(dead))
            .expect("session");
        let hidden = state
            .add_project(ServerId::local(), crate::test_support::project_directory())
            .expect("project");
        state.open_terminal_tab(hidden).expect("tab");
        state
            .set_pane_session(state.window().active_pane.expect("pane"), Some(dead))
            .expect("session");
        state
            .select_tab(home, first_project(&state).tabs[0].id)
            .expect("select");
        let (boot, _) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            let active = model.active_pane();
            model.receive((ServerId::local(), 1, Update::CloseSessionPanes(dead)), cx);
            assert_eq!(model.active_pane(), active);
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert_eq!(
                first_project(&model.state).tabs[0].layout.leaves(),
                vec![neighbor]
            );
            assert_eq!(model.state.project(hidden).expect("project").tabs, []);
            assert_eq!(
                model.state.session_references(ServerId::local()),
                vec![live]
            );
            assert_eq!(
                saved_state(model, cx).session_references(ServerId::local()),
                vec![live]
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::SessionEnded {
                        session: dead,
                        reason: ExitReason::Exited(0),
                    }),
                ),
                cx,
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::SessionEnded {
                        session: live,
                        reason: ExitReason::Ended,
                    }),
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs, []);
            assert!(model.active_pane().is_none());
        });
    }

    #[muxy_ui::test]
    fn ended_sessions_close_their_panes_and_keep_their_saved_output(cx: &mut TestAppContext) {
        let mut state = state_with_project();
        let home = project_id(&state);
        let ended = SessionId::new(42).expect("ID");
        let gone = SessionId::new(43).expect("ID");
        for session in [ended, gone] {
            state.open_terminal_tab(home).expect("tab");
            let pane = state.window().active_pane.expect("pane");
            state
                .set_pane_session(pane, Some(session))
                .expect("session");
        }
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project: home,
                        id: ended,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            assert_eq!(first_project(&model.state).tabs.len(), 2);
            let away = first_project(&model.state).tabs[1].panes[0].id;
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::EndReason {
                        pane: away,
                        session: gone,
                        result: Ok(ended_screen(ExitReason::Exited(0))),
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert!(model.state.pane_tab(away).is_none());
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::SessionEnded {
                        session: ended,
                        reason: ExitReason::Ended,
                    }),
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs, []);
            assert_eq!(model.state.pending_discards(ServerId::local()), []);
            assert!(
                !requests
                    .try_iter()
                    .any(|(_, work)| matches!(work, Work::Discard(_, _)))
            );
        });
    }

    #[muxy_ui::test]
    fn reconnect_surviving_session_and_failed_end_all_preserve_tabs(cx: &mut TestAppContext) {
        let mut state = state_with_project();
        state.open_terminal_tab(project_id(&state)).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let session = SessionId::new(42).expect("ID");
        state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let (boot, requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::ConnectFailed("offline".into(), None),
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            model.connect(cx);
            model.receive(
                (
                    ServerId::local(),
                    2,
                    Update::Connected(vec![SessionInfo {
                        project: ProjectId::from_u128(1),
                        id: session,
                        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            model.viewport(pane, Size { cols: 80, rows: 24 }, cx);
            attach(model, pane, attachment(), cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Event(ClientEvent::SessionEnded {
                        session,
                        reason: ExitReason::Ended,
                    }),
                ),
                cx,
            );
            assert!(!model.pane_retained(pane));
            assert!(
                model
                    .terminal(&pane)
                    .expect("terminal")
                    .view
                    .read(cx)
                    .channel()
                    .is_some()
            );
            model.end_all_sessions(cx);
            model.receive(
                (
                    ServerId::local(),
                    2,
                    Update::EndedAll(Err(io::Error::other("termination failed").into())),
                ),
                cx,
            );
            assert_eq!(model.quitting, Quitting::Idle);
            assert_eq!(first_project(&model.state).tabs.len(), 1);
            assert!(
                model
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("termination failed"))
            );
        });
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Attach { session: None, .. }))
        );
    }

    #[muxy_ui::test]
    fn close_during_creation_removes_tab_before_discard_acknowledgement(cx: &mut TestAppContext) {
        let (boot, requests) = stub_boot(state_with_project());
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            model.new_tab(cx);
            let tab = model.active_tab().expect("tab");
            let pane = model.active_pane().expect("pane");
            model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
            model.finish_saves(cx);
            model.close_tab(tab, cx);
            assert_eq!(first_project(&model.state).tabs, []);
            let session = SessionId::new(42).expect("ID");
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Attached {
                        pane,
                        session,
                        attachment: attachment(),
                        created: true,
                    },
                ),
                cx,
            );
            model.finish_saves(cx);
            assert!(
                requests
                    .try_iter()
                    .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
            );
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Discarded {
                        session,
                        result: Ok(()),
                    },
                ),
                cx,
            );
            assert_eq!(first_project(&model.state).tabs, []);
        });
    }

    fn type_text(cx: &mut VisualTestContext, text: &str) {
        for ch in text.chars() {
            let key = Keystroke {
                key: ch.to_string(),
                key_char: Some(ch.to_string()),
                modifiers: Modifiers::default(),
            };
            cx.update(|window, cx| {
                window.dispatch_keystroke(key, cx);
            });
        }
        cx.run_until_parked();
    }
}

mod activity;
