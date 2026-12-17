use muxy_app_core::{PaneId, ProjectStatus, settings::TerminalAction};
use muxy_core::shortcuts::ShortcutId as Id;

use super::{
    Changed, Effect, Effects, Msg, Quitting, S, Win,
    messages::SessionCmd,
    onboarding::Action as Tour,
    tabs::{OpenTerminal, TabCmd},
};
use crate::commands::Command;

impl S {
    pub(crate) fn pane_action(&self, pane: PaneId, id: Id) -> bool {
        let runtime = self.pane_runtime.get(&pane);
        match id {
            Id::Copy => runtime.is_some_and(|p| p.selection.is_some()),
            Id::SelectAll => runtime.is_some_and(|p| p.displayed().is_some()),
            Id::Paste | Id::SelectCommandOutput => runtime.is_some_and(|p| p.live().is_some()),
            Id::DetachTerminal => self.can_detach(pane, None),
            _ => true,
        }
    }

    pub(crate) fn pane_shortcut(&self, id: Id) -> Option<String> {
        let action = match id {
            Id::Copy => Some(TerminalAction::Copy),
            Id::Paste => Some(TerminalAction::Paste),
            Id::SelectAll => Some(TerminalAction::SelectAll),
            Id::MovePaneToNewTab
            | Id::MoveTabToMainWindow
            | Id::ShowFloatingTerminalInAllProjects
            | Id::ShowFloatingTerminalInItsProject => return None,
            _ => None,
        };
        self.terminal_shortcut(id, action.as_ref())
    }

