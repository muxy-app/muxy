use muxy_app_core::PaneId;
use muxy_app_core::settings::{CustomCommand, KeyChord, RunIn};
use muxy_ui::command_palette::{Command, Registry};
use muxy_ui::runtime::{App, Context, Entity};

use super::tabs::OpenTerminal;
use super::{AppModel, ProjectStatus, Quitting};
use crate::l10n::tr;
use crate::views::command_palette::Handler;
use crate::views::terminal::pane::TerminalPane;

#[derive(Clone, PartialEq, muxy_ui::Action)]
#[action(namespace = muxy, no_json)]
pub(crate) struct RunCustomCommand {
    pub id: String,
}

impl AppModel {
    pub(super) fn custom_bindings(&self) -> impl Iterator<Item = (RunCustomCommand, &KeyChord)> {
        self.settings.commands.iter().filter_map(|command| {
            self.settings
                .keymap
                .binding(&command.shortcut_id())
                .map(|chord| {
                    (
                        RunCustomCommand {
                            id: command.id.clone(),
                        },
                        chord,
                    )
                })
        })
    }

    pub(super) fn custom_shortcut_conflict(&self, id: &str, chord: &KeyChord) -> Option<String> {
        self.settings
            .commands
            .iter()
            .find(|command| {
                command.shortcut_id() != id
                    && self.settings.keymap.binding(&command.shortcut_id()) == Some(chord)
            })
            .map(|command| {
                tr!(
                    "%@ is also bound to command: %@",
                    chord.to_string(),
                    &command.name
                )
                .to_string()
            })
    }

    fn accepts_custom_commands(&self) -> bool {
        self.quitting == Quitting::Idle
            && !self.dialogs.is_open()
            && self.close_request.is_none()
            && self.pending_close.is_none()
    }

    pub(crate) fn can_run_custom_command(
        &self,
        command: &CustomCommand,
        target: Option<PaneId>,
        cx: &App,
    ) -> bool {
        self.accepts_custom_commands()
            && match command.run_in {
                RunIn::NewTab => self
                    .state
                    .current_project()
                    .is_some_and(|project| project.status() == ProjectStatus::Available),
                RunIn::CurrentTerminal => self.live_terminal(target, cx).is_some(),
            }
    }

    fn live_terminal(&self, pane: Option<PaneId>, cx: &App) -> Option<&Entity<TerminalPane>> {
        pane.and_then(|pane| self.terminal(&pane))
            .map(|pane| &pane.view)
            .filter(|view| view.read(cx).accepts_input())
    }

    pub(crate) fn run_custom_command(
        &mut self,
        id: &str,
        target: Option<PaneId>,
        cx: &mut Context<Self>,
    ) {
        if !self.accepts_custom_commands() || self.overlay.is_some() {
            return;
        }
        let Some(command) = self
            .settings
            .commands
            .iter()
            .find(|command| command.id == id)
            .cloned()
        else {
            return;
        };
        if !self.can_run_custom_command(&command, target, cx) {
            if command.run_in == RunIn::CurrentTerminal {
                self.show_refusal(
                    tr!("Focus a live terminal to run “%@”.", command.name.trim()).to_string(),
                    cx,
                );
            }
            return;
        }
        let result = match command.run_in {
            RunIn::NewTab => self.launch_custom_command(&command, cx).map(|_| ()),
            RunIn::CurrentTerminal => self.type_custom_command(&command, target, cx),
        };
        if let Err(error) = result {
            self.fail(error, cx);
        } else if command.run_in == RunIn::CurrentTerminal
            && target != self.active_pane()
            && let Some(pane) = target
        {
            self.raise_pane_window(pane, cx);
        }
    }

    pub(crate) fn type_custom_command(
        &self,
        command: &CustomCommand,
        target: Option<PaneId>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        command.validate().map_err(|error| error.to_string())?;
        let terminal = self
            .live_terminal(target, cx)
            .cloned()
            .ok_or_else(|| "the terminal is not live".to_owned())?;
        terminal.update(cx, |pane, cx| {
            pane.type_command(&command.command, command.press_enter, cx);
        });
        Ok(())
    }

    pub(crate) fn launch_custom_command(
        &mut self,
        command: &CustomCommand,
        cx: &mut Context<Self>,
    ) -> Result<Option<muxy_app_core::TabId>, String> {
        command.validate().map_err(|error| error.to_string())?;
        let project = self
            .state
            .current_project_id()
            .ok_or_else(|| "no project is open".to_owned())?;
        let opened = self.open_terminal(
            OpenTerminal {
                project,
                title: Some(command.name.trim()),
                command: Some(&command.command),
                directory: None,
            },
            cx,
        )?;
        Ok(opened.map(|(tab, _)| tab))
    }

    pub(crate) fn register_custom_commands(&self, registry: &mut Registry<Handler>, cx: &App) {
        let target = self.active_pane();
        for command in &self.settings.commands {
            let id = command.id.clone();
            let handler: Handler = std::rc::Rc::new(move |model, _, cx| {
                model.run_custom_command(&id, target, cx);
            });
            let mut item = Command::new(command.shortcut_id(), command.name.clone(), handler)
                .keywords(format!("custom command terminal {}", command.command))
                .disabled(!self.can_run_custom_command(command, target, cx));
            if let Some(chord) = self.settings.keymap.binding(&command.shortcut_id()) {
                item = item.shortcut(chord.to_string());
            }
            registry.register(item);
        }
    }
}
