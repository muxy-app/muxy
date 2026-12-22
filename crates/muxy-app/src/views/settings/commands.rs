use muxy_app_core::settings::{CustomCommand, KeyChord, RunIn};
use muxy_ui::form::Form;
use muxy_ui::runtime::{
    AnyElement, Context, FluentBuilder, Focusable, IntoElement, SharedString, Window,
};
use muxy_ui::{
    Direction, Stack,
    controls::{self, ButtonKind, collection},
};

use super::{Category, SettingsEvent, SettingsView};
use crate::l10n::tr;
use crate::model::preferences::Change;

pub(super) const SHORTCUT: &str = "command-shortcut";
const NEW_TAB: &str = "new-tab";
const CURRENT_TERMINAL: &str = "current-terminal";

pub(super) struct Editor {
    command: CustomCommand,
    shortcut: Option<KeyChord>,
}

pub(super) fn matching(pane: &SettingsView) -> Vec<usize> {
    pane.snapshot
        .settings
        .commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            pane.matches(
                Category::Commands,
                &format!("Custom commands {} {}", command.name, command.command),
            )
            .then_some(index)
        })
        .collect()
}

pub(super) fn heading(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(pane.note(&tr!(
            "Run a saved command in a new tab in the selected project, or type it into the current terminal. Assign a direct shortcut or find it in the command palette."
        ), false))
        .child(
            Form::new(&pane.layout_style()).action_row().child(
                controls::Button::new(
                    &pane.layout_style(),
                    "settings-button-add-command",
                    &tr!("Add Command"),
                )
                .enabled(pane.command_editor.is_none())
                .on_activate(cx.listener(|pane, _, window, cx| pane.edit_command(None, window, cx)))
                .test_selector(|| "settings-add-command".into()),
            ),
        )
        .when(
            pane.snapshot.settings.commands.is_empty() && pane.command_editor.is_none(),
            |body| {
                body.child(
                    pane.readable_note("settings-no-commands", &tr!("No custom commands yet.")),
                )
            },
        )
        .when_some(pane.command_editor.as_ref(), |body, open| {
            body.child(editor(pane, open, cx))
        })
        .when_some(pane.errors.get("commands"), |body, error| {
            body.child(super::announced_error(
                pane.note(error, true),
                "commands",
                error,
            ))
        })
        .into_any_element()
}

fn shortcut_control(
    pane: &SettingsView,
    editor: &Editor,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let style = &pane.layout_style();
    let recording = pane.recording.as_deref() == Some(SHORTCUT);
    let idle = editor.shortcut.as_ref().map_or_else(
        || tr!("Record shortcut"),
        |chord| chord.as_str().to_owned().into(),
    );
    let prompt = tr!("Press a shortcut…");
    collection::actions(style)
        .wrap(true)
        .child(
            controls::Button::recorder(
                style,
                format!("settings-button-{SHORTCUT}"),
                &idle,
                &prompt,
                recording,
            )
            .named(&tr!(
                "%@: %@",
                &tr!("Shortcut"),
                if recording { &prompt } else { &idle }
            ))
            .on_activate(cx.listener(|pane, _, window, cx| {
                pane.begin_recording(SHORTCUT, window, cx);
            }))
            .track_focus(&pane.recorder_focus.command)
            .test_selector(|| "settings-record-command-shortcut".into()),
        )
        .child(
            controls::Button::new(
                style,
                format!("settings-button-unassign-{SHORTCUT}"),
                &tr!("Unassign"),
            )
            .kind(ButtonKind::Ghost)
            .enabled(editor.shortcut.is_some())
            .on_activate(cx.listener(|pane, _, _, cx| pane.set_command_shortcut(None, cx)))
            .test_selector(|| "settings-unassign-command-shortcut".into()),
        )
        .into_any_element()
}

fn run_in_control(
    pane: &SettingsView,
    editor: &Editor,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    controls::segmented(
        &pane.layout_style(),
        controls::ControlSize::Medium,
        "command-run-in",
        &tr!("Run in"),
        &[
            controls::Choice::new(NEW_TAB, tr!("New tab")),
            controls::Choice::new(CURRENT_TERMINAL, tr!("Current terminal")),
        ],
        match editor.command.run_in {
            RunIn::NewTab => NEW_TAB,
            RunIn::CurrentTerminal => CURRENT_TERMINAL,
        },
        cx.listener(|pane, value: &SharedString, _, cx| {
            let run_in = if value.as_ref() == CURRENT_TERMINAL {
                RunIn::CurrentTerminal
            } else {
                RunIn::NewTab
            };
            pane.change_command(|command| command.run_in = run_in, cx);
        }),
    )
    .into_any_element()
}

