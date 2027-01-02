use muxy_app_core::{PaneId, ServerId};
use muxy_core::capability::Feature;
use muxy_core::quick_terminal::{QuickTerminalShortcut, keys::KeyCombo as StoredKeyCombo, limits};
use muxy_core::shortcuts::ShortcutSettings;
use muxy_protocol::{SessionId, TerminalColors};
use muxy_ui::drop_down_panel::{
    AccessibilityPreferences, ConflictCandidate, DropDownPanelConfiguration, DropDownPanelShortcut,
    DropDownPanelShortcutService, PanelPlacement, PresentationState, effective_appearance,
    keys::{COMMAND, CONTROL, KeyCombo, OPTION, SHIFT},
    platform::{self, SystemMutation},
    transition_duration,
};
use muxy_ui::runtime::{
    self, AppContext, Bounds, Context, Task, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    px, size,
};
use muxy_ui::task::{after, each};
use std::rc::Rc;

use super::close_check::CloseCheck;
use super::{AppModel, ConnectionState, Quitting, ServerStatus};
use crate::boot::{CloseCheckId, Work};
use crate::l10n::tr;
use crate::views::command_palette::combo_label;
use crate::views::quick_terminal::{QuickTerminalView, QuickTerminalViewModel};
use crate::views::remote_servers::status_tone;
use crate::views::terminal::colors::Palette;
use crate::views::workspace::commands::shortcut_title;
use muxy_ui::theme::Theme;

const PLACEMENT_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

pub(crate) struct QuickTerminalRuntime {
    pub(crate) panel: Option<WindowHandle<QuickTerminalView>>,
    pub(crate) visible: bool,
    pub(super) focused: bool,
    pub(super) opening: Option<bool>,
    recording: bool,
    shortcuts: DropDownPanelShortcutService,
    accessibility: AccessibilityPreferences,
    presentation: PresentationState,
    transition: Option<Task<()>>,
    placement_save: Option<Task<()>>,
    colors: Option<(SessionId, TerminalColors)>,
    _triggers: Task<()>,
    _system: Task<()>,
    _observers: Option<platform::SystemObservers>,
    pub(crate) closing: Option<QuickClose>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QuickClose {
    Checking(CloseCheckId),
    Confirming,
}

impl QuickTerminalRuntime {
    pub(crate) fn reduce_motion(&self) -> bool {
        self.accessibility.reduce_motion
    }

    fn accessibility() -> AccessibilityPreferences {
        #[cfg(not(test))]
        {
            platform::accessibility_preferences()
        }
        #[cfg(test)]
        {
            AccessibilityPreferences::default()
        }
    }

    pub(super) fn new(
        settings: &muxy_app_core::settings::QuickTerminalSettings,
        cx: &mut Context<AppModel>,
    ) -> Self {
        let mut shortcuts = DropDownPanelShortcutService::new(
            panel_shortcut(&settings.shortcut),
            settings.enabled,
            platform::factory(cx),
            Box::new(|_| Ok(())),
            Box::new(platform::canonicalize),
        );
        let _ = shortcuts.start();
        let triggers = shortcuts.trigger_receiver();
        let trigger_task = each(cx, triggers, |model, (), cx| {
            model.toggle_quick_terminal(cx);
        });
        let (sender, receiver) = async_channel::bounded(16);
        #[cfg(not(test))]
        let observers = platform::observe_system_mutations(sender).ok();
        #[cfg(test)]
        let observers = {
            drop(sender);
            None
        };
        let system_task = each(cx, receiver, move |model, mutation, cx| {
            match mutation {
                SystemMutation::Accessibility => {
                    model.quick.accessibility = Self::accessibility();
                    cx.notify();
                }
                SystemMutation::KeyboardLayout => {
                    if let Some(shortcut) = platform::canonicalize(model.quick.shortcuts.shortcut())
                    {
                        let mut settings = model.settings.quick_terminal.clone();
                        settings.shortcut = stored_shortcut(shortcut);
                        if let Err(error) = model.apply_quick_settings(settings, cx) {
                            model.fail(error, cx);
                        }
                    }
                }
                SystemMutation::Screens => {}
            }
            model.refresh_quick_terminal(cx);
            model.prepare_quick_terminal(cx);
        });
        Self {
            panel: None,
            opening: None,
            visible: false,
            focused: false,
            recording: false,
            shortcuts,
            accessibility: Self::accessibility(),
            presentation: PresentationState::default(),
            transition: None,
            placement_save: None,
            colors: None,
            _triggers: trigger_task,
            _system: system_task,
            _observers: observers,
            closing: None,
        }
    }
}

impl AppModel {
    #[cfg(all(target_os = "macos", not(test)))]
    pub(crate) fn terminal_effects_allowed(&self) -> bool {
        !self.quick.accessibility.reduce_transparency && !self.quick.accessibility.increase_contrast
    }

