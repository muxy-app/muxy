use muxy_app_core::settings::CustomCommand;
use muxy_ui::form::Form;
use muxy_ui::runtime::{AnyElement, Context, FluentBuilder, Focusable, IntoElement, Window};
use muxy_ui::{
    Direction, Stack,
    controls::{self, ButtonKind, collection},
};

use super::{Category, SettingsEvent, SettingsView};
use crate::l10n::tr;
use crate::model::preferences::Change;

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
            "Run a saved shell command in a new tab in the selected project. Assign a direct shortcut or find it in the command palette."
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
        .when(pane.command_editor.is_some(), |body| {
            body.child(editor(pane, cx))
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

fn editor(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(Form::new(&pane.layout_style()).framed_row(
            &tr!("Name"),
            None,
            pane.field("command-name"),
            pane.compact,
        ))
        .child(Form::new(&pane.layout_style()).framed_row(
            &tr!("Command"),
            Some(tr!("A single-line shell command, such as cargo test or npm run dev.").as_str()),
            pane.field("command-text"),
            pane.compact,
        ))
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
        self.fields["command-name"].update(cx, |input, cx| input.set_text(&command.name, cx));
        self.fields["command-text"].update(cx, |input, cx| input.set_text(&command.command, cx));
        self.command_editor = Some(command);
        self.recording = None;
        self.errors.remove("commands");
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
        let Some(mut command) = self.command_editor.clone() else {
            return;
        };
        command.name = self.fields["command-name"].read(cx).text().trim().into();
        command.command = self.fields["command-text"].read(cx).text().trim().into();
        cx.emit(SettingsEvent::Change(Change::Command(command)));
    }

    pub(super) fn cancel_command(&mut self, cx: &mut Context<Self>) {
        self.command_editor = None;
        self.errors.remove("commands");
        self.results.dirty = true;
        cx.notify();
    }
}