fn editor(pane: &SettingsView, open: &Editor, cx: &mut Context<SettingsView>) -> AnyElement {
    let typed = open.command.run_in == RunIn::CurrentTerminal;
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(Form::new(&pane.layout_style()).framed_row(
            &tr!("Name"),
            None,
            pane.field("command-name"),
            pane.compact,
        ))
        .child(
            Form::new(&pane.layout_style()).framed_row(
                &tr!("Command"),
                Some(
                    if typed {
                        tr!("A single line for the shell or the program running in the terminal.")
                    } else {
                        tr!("A single-line shell command, such as cargo test or npm run dev.")
                    }
                    .as_str(),
                ),
                pane.field("command-text"),
                pane.compact,
            ),
        )
        .child(Form::new(&pane.layout_style()).framed_row(
            &tr!("Shortcut"),
            Some(tr!("Works while Muxy is focused.").as_str()),
            shortcut_control(pane, open, cx),
            pane.compact,
        ))
        .when_some(pane.errors.get(SHORTCUT), |body, error| {
            body.child(super::announced_error(
                pane.note(error, true),
                SHORTCUT,
                error,
            ))
        })
        .child(Form::new(&pane.layout_style()).framed_row(
            &tr!("Run in"),
            Some(tr!("Current terminal types the command into the focused terminal.").as_str()),
            run_in_control(pane, open, cx),
            pane.compact,
        ))
        .when(typed, |body| {
            let label = tr!("Press Enter");
            body.child(
                Form::new(&pane.layout_style()).framed_row(
                    &label,
                    Some(tr!("Turn off to leave the text for you to finish.").as_str()),
                    controls::Switch::new(
                        &pane.layout_style(),
                        "settings-toggle-command-press-enter",
                        &label,
                        open.command.press_enter,
                    )
                    .on_activate(cx.listener(|pane, _, _, cx| {
                        pane.change_command(
                            |command| command.press_enter = !command.press_enter,
                            cx,
                        );
                    }))
                    .into_any_element(),
                    pane.compact,
                ),
            )
        })
        .child(
            Form::new(&pane.layout_style())
                .action_row()
                .child(
                    controls::Button::new(
                        &pane.layout_style(),
                        "settings-button-save-command",
                        &tr!("Save"),
                    )
                    .on_activate(cx.listener(|pane, _, _, cx| pane.save_command(cx)))
                    .test_selector(|| "settings-save-command".into()),
                )
                .child(
                    controls::Button::new(
                        &pane.layout_style(),
                        "settings-button-cancel-command",
                        &tr!("Cancel"),
                    )
                    .on_activate(cx.listener(|pane, _, _, cx| pane.cancel_command(cx)))
                    .test_selector(|| "settings-cancel-command".into()),
                ),
        )
        .into_any_element()
}

fn delete_button(
    pane: &SettingsView,
    command: &CustomCommand,
    enabled: bool,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    let id = command.shortcut_id();
    let question = [
        tr!("Delete “%@”?", &command.name).to_string(),
        tr!("The command and its key binding are deleted for good.").to_string(),
        tr!("Delete Command").to_string(),
    ];
    let change = Change::RemoveCommand(command.id.clone());
    let focus = &pane.results.command_focus[&id][3];
    controls::Button::new(
        &pane.layout_style(),
        format!("settings-button-delete-{id}"),
        &tr!("Delete"),
    )
    .kind(ButtonKind::Danger)
    .size(controls::ControlSize::Small)
    .named(&tr!("Delete %@", &command.name))
    .enabled(enabled)
    .on_activate(cx.listener(move |pane, _, window, cx| {
        pane.confirm_removal(question.clone(), change.clone(), window, cx);
    }))
    .track_focus(focus)
    .test_selector(move || format!("settings-delete-{id}"))
}