    pub(crate) fn is_quick_terminal(&self, pane: PaneId) -> bool {
        self.state
            .quick_terminal()
            .is_some_and(|quick| quick.id == pane)
    }

    pub(super) fn attached_panes(&self) -> Vec<PaneId> {
        let mut panes: Vec<_> = self
            .main_visible_tabs()
            .into_iter()
            .chain(
                self.state
                    .tab_windows()
                    .filter(|(_, _, window)| !window.is_floating() || self.float_shown(window.id))
                    .map(|(_, tab, _)| tab.id),
            )
            .filter_map(|id| self.tab(id))
            .flat_map(muxy_app_core::Tab::visible_panes)
            .collect();
        if self.quick.visible {
            panes.extend(self.state.quick_terminal().map(|pane| pane.id));
        }
        panes
    }

    fn quick_configuration(&self) -> DropDownPanelConfiguration {
        let settings = &self.settings.quick_terminal;
        let detached = self.quick_terminal_detached();
        let (width, height) = if detached {
            (settings.width, settings.height)
        } else {
            (
                settings
                    .width
                    .clamp(*limits::WIDTH.start(), *limits::WIDTH.end()),
                settings
                    .height
                    .clamp(*limits::HEIGHT.start(), *limits::HEIGHT.end()),
            )
        };
        DropDownPanelConfiguration {
            width,
            height,
            transparency: settings.transparency,
            blur: settings.blur,
            origin: settings.origin().filter(|_| detached),
            min_size: (*limits::WIDTH.start(), *limits::HEIGHT.start()),
        }
    }

    fn quick_terminal_detached(&self) -> bool {
        self.settings.quick_terminal.detached && muxy_ui::drop_down_panel::DropDownPanel::DETACHABLE
    }

    pub(crate) fn quick_theme(&self) -> Option<(Rc<Theme>, Palette)> {
        let name = self.settings.quick_terminal.theme(self.dark)?;
        let (theme, palette) = self.themes.resolve(name, self.dark);
        Some((theme, palette.with_options(&self.terminal.options)))
    }

    fn quick_view_model(&self, theme: Rc<Theme>) -> QuickTerminalViewModel {
        let configuration = self.quick_configuration();
        let failed = self.server_error(ServerId::local()).is_some();
        let (status, lamp) = match self.connection(ServerId::local()) {
            ConnectionState::Connecting => (
                tr!("Connecting…"),
                status_tone(ServerStatus::Connecting, failed, &theme),
            ),
            ConnectionState::Disconnected => (
                tr!("Disconnected"),
                status_tone(ServerStatus::Disconnected, failed, &theme),
            ),
            ConnectionState::Ready => (tr!("Ready"), theme.diff_add),
        };
        QuickTerminalViewModel {
            configuration,
            appearance: effective_appearance(configuration, self.quick.accessibility),
            theme,
            metrics: self.metrics,
            status: status.to_string(),
            lamp,
            server: self.server_label(ServerId::local()),
            shortcut: self.quick_shortcut_label(),
            pinned: self.settings.quick_terminal.pinned,
            detached: self.quick_terminal_detached(),
        }
    }

    pub(crate) fn quick_shortcut_label(&self) -> String {
        match stored_shortcut(self.quick.shortcuts.shortcut().clone()) {
            QuickTerminalShortcut::Unassigned => tr!("Unassigned").to_string(),
            QuickTerminalShortcut::KeyCombo { key_combo, .. } => combo_label(&key_combo),
        }
    }