    pub(super) fn terminal_shortcut(
        &self,
        id: Id,
        action: Option<&TerminalAction>,
    ) -> Option<String> {
        let keys = &self.settings.keymap;
        let bindings = &self.terminal.keybindings;
        let custom = &self.settings.commands;
        let explicit = &bindings.bindings;
        if let Some(key) = keys.chord(id)
            && explicit.get(key).is_none_or(|v| Some(v) == action)
        {
            return Some(key.to_string());
        }
        let taken = |key| {
            keys.action(key).is_some()
                || custom
                    .iter()
                    .any(|c| keys.binding(&c.shortcut_id()) == Some(key))
        };
        bindings
            .chords_for_action(action?)
            .find(|k| explicit.contains_key(*k) || !taken(k))
            .map(ToString::to_string)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Shortcut dispatch shares one availability check"
    )]
    pub(super) fn command(&mut self, win: Win, command: Command, out: &mut Effects) -> Changed {
        let panel_command = matches!(
            command.shortcut,
            Some(Id::ClosePane | Id::CloseTab | Id::OpenSettings)
        );
        #[cfg(target_os = "macos")]
        let win = if win == Win::Main
            && self.foreground == Win::Quick
            && self.quick.visible
            && self.windows.get(&Win::Quick).is_some_and(|ui| ui.active)
            && panel_command
        {
            Win::Quick
        } else {
            win
        };
        if self.windows.get(&win).is_none_or(|ui| {
            ui.hides_overlay_webviews() || ui.overlay.is_some() && !command.during_tour()
        }) {
            return Changed::None;
        }
        if win == Win::Quick && panel_command {
            out.push(
                super::quick::action(if command.shortcut == Some(Id::OpenSettings) {
                    "settings"
                } else {
                    "close"
                })
                .dispatch(),
            );
            return Changed::Focus;
        }
        if command.shortcut == Some(Id::EnhancePrompt) {
            self.enhance_after_save(out);
            return Changed::Focus;
        }
        let backend = command.shortcut.and_then(|id| match id {
            Id::NewBrowserTab => Some(muxy_core::capability::Feature::BrowserPanes),
            _ => id.definition().feature(),
        });
        if let Some(reason) = backend.and_then(|f| self.capabilities.unsupported(f)) {
            self.fail(reason, out);
            return Changed::None;
        }
        if self.palette_command(win, command, out) {
            return Changed::Focus;
        }
        let new_home =
            command.shortcut == Some(Id::NewTab) && self.state.current_project().is_none();
        if new_home || command.available(self, win) {
            match command.shortcut {
                Some(Id::ToggleComposer) => self.toggle_composer(out),
                #[cfg(target_os = "macos")]
                Some(id @ (Id::HideApp | Id::HideOthers | Id::ShowAll)) => {
                    out.push(Effect::Visibility(id));
                }
                Some(Id::ReloadConfiguration) if self.quitting == Quitting::Idle => {
                    out.push(Effect::Reload(None));
                }
                Some(Id::ShowTip) => self.show_tip(out),
                Some(Id::NewBrowserTab) => {
                    self.browser_tab(None, out);
                }
                #[cfg(not(windows))]
                Some(key)
                    if let Some(id) = self.active(win)
                        && self.state.browser(id).is_some()
                        && self.browser_enabled()
                        && (key.name().starts_with("browser.")
                            || matches!(key, Id::Find | Id::FindNext | Id::FindPrevious)) =>
                {
                    out.push(Effect::Page(id, super::webview::Action::Key(key)));
                }
                Some(Id::NewWorktree) => {
                    if let Some(id) = self.current_parent() {
                        self.new_tree(win, id, out);
                    }
                }
                Some(Id::ApplyLayout) => {
                    if let Some(id) = self.state.current_project_id() {
                        self.open_layouts(id, out);
                    }
                }
                Some(Id::InsertPath) => {
                    if let Some(id) = self.active(win) {
                        self.insert_path(id, out);
                    }
                }
                Some(action @ (Id::Find | Id::FindNext | Id::FindPrevious)) => {
                    if let Some(id) = self.active(win) {
                        if action == Id::Find {
                            self.open_find(id, out);
                        } else {
                            self.find(
                                id,
                                muxy_ui_next::FindEvent::Step(action == Id::FindPrevious),
                                out,
                            );
                        }
                    }
                }
                Some(dir @ (Id::PreviousPrompt | Id::NextPrompt)) => {
                    if let Some(id) = self.active(win) {
                        use super::scroll::Prompt;
                        self.jump(
                            id,
                            if dir == Id::PreviousPrompt {
                                Prompt::Previous
                            } else {
                                Prompt::Next
                            },
                            out,
                        );
                    }
                }
                Some(id @ (Id::NavigateBack | Id::NavigateForward)) => {
                    self.go(id == Id::NavigateForward, out);
                }
                Some(Id::OpenProjectInDefaultApp) => self.launch(None, out),
                Some(id @ (Id::ToggleTopBarButtons | Id::ToggleStatusBar)) => {
                    self.toggle_bar(Some(id), out);
                }
                Some(Id::ToggleAgentsPanel) => self.agent(super::agents::Action::Toggle, out),
                Some(Id::ToggleAgentSessions) => self.agent(super::agents::Action::Sessions, out),
                None
                | Some(
                    Id::OpenSettings
                    | Id::OpenConfiguration
                    | Id::OpenKeyboardShortcuts
                    | Id::ManageExtensions,
                ) => self.open_settings(command.shortcut, out),
                Some(Id::CheckForUpdates) => self.check_updates(Some(win), out),
                Some(Id::ShowWelcomeTour) => out.push(Msg::Tour(Tour::Open).dispatch()),
                Some(Id::CreateExtension) => {
                    self.extension_agents(
                        win,
                        muxy_desktop_core::extensions::authoring::AgentTask::Create,
                        out,
                    );
                }
                Some(Id::InstallCommandLineTool) => {
                    self.offer_install(win);
                    return Changed::Focus;
                }
                Some(Id::Minimize) => out.push(Effect::Minimize),
                Some(Id::Zoom) => out.push(Effect::Zoom),
                Some(Id::ToggleFullScreen) => out.push(Effect::ToggleFullScreen),
                _ => out.extend(command.resolve(self, win).map(Msg::dispatch)),
            }
        }
        Changed::None
    }

    pub(super) fn custom_command_project(&self) -> Option<muxy_app_core::ProjectId> {
        self.state
            .current_project()
            .filter(|p| {
                self.quitting == Quitting::Idle
                    && self.close_request.is_none()
                    && p.status() == ProjectStatus::Available
            })
            .map(|p| p.id)
    }

    pub(super) fn custom_command(&self, win: Win, id: &str, out: &mut Effects) {
        if self.windows.get(&win).is_some_and(|ui| !ui.modal())
            && let Some(project) = self.custom_command_project()
            && let Some(command) = self.settings.commands.iter().find(|c| c.id == id)
            && command.validate().is_ok()
        {
            let open = OpenTerminal {
                project,
                title: Some(command.name.trim().into()),
                directory: None,
                command: Some(command.command.clone()),
            };
            out.push(Msg::Tab(win, TabCmd::Open(open)).dispatch());
        }
    }

    pub(super) fn binding(
        &mut self,
        win: Win,
        pane: PaneId,
        action: TerminalAction,
        out: &mut Effects,
    ) {
        if self.quitting == Quitting::Idle
            && self.active(win) == Some(pane)
            && self.windows.get(&win).is_some_and(|ui| !ui.modal())
        {
            match action {
                TerminalAction::Text(bytes) => {
                    out.push(Msg::Session(win, SessionCmd::Bytes(pane, bytes)).dispatch());
                }
                TerminalAction::Copy => {
                    if let Some(p) = self.pane_runtime.get_mut(&pane) {
                        if let Some(text) = p.selected_text() {
                            out.push(Effect::Copy(text));
                        }
                        if self.terminal.options.selection_clear_on_copy {
                            p.clear_selection();
                            if p.scroll.view.is_some() {
                                p.reveal(pane, out);
                            }
                            out.push(Effect::Rows(
                                pane,
                                super::messages::Damage::Rows(Vec::new()),
                            ));
                        }
                    }
                }
                TerminalAction::SelectAll => {
                    if let Some(p) = self.pane_runtime.get_mut(&pane)
                        && let Some(g) = p.displayed()
                        && let (Ok(first), Ok(last)) = (
                            isize::try_from(g.history.len()),
                            isize::try_from(g.rows.len()),
                        )
                        && last > 0
                    {
                        p.select_lines(-first, last - 1);
                        out.push(Effect::Rows(
                            pane,
                            super::messages::Damage::Rows(Vec::new()),
                        ));
                    }
                }
                TerminalAction::ClearScreen => {
                    let input = muxy_protocol::TerminalInput::ClearScreen;
                    out.push(Msg::Session(win, SessionCmd::Input(pane, input)).dispatch());
                }
                TerminalAction::ScrollBottom => self.bottom(pane, out),
                TerminalAction::ScrollTop => self.scroll_to(pane, f64::MAX, out),
                TerminalAction::ScrollPageUp | TerminalAction::ScrollPageDown => {
                    if let Some(p) = self.pane_runtime.get(&pane) {
                        let rows = f64::from(self.size(pane).rows);
                        let delta = if action == TerminalAction::ScrollPageUp {
                            rows
                        } else {
                            -rows
                        };
                        self.scroll_to(pane, p.scroll.wanted + delta, out);
                    }
                }
                TerminalAction::IncreaseFontSize(_)
                | TerminalAction::DecreaseFontSize(_)
                | TerminalAction::ResetFontSize => {
                    let mut settings = self.terminal.clone();
                    settings.font_size = self.font_size(pane);
                    match action {
                        TerminalAction::IncreaseFontSize(n) => settings.zoom(n),
                        TerminalAction::DecreaseFontSize(n) => settings.zoom(-n),
                        _ => settings.font_size = self.terminal.font_size,
                    }
                    self.pane_runtime.entry(pane).or_default().zoom =
                        (settings.font_size.to_bits() != self.terminal.font_size.to_bits())
                            .then_some(settings.font_size);
                    out.push(Effect::RedrawShared);
                }
                TerminalAction::Reload => out.push(Effect::Reload(None)),
                _ => {}
            }
        }
    }
}

impl Command {
    pub(super) fn during_tour(&self) -> bool {
        matches!(
            self.shortcut,
            Some(Id::Quit | Id::HideApp | Id::Minimize | Id::ToggleFullScreen | Id::Zoom)
        )
    }
}