pub(super) fn row(pane: &SettingsView, index: usize, cx: &mut Context<SettingsView>) -> AnyElement {
    let command = &pane.snapshot.settings.commands[index];
    let id = command.shortcut_id();
    let chord = pane.snapshot.settings.keymap.binding(&id);
    let recording = pane.recording.as_deref() == Some(id.as_str());
    let label = if recording {
        tr!("Press a shortcut…")
    } else {
        chord.map_or_else(
            || tr!("Record shortcut"),
            |chord| chord.as_str().to_owned().into(),
        )
    };
    let focus = &pane.results.command_focus[&id];
    let enabled = pane.command_editor.is_none();
    let (record, unassign, edit) = (id.clone(), id.clone(), command.clone());
    let style = &pane.layout_style();
    let controls = collection::actions(style)
        .test_selector({
            let id = id.clone();
            move || format!("settings-command-actions-{id}")
        })
        .min_height(pane.metrics.control_medium())
        .wrap(true)
        .child(
            controls::Button::new(style, format!("settings-button-{id}"), &label)
                .kind(ButtonKind::Recorder { recording })
                .size(controls::ControlSize::Small)
                .named(&tr!("%@: %@", &command.name, &label))
                .enabled(enabled)
                .on_activate(cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(&record, window, cx);
                }))
                .track_focus(&focus[0])
                .test_selector({
                    let id = id.clone();
                    move || format!("settings-record-{id}")
                }),
        )
        .child(
            controls::Button::new(
                style,
                format!("settings-button-unassign-{id}"),
                &tr!("Unassign"),
            )
            .kind(ButtonKind::Ghost)
            .size(controls::ControlSize::Small)
            .named(&tr!("Unassign %@", &command.name))
            .enabled(enabled && chord.is_some())
            .on_activate(cx.listener(move |pane, _, _, cx| {
                pane.recording = None;
                cx.emit(SettingsEvent::Change(Change::Binding(
                    unassign.clone(),
                    None,
                )));
            }))
            .track_focus(&focus[1]),
        )
        .child(
            controls::Button::new(style, format!("settings-button-edit-{id}"), &tr!("Edit"))
                .size(controls::ControlSize::Small)
                .named(&tr!("Edit %@", &command.name))
                .enabled(enabled)
                .on_activate(cx.listener(move |pane, _, window, cx| {
                    pane.edit_command(Some(edit.clone()), window, cx);
                }))
                .track_focus(&focus[2])
                .test_selector({
                    let id = id.clone();
                    move || format!("settings-edit-{id}")
                }),
        )
        .child(delete_button(pane, command, enabled, cx));
    pane.text_row(
        &id,
        &command.name,
        Some(&command.command),
        controls.into_any_element(),
        pane.compact,
    )
}

impl SettingsView {
    fn edit_command(
        &mut self,
        command: Option<CustomCommand>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = command.unwrap_or_else(|| CustomCommand::new(String::new(), String::new()));
        let shortcut = self
            .snapshot
            .settings
            .keymap
            .binding(&command.shortcut_id())
            .cloned();
        self.fields["command-name"].update(cx, |input, cx| input.set_text(&command.name, cx));
        self.fields["command-text"].update(cx, |input, cx| input.set_text(&command.command, cx));
        self.command_editor = Some(Editor { command, shortcut });
        self.recording = None;
        self.errors.remove("commands");
        self.errors.remove(SHORTCUT);
        self.category = Category::Commands;
        self.section = None;
        self.query.clear();
        self.search.update(cx, |input, cx| input.set_text("", cx));
        self.results.reset();
        self.fields["command-name"]
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(super) fn save_command(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.command_editor else {
            return;
        };
        let mut command = editor.command.clone();
        let text = self.fields["command-text"].read(cx).text();
        let unfinished = command.run_in == RunIn::CurrentTerminal && !command.press_enter;
        command.name = self.fields["command-name"].read(cx).text().trim().into();
        command.command = if unfinished { text } else { text.trim() }.into();
        let change = Change::Command(command, editor.shortcut.clone());
        self.recording = None;
        cx.emit(SettingsEvent::Change(change));
    }

    pub(super) fn set_command_shortcut(
        &mut self,
        shortcut: Option<KeyChord>,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = &mut self.command_editor {
            editor.shortcut = shortcut;
        }
        self.recording = None;
        self.errors.remove("commands");
        self.errors.remove(SHORTCUT);
        self.results.dirty = true;
        cx.notify();
    }

    fn change_command(&mut self, change: impl FnOnce(&mut CustomCommand), cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.command_editor {
            change(&mut editor.command);
        }
        self.recording = None;
        self.results.dirty = true;
        cx.notify();
    }

    pub(super) fn close_command_editor(&mut self) {
        self.command_editor = None;
        self.errors.remove(SHORTCUT);
        if self.recording.as_deref() == Some(SHORTCUT) {
            self.recording = None;
        }
    }

    pub(super) fn cancel_command(&mut self, cx: &mut Context<Self>) {
        self.close_command_editor();
        self.errors.remove("commands");
        self.results.dirty = true;
        cx.notify();
    }
}