    pub(crate) fn quick_shortcut_status(&self) -> String {
        use muxy_ui::drop_down_panel::shortcut_service::ShortcutState;
        self.quick.shortcuts.error_message().map_or_else(
            || {
                match self.quick.shortcuts.state() {
                    ShortcutState::Stopped => tr!("Inactive"),
                    ShortcutState::Unavailable => tr!("Unavailable"),
                    ShortcutState::Registered => tr!("Active system-wide"),
                }
                .to_string()
            },
            str::to_owned,
        )
    }

    pub(crate) fn toggle_quick_terminal(&mut self, cx: &mut Context<Self>) {
        let show = !self.quick.opening.unwrap_or(self.quick.visible);
        self.set_quick_terminal_visible(show, cx);
    }

    pub(super) fn set_quick_terminal_visible(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle
            || !self.settings.quick_terminal.enabled
            || self.quick.recording
        {
            return;
        }
        if let Some(target) = &mut self.quick.opening {
            *target = show;
            return;
        }
        if self.quick.visible == show {
            return;
        }
        if !show {
            self.hide_quick_terminal(true, cx);
            return;
        }
        if !self.require(Feature::QuickTerminal, cx) {
            return;
        }
        if let Err(error) = self.show_quick_terminal(cx) {
            self.fail(error, cx);
        }
    }

    pub(crate) fn record_quick_shortcut(&mut self, recording: bool, cx: &mut Context<Self>) {
        if self.quick.recording == recording {
            return;
        }
        self.quick.recording = recording;
        if recording {
            self.quick.shortcuts.stop();
        } else if let Err(error) = self.quick.shortcuts.start() {
            self.fail(
                tr!(
                    "Could not turn on the Quick Terminal shortcut: %@",
                    error.to_string()
                )
                .to_string(),
                cx,
            );
        }
        self.sync_preferences(cx);
    }

    pub(super) fn prepare_quick_terminal_session(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<PaneId, String> {
        let before = self.state.projects().len();
        let quick = self
            .transact(muxy_app_core::AppState::prepare_quick_terminal, cx)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| tr!("Could not save Quick Terminal session").to_string())?;
        if self.state.projects().len() > before {
            self.replay_projects(cx);
        }
        Ok(quick)
    }

    fn show_quick_terminal(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.connection(ServerId::local()) == ConnectionState::Disconnected {
            self.connect(cx);
        }
        if self.quick.panel.is_none() {
            let theme = self
                .quick_theme()
                .map_or_else(|| self.theme.clone(), |(theme, _)| theme);
            let model = self.quick_view_model(theme);
            let owner = cx.weak_entity();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(
                        px(f32::from(self.settings.quick_terminal.width)),
                        px(f32::from(self.settings.quick_terminal.height)),
                    ),
                    cx,
                ))),
                titlebar: None,
                focus: false,
                show: false,
                kind: if cfg!(target_os = "linux") {
                    WindowKind::Normal
                } else {
                    WindowKind::PopUp
                },
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: model.appearance.background,
                ..crate::window_options()
            };
            self.quick.opening = Some(true);
            let open = cx.open_window(options, move |window, cx| {
                window.set_window_title(&tr!("Muxy Quick Terminal"));
                let closing_owner = owner.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    let owner = closing_owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, AppModel::request_close_quick_terminal);
                    });
                    false
                });
                cx.new(|cx| QuickTerminalView::new(owner, model, window, cx))
            });
            cx.spawn(async move |model, cx| {
                let opened = open.await;
                let panel = opened.as_ref().ok().copied();
                if model
                    .update(cx, |model, cx| {
                        let show = model.quick.opening.take() == Some(true)
                            && model.quitting == Quitting::Idle
                            && model.settings.quick_terminal.enabled
                            && !model.quick.recording;
                        match opened {
                            Ok(panel) => {
                                model.quick.panel = Some(panel);
                                model.refresh_quick_terminal(cx);
                                if show && let Err(error) = model.present_quick_terminal(cx) {
                                    model.fail(error, cx);
                                }
                            }
                            Err(error) if show => model.fail(
                                tr!("Could not open the Quick Terminal: %@", error.to_string())
                                    .to_string(),
                                cx,
                            ),
                            Err(_) => {}
                        }
                    })
                    .is_err()
                    && let Some(panel) = panel
                {
                    let _ = panel.update(cx, |_, window, _| window.remove_window());
                }
            })
            .detach();
            return Ok(());
        }
        self.present_quick_terminal(cx)
    }

    fn present_quick_terminal(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(panel) = self.quick.panel else {
            return Err(tr!("Quick Terminal panel unavailable").to_string());
        };
        self.prepare_quick_panel(panel, cx)?;
        let quick = self.prepare_quick_terminal_session(cx)?;
        self.quick.visible = true;
        self.set_pane_completed(quick, false);
        self.sync_visible(cx);
        self.refresh_quick_terminal(cx);
        let duration = transition_duration(true, self.quick.accessibility.reduce_motion);
        let transition = self.quick.presentation.request_visibility(true);
        panel
            .update(cx, |view, window, cx| {
                view.begin_show(duration, window, cx);
                view.focus_terminal(window, cx);
                cx.notify();
            })
            .map_err(|error| error.to_string())?;
        self.quick.transition = None;
        if let Some(transition) = transition {
            self.quick.presentation.complete(transition);
        }
        Ok(())
    }

    pub(crate) fn hide_quick_terminal(&mut self, restore_focus: bool, cx: &mut Context<Self>) {
        if let Some(show) = &mut self.quick.opening {
            *show = false;
        }
        self.quick.visible = false;
        self.quick.closing = None;
        let Some(panel) = self.quick.panel else {
            return;
        };
        let Some(transition) = self.quick.presentation.request_visibility(false) else {
            return;
        };
        let duration = transition_duration(false, self.quick.accessibility.reduce_motion);
        let _ = panel.update(cx, |view, window, cx| {
            view.begin_hide(duration, window);
            cx.notify();
        });
        if let Some(pane) = self
            .state
            .quick_terminal()
            .and_then(|pane| self.terminal(&pane.id))
        {
            pane.view.update(cx, |pane, cx| pane.set_focused(false, cx));
        }
        self.quick.transition = Some(after(cx, duration, move |model, cx| {
            if model.quick.presentation.complete(transition) {
                let _ = panel.update(cx, |view, _, _| view.finish_hide(restore_focus));
                model.sync_visible(cx);
                model.refresh_quick_terminal(cx);
            }
        }));
    }

    pub(crate) fn toggle_quick_terminal_pin(&mut self, cx: &mut Context<Self>) {
        let mut settings = self.settings.quick_terminal.clone();
        settings.pinned = !settings.pinned;
        if let Err(error) = self.apply_quick_settings(settings, cx) {
            self.fail(error, cx);
        }
    }

    pub(crate) fn toggle_quick_terminal_detach(&mut self, cx: &mut Context<Self>) {
        let mut settings = self.settings.quick_terminal.clone();
        if settings.detached {
            Self::dock(&mut settings);
        } else {
            let Some(placement) = self
                .quick
                .panel
                .and_then(|panel| panel.update(cx, |view, _, _| view.placement()).ok())
                .flatten()
            else {
                return;
            };
            settings.detached = true;
            Self::adopt_placement(&mut settings, placement);
        }
        self.quick.placement_save = None;
        if let Err(error) = self.apply_quick_settings(settings, cx) {
            self.fail(error, cx);
        }
    }

    fn dock(settings: &mut muxy_app_core::settings::QuickTerminalSettings) {
        settings.detached = false;
        settings.width = settings
            .width
            .clamp(*limits::WIDTH.start(), *limits::WIDTH.end());
        settings.height = settings
            .height
            .clamp(*limits::HEIGHT.start(), *limits::HEIGHT.end());
    }

    pub(crate) fn quick_terminal_docked(&mut self, cx: &mut Context<Self>) {
        if !self.settings.quick_terminal.detached {
            return;
        }
        let mut settings = self.settings.quick_terminal.clone();
        Self::dock(&mut settings);
        self.quick.placement_save = None;
        if let Err(error) = self.apply_quick_settings(settings, cx) {
            self.fail(error, cx);
        }
    }

    fn adopt_placement(
        settings: &mut muxy_app_core::settings::QuickTerminalSettings,
        placement: PanelPlacement,
    ) {
        settings.x = placement.x;
        settings.y = placement.y;
        settings.width = placement.width.max(*limits::WIDTH.start());
        settings.height = placement.height.max(*limits::HEIGHT.start());
    }

    pub(crate) fn quick_terminal_placed(
        &mut self,
        placement: PanelPlacement,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.quick_terminal.detached || !self.quick.visible {
            return;
        }
        let mut settings = self.settings.quick_terminal.clone();
        Self::adopt_placement(&mut settings, placement);
        if settings == self.settings.quick_terminal {
            return;
        }
        self.settings.quick_terminal = settings;
        self.quick.placement_save = Some(after(cx, PLACEMENT_SAVE_DELAY, |model, cx| {
            model.quick.placement_save = None;
            if model.save_quick_terminal_placement(cx) {
                model.refresh_quick_terminal(cx);
                model.sync_preferences(cx);
            }
        }));
    }

    fn save_quick_terminal_placement(&mut self, cx: &mut Context<Self>) -> bool {
        let settings = self.settings.quick_terminal.clone();
        match settings.save(&self.path.with_file_name("settings.toml")) {
            Ok(()) => true,
            Err(error) => {
                self.fail(error.to_string(), cx);
                false
            }
        }
    }

    pub(crate) fn flush_quick_terminal_placement(&mut self, cx: &mut Context<Self>) {
        if self.quick.placement_save.take().is_some() {
            self.save_quick_terminal_placement(cx);
        }
    }

    fn prepare_quick_panel(
        &self,
        panel: WindowHandle<QuickTerminalView>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let configuration = self.quick_configuration();
        panel
            .update(cx, move |view, window, cx| {
                view.prepare(configuration, window, cx)
            })
            .map_err(|error| error.to_string())?
    }

    pub(super) fn prepare_quick_terminal(&mut self, cx: &mut Context<Self>) {
        if self.quick.visible
            && let Some(panel) = self.quick.panel
        {
            let _ = self.prepare_quick_panel(panel, cx);
        }
    }

    pub(crate) fn refresh_quick_terminal(&mut self, cx: &mut Context<Self>) {
        let (theme, palette) = self.quick_theme().map_or_else(
            || (self.theme.clone(), None),
            |(theme, palette)| (theme, Some(palette)),
        );
        self.sync_quick_colors(palette.map(|palette| palette.terminal_colors()), cx);
        let model = self.quick_view_model(theme);
        let terminal = self
            .state
            .quick_terminal()
            .and_then(|pane| self.terminal(&pane.id))
            .map(|pane| pane.view.clone());
        if let Some(pane) = &terminal {
            let alpha = f32::from(model.appearance.tint_alpha_percent) / 100.0;
            let palette = palette.unwrap_or(self.palette);
            pane.update(cx, |pane, cx| {
                pane.background_opacity = alpha;
                pane.set_palette(&palette);
                pane.update_find_appearance(&model.theme, model.metrics, cx);
                pane.update_insert_path_appearance(&model.theme, model.metrics, cx);
                cx.notify();
            });
        }
        let Some(panel) = self.quick.panel else {
            return;
        };
        let _ = panel.update(cx, |view, window, cx| {
            view.update_model(model, terminal, window);
            cx.notify();
        });
    }

    fn sync_quick_colors(&mut self, colors: Option<TerminalColors>, cx: &mut Context<Self>) {
        let session = self
            .state
            .quick_terminal()
            .and_then(muxy_app_core::Pane::session);
        let wanted = session.zip(colors);
        if self.quick.colors == wanted || !self.ready(ServerId::local()) {
            return;
        }
        let work = match (&wanted, &self.quick.colors) {
            (Some((session, colors)), _) => {
                Some(Work::SessionColors(*session, Some(colors.clone())))
            }
            (None, Some((held, _))) if session == Some(*held) => {
                Some(Work::SessionColors(*held, None))
            }
            (None, _) => None,
        };
        if work.is_none_or(|work| self.send(ServerId::local(), work, cx)) {
            self.quick.colors = wanted;
        }
    }

    pub(super) fn forget_quick_colors(&mut self) {
        self.quick.colors = None;
    }

    pub(crate) fn open_quick_terminal_settings(&mut self, cx: &mut Context<Self>) {
        self.hide_quick_terminal(false, cx);
        let workspace = self.window;
        let owner = cx.entity();
        runtime::App::defer(cx, move |cx| {
            let _ = workspace.update(cx, |_, window, cx| {
                owner.update(cx, |model, cx| {
                    model.show_settings(window, cx);
                    if let Some(settings) = &model.settings_tab {
                        settings.view.update(
                            cx,
                            crate::views::settings::SettingsView::show_quick_terminal,
                        );
                    }
                });
            });
        });
    }

    pub(super) fn quick_terminal_menu(
        &self,
        position: runtime::Point<runtime::Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.quick.panel {
            let _ = panel.update(cx, |view, window, cx| view.open_menu(position, window, cx));
        }
    }

    pub(crate) fn close_quick_terminal(&mut self, cx: &mut Context<Self>) {
        self.hide_quick_terminal(true, cx);
        self.state.close_quick_terminal();
        self.save(cx);
        self.discard_pending(ServerId::local(), cx);
    }

    pub(crate) fn close_ended_quick_terminal(&mut self, cx: &mut Context<Self>) {
        self.hide_quick_terminal(true, cx);
        self.state.close_ended_quick_terminal();
        if self.save_now(cx) {
            self.sync_references(cx);
        }
    }

    pub(super) fn unowned_quick_session(&self) -> Option<SessionId> {
        let pane = self.state.quick_terminal()?;
        pane.session()
            .filter(|_| pane.failure.is_none() && self.state.pane_project(pane.id).is_none())
    }

    pub(super) fn restore_quick_terminal(
        &mut self,
        sessions: &[muxy_protocol::SessionInfo],
        cx: &mut Context<Self>,
    ) -> Option<(PaneId, SessionId)> {
        if !self.settings.quick_terminal.enabled {
            self.close_quick_terminal(cx);
            return None;
        }
        let pane = self.state.quick_terminal()?;
        let session = pane.session()?;
        (pane.failure.is_none() && !sessions.iter().any(|live| live.id == session))
            .then_some((pane.id, session))
    }

    pub(crate) fn request_close_quick_terminal(&mut self, cx: &mut Context<Self>) {
        if self.quick.closing.is_some() {
            return;
        }
        let Some(pane) = self.state.quick_terminal().map(|pane| pane.id) else {
            return;
        };
        let ending = self.state.sessions_ended_by_closing(&[pane]);
        let Some(&(_, server, session)) = ending
            .first()
            .filter(|_| self.settings.window.confirm_running_process)
        else {
            self.close_quick_terminal(cx);
            return;
        };
        match self.check_close(server, pane, session, cx) {
            CloseCheck::Asked(check) => self.quick.closing = Some(QuickClose::Checking(check)),
            CloseCheck::Running(program) => self.confirm_quick_close(program, cx),
            CloseCheck::Safe => self.close_quick_terminal(cx),
            CloseCheck::Unsent => {}
        }
    }

    pub(super) fn receive_quick_close_checked(
        &mut self,
        running: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
        match running {
            Ok(Some(program)) => self.confirm_quick_close(program, cx),
            Ok(None) => self.close_quick_terminal(cx),
            Err(message) => {
                self.quick.closing = None;
                self.fail(message, cx);
            }
        }
    }

    fn confirm_quick_close(&mut self, program: String, cx: &mut Context<Self>) {
        self.quick.closing = Some(QuickClose::Confirming);
        if let Some(panel) = self.quick.panel {
            let _ = panel.update(cx, |view, window, cx| {
                view.show_close_confirmation(program, window, cx);
            });
        }
    }

    pub(crate) fn apply_quick_settings(
        &mut self,
        settings: muxy_app_core::settings::QuickTerminalSettings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.adopt_quick_settings(settings, true, cx)
    }

    pub(crate) fn adopt_quick_settings(
        &mut self,
        settings: muxy_app_core::settings::QuickTerminalSettings,
        save: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        settings.validate().map_err(|error| error.to_string())?;
        let mut conflicts = shortcut_conflicts(&self.settings.keymap);
        conflicts.extend(self.custom_bindings().filter_map(|(command, chord)| {
            combo_from_chord(chord.as_str()).map(|combo| ConflictCandidate {
                label: self.shortcut_name(&format!("command.{}", command.id)),
                combo,
            })
        }));
        let prepared = self
            .quick
            .shortcuts
            .prepare_shortcut_for_enabled(
                panel_shortcut(&settings.shortcut),
                &conflicts,
                settings.enabled,
            )
            .map_err(|error| error.to_string())?;
        if save && let Err(error) = settings.save(&self.path.with_file_name("settings.toml")) {
            self.quick.shortcuts.cancel_prepared(prepared);
            return Err(error.to_string());
        }
        self.quick.shortcuts.commit_prepared(prepared);
        self.settings.quick_terminal = settings;
        if !self.settings.quick_terminal.enabled {
            self.close_quick_terminal(cx);
        }
        self.refresh_quick_terminal(cx);
        self.prepare_quick_terminal(cx);
        self.sync_preferences(cx);
        Ok(())
    }

    pub(super) fn quick_keymap_conflict(
        keymap: &muxy_app_core::settings::Keymap,
        quick: &muxy_app_core::settings::QuickTerminalSettings,
    ) -> Result<(), String> {
        let shortcut = panel_shortcut(&quick.shortcut);
        let Some(shortcut) = shortcut.key_combo().filter(|_| quick.enabled) else {
            return Ok(());
        };
        match shortcut_conflicts(keymap)
            .into_iter()
            .find(|candidate| shortcut.conflicts_with(&candidate.combo))
        {
            Some(candidate) => Err(tr!(
                "The %@ shortcut conflicts with Quick Terminal",
                &candidate.label
            )
            .to_string()),
            None => Ok(()),
        }
    }

    pub(super) fn validate_quick_conflict(
        &self,
        chord: &muxy_app_core::settings::KeyChord,
    ) -> Result<(), String> {
        if let Some(combo) = combo_from_chord(chord.as_str())
            && self
                .quick
                .shortcuts
                .shortcut()
                .key_combo()
                .is_some_and(|quick| quick.conflicts_with(&combo))
        {
            return Err(tr!("Shortcut conflicts with Quick Terminal").to_string());
        }
        Ok(())
    }
}

pub(super) fn panel_shortcut(shortcut: &QuickTerminalShortcut) -> DropDownPanelShortcut {
    match shortcut {
        QuickTerminalShortcut::Unassigned => DropDownPanelShortcut::Unassigned,
        QuickTerminalShortcut::KeyCombo {
            key_combo,
            virtual_key_code,
        } => DropDownPanelShortcut::KeyCombo {
            key_combo: KeyCombo::new(&key_combo.key, key_combo.modifiers),
            virtual_key_code: *virtual_key_code,
        },
    }
}

pub(crate) fn stored_shortcut(shortcut: DropDownPanelShortcut) -> QuickTerminalShortcut {
    match shortcut {
        DropDownPanelShortcut::Unassigned => QuickTerminalShortcut::Unassigned,
        DropDownPanelShortcut::KeyCombo {
            key_combo,
            virtual_key_code,
        } => QuickTerminalShortcut::KeyCombo {
            key_combo: StoredKeyCombo {
                key: key_combo.key,
                modifiers: key_combo.modifiers,
            },
            virtual_key_code,
        },
    }
}

fn combo_from_chord(chord: &str) -> Option<KeyCombo> {
    let mut rest = chord;
    let mut flags = 0;
    while let Some((modifier, tail)) = rest.split_once('-') {
        flags |= match modifier {
            "cmd" => COMMAND,
            "ctrl" => CONTROL,
            "alt" => OPTION,
            "shift" => SHIFT,
            _ => break,
        };
        rest = tail;
    }
    (!rest.is_empty()).then(|| KeyCombo::new(rest, flags).canonicalized())
}

fn shortcut_conflicts(keymap: &muxy_app_core::settings::Keymap) -> Vec<ConflictCandidate> {
    muxy_core::shortcuts::ALL
        .iter()
        .flat_map(|shortcut| {
            shortcut.contexts.iter().flat_map(move |context| {
                keymap
                    .keys(shortcut.id, *context)
                    .into_iter()
                    .filter_map(move |chord| {
                        combo_from_chord(&chord).map(|combo| ConflictCandidate {
                            label: shortcut_title(shortcut.id).unwrap_or_default().to_string(),
                            combo,
                        })
                    })
            })
        })
        .collect()
}
