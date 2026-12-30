use muxy_app_core::settings::{CommandField, CustomCommand, KeyChord, RunIn};
use muxy_ui::controls::{self, ButtonKind, Choice, collection};
use muxy_ui::form::Form;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, Context, Entity, FluentBuilder, FocusHandle, Focusable, IntoElement,
    Keystroke, SharedString, Subscription, Window,
};
use muxy_ui::text_input::TextInput;
use muxy_ui::{Identified, KeystrokeRecorder, Paint, Spacer, Stack};

use super::form;
use super::overlays::{Mark, Overlay, OverlayView, Placement};
use super::settings::recorded_chord;
use crate::l10n::{tr, tr_key};
use crate::model::preferences::Change;
use crate::model::{AppModel, FormError};

const NEW_TAB: &str = "new-tab";
const CURRENT_TERMINAL: &str = "current-terminal";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Field {
    Name,
    Command,
    Shortcut,
}

pub(crate) struct CommandForm {
    command: CustomCommand,
    edited: Option<(CustomCommand, Option<KeyChord>)>,
    name: Entity<TextInput>,
    text: Entity<TextInput>,
    shortcut: Option<KeyChord>,
    recorder: FocusHandle,
    recording: Option<Subscription>,
    error: Option<FormError<Field>>,
    _recorder: KeystrokeRecorder,
    _subscriptions: [Subscription; 2],
}

impl CommandForm {
    fn submitted(&self, cx: &runtime::App) -> (CustomCommand, Option<KeyChord>) {
        let mut command = self.command.clone();
        let text = self.text.read(cx).text();
        let unfinished = command.run_in == RunIn::CurrentTerminal && !command.press_enter;
        command.name = self.name.read(cx).text().trim().into();
        command.command = if unfinished { text } else { text.trim() }.into();
        (command, self.shortcut.clone())
    }

    fn text_field(
        &self,
        model: &AppModel,
        field: Field,
        id: &str,
        input: &Entity<TextInput>,
    ) -> AnyElement {
        controls::TextField::new(&model.style(), id, input)
            .invalid(
                self.error
                    .as_ref()
                    .is_some_and(|error| error.field == Some(field)),
            )
            .into_any_element()
    }

    fn error_message(&self, model: &AppModel, field: Option<Field>) -> Option<Stack<Identified>> {
        let error = self.error.as_ref().filter(|error| error.field == field)?;
        Some(Form::new(&model.style()).message(
            "command-form-error",
            error.message.clone(),
            model.theme.danger,
            true,
        ))
    }

    fn labeled(&self, model: &AppModel, field: Field, label: &str, control: AnyElement) -> Stack {
        Form::new(&model.style())
            .labeled(label, control)
            .children(self.error_message(model, Some(field)))
    }
}

fn incomplete(command: &CustomCommand) -> Option<FormError<Field>> {
    let (field, message) = match command.invalid_field()? {
        CommandField::Name if command.name.is_empty() => (Field::Name, tr!("Enter a name.")),
        CommandField::Name => (
            Field::Name,
            tr!("Shorten the name and remove any tabs or line breaks."),
        ),
        CommandField::Command if command.command.trim().is_empty() => {
            (Field::Command, tr!("Enter a command."))
        }
        CommandField::Command => (
            Field::Command,
            tr!("Shorten the command and remove any tabs or line breaks."),
        ),
    };
    Some(FormError::at(field, message.to_string()))
}

impl AppModel {
    pub(crate) fn open_command_form(
        &mut self,
        command: Option<CustomCommand>,
        cx: &mut Context<Self>,
    ) {
        if self.dialogs.is_open() || matches!(self.overlay, Some(Overlay::CommandForm(_))) {
            return;
        }
        let editing = command.is_some();
        let command = command.unwrap_or_else(|| CustomCommand::new(String::new(), String::new()));
        let shortcut = self
            .settings
            .keymap
            .binding(&command.shortcut_id())
            .cloned();
        let edited = editing.then(|| (command.clone(), shortcut.clone()));
        let name = form::input(self, "command-name", tr_key!("Name"), cx, |input| {
            input.with_text(command.name.clone())
        });
        let text = form::input(self, "command-text", tr_key!("Command"), cx, |input| {
            input.with_text(command.command.clone())
        });
        let subscriptions = [&name, &text].map(|input| {
            form::bind(
                input,
                Self::submit_command_form,
                |model, _, cx| model.change_command_form(|_| {}, cx),
                cx,
            )
        });
        let recorder = cx.focus_handle();
        let weak = cx.weak_entity();
        let keystrokes = KeystrokeRecorder::new(&recorder, cx, move |key, cx| {
            let _ = weak.update(cx, |model: &mut Self, cx| {
                model.record_command_shortcut(key, cx);
            });
        });
        self.focus_owner.request(&name.focus_handle(cx));
        self.open_overlay(
            Overlay::CommandForm(Box::new(CommandForm {
                command,
                edited,
                name,
                text,
                shortcut,
                recorder,
                recording: None,
                error: None,
                _recorder: keystrokes,
                _subscriptions: subscriptions,
            })),
            cx,
        );
        cx.notify();
    }

    pub(crate) fn close_outdated_command_form(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::CommandForm(form)) = &self.overlay else {
            return;
        };
        let Some((command, shortcut)) = &form.edited else {
            return;
        };
        let current = self.settings.commands.contains(command)
            && self.settings.keymap.binding(&command.shortcut_id()) == shortcut.as_ref();
        if !current {
            self.close_overlay(cx);
        }
    }

    fn change_command_form(
        &mut self,
        change: impl FnOnce(&mut CommandForm),
        cx: &mut Context<Self>,
    ) {
        if let Some(Overlay::CommandForm(form)) = &mut self.overlay {
            form.error = None;
            change(form);
            cx.notify();
        }
    }

    fn begin_command_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::CommandForm(form)) = &self.overlay else {
            return;
        };
        let recorder = form.recorder.clone();
        recorder.focus(window, cx);
        let blurred = cx.on_blur(&recorder, window, |model, _, cx| {
            if let Some(Overlay::CommandForm(form)) = &mut model.overlay {
                form.recording = None;
                cx.notify();
            }
        });
        self.change_command_form(|form| form.recording = Some(blurred), cx);
    }

    fn record_command_shortcut(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(Overlay::CommandForm(form)) = &mut self.overlay else {
            return;
        };
        if form.recording.take().is_none() {
            return;
        }
        cx.stop_propagation();
        cx.notify();
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            return;
        }
        match recorded_chord(keystroke) {
            Ok(chord) => form.shortcut = Some(chord),
            Err(_) => {
                form.error = Some(FormError::at(
                    Field::Shortcut,
                    tr!("That key can't be used in a shortcut.").to_string(),
                ));
            }
        }
    }

    fn submit_command_form(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::CommandForm(form)) = &self.overlay else {
            return;
        };
        let (command, shortcut) = form.submitted(cx);
        if let Some(error) = incomplete(&command) {
            self.refuse_command_form(error, cx);
            return;
        }
        let change = Change::Command(command.clone(), shortcut.clone());
        if self.ask_to_replace_shortcut(&change, cx) {
            return;
        }
        if let Some(error) = self.refused_shortcut(&command, shortcut.as_ref()) {
            self.refuse_command_form(FormError::at(Field::Shortcut, error), cx);
            return;
        }
        self.save_command_form(change, cx);
    }

    fn refused_shortcut(
        &self,
        command: &CustomCommand,
        chord: Option<&KeyChord>,
    ) -> Option<String> {
        let id = command.shortcut_id();
        let chord = chord.filter(|chord| self.settings.keymap.binding(&id) != Some(*chord))?;
        if !chord.has_command_modifier() {
            return Some(
                if cfg!(target_os = "macos") {
                    tr!("Add Command, Control, or Option to the shortcut.")
                } else {
                    tr!("Add Ctrl or Alt to the shortcut.")
                }
                .to_string(),
            );
        }
        self.validate_shortcut(&id, chord).err()
    }

    pub(crate) fn save_command_form(&mut self, change: Change, cx: &mut Context<Self>) {
        if !matches!(self.overlay, Some(Overlay::CommandForm(_))) {
            return;
        }
        match self.try_change_preference(change, cx) {
            Ok(()) if matches!(self.overlay, Some(Overlay::CommandForm(_))) => {
                self.dismiss_overlay(cx);
            }
            Ok(()) => {}
            Err(error) => {
                self.preference_result("commands", None, cx);
                self.refuse_command_form(error.into(), cx);
            }
        }
    }

    fn refuse_command_form(&mut self, error: FormError<Field>, cx: &mut Context<Self>) {
        let Some(Overlay::CommandForm(form)) = &self.overlay else {
            return;
        };
        let focus = match error.field {
            Some(Field::Name) => {
                form.name.update(cx, TextInput::select_all_text);
                Some(form.name.focus_handle(cx))
            }
            Some(Field::Command) => {
                form.text.update(cx, TextInput::select_all_text);
                Some(form.text.focus_handle(cx))
            }
            Some(Field::Shortcut) => Some(form.recorder.clone()),
            None => None,
        };
        if let Some(focus) = focus {
            self.focus_owner.request(&focus);
        }
        self.change_command_form(|form| form.error = Some(error), cx);
    }
}

impl OverlayView for CommandForm {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(self, model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::Modal
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        form::typed(&[&self.name, &self.text], cx)
    }
}

fn render(
    form: &CommandForm,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let fields = Form::new(style);
    let hint =
        |id: &'static str, text: SharedString| fields.message(id, text, Paint::FgMuted, false);
    let typed = form.command.run_in == RunIn::CurrentTerminal;
    let heading = if form.edited.is_some() {
        tr!("Edit Custom Command")
    } else {
        tr!("Create Custom Command")
    };
    let body = form::body(model, "command-form", heading.clone())
        .child(form.labeled(
            model,
            Field::Name,
            &tr!("Name"),
            form.text_field(model, Field::Name, "command-name", &form.name),
        ))
        .child(
            form.labeled(
                model,
                Field::Command,
                &tr!("Command"),
                form.text_field(model, Field::Command, "command-text", &form.text),
            )
            .child(hint(
                "command-text-hint",
                if typed {
                    tr!("A single line for the shell or the program running in the terminal.")
                } else {
                    tr!("A single-line shell command, such as cargo test or npm run dev.")
                },
            )),
        )
        .child(
            form.labeled(
                model,
                Field::Shortcut,
                &tr!("Shortcut"),
                shortcut_control(form, style, cx),
            )
            .child(hint(
                "command-shortcut-hint",
                tr!("Works while Muxy is focused."),
            )),
        )
        .child(
            fields
                .labeled(&tr!("Run in"), run_in_control(form, style, cx))
                .child(hint(
                    "command-run-in-hint",
                    tr!("Current terminal types the command into the focused terminal."),
                )),
        )
        .when(typed, |body| {
            body.child(
                Stack::new(style)
                    .direction(muxy_ui::Direction::Column)
                    .gap(muxy_ui::Space::S3)
                    .child(fields.labeled_toggle(
                        "settings-toggle-command-press-enter",
                        &tr!("Press Enter"),
                        form.command.press_enter,
                        cx.listener(|model, _, _, cx| {
                            model.change_command_form(
                                |form| form.command.press_enter = !form.command.press_enter,
                                cx,
                            );
                        }),
                    ))
                    .child(hint(
                        "command-press-enter-hint",
                        tr!("Turn off to leave the text for you to finish."),
                    )),
            )
        })
        .children(form.error_message(model, None));
    form::traversal(
        form::frame(model, window, "command-form", heading),
        model,
        cx,
    )
    .child(body)
    .child(
        Popover::new(style)
            .pinned_footer()
            .child(Spacer::new(style))
            .child(
                controls::Button::new(style, "settings-button-command-cancel", &tr!("Cancel"))
                    .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx)))
                    .test_selector(|| "command-cancel".into()),
            )
            .child(
                controls::Button::new(style, "settings-button-command-save", &tr!("Save"))
                    .kind(ButtonKind::Primary)
                    .on_activate(cx.listener(|model, _, _, cx| model.submit_command_form(cx)))
                    .test_selector(|| "command-save".into()),
            ),
    )
    .into_any_element()
}

fn shortcut_control(
    form: &CommandForm,
    style: &muxy_ui::Style,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let recording = form.recording.is_some();
    let idle = form.shortcut.as_ref().map_or_else(
        || tr!("Record shortcut"),
        |chord| chord.as_str().to_owned().into(),
    );
    let prompt = tr!("Press a shortcut…");
    collection::actions(style)
        .wrap(true)
        .child(
            controls::Button::recorder(
                style,
                "settings-button-command-shortcut",
                &idle,
                &prompt,
                recording,
            )
            .named(&tr!(
                "%@: %@",
                &tr!("Shortcut"),
                if recording { &prompt } else { &idle }
            ))
            .on_activate(
                cx.listener(|model, _, window, cx| model.begin_command_recording(window, cx)),
            )
            .track_focus(&form.recorder)
            .test_selector(|| "command-record-shortcut".into()),
        )
        .child(
            controls::Button::new(
                style,
                "settings-button-command-unassign-shortcut",
                &tr!("Unassign"),
            )
            .enabled(form.shortcut.is_some())
            .on_activate(cx.listener(|model, _, _, cx| {
                model.change_command_form(|form| form.shortcut = None, cx);
            }))
            .test_selector(|| "command-unassign-shortcut".into()),
        )
        .into_any_element()
}

fn run_in_control(
    form: &CommandForm,
    style: &muxy_ui::Style,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    Stack::new(style)
        .child(controls::segmented(
            style,
            controls::ControlSize::Medium,
            "command-run-in",
            &tr!("Run in"),
            &[
                Choice::new(NEW_TAB, tr!("New tab")),
                Choice::new(CURRENT_TERMINAL, tr!("Current terminal")),
            ],
            match form.command.run_in {
                RunIn::NewTab => NEW_TAB,
                RunIn::CurrentTerminal => CURRENT_TERMINAL,
            },
            cx.listener(|model, value: &SharedString, _, cx| {
                let run_in = if value.as_ref() == CURRENT_TERMINAL {
                    RunIn::CurrentTerminal
                } else {
                    RunIn::NewTab
                };
                model.change_command_form(|form| form.command.run_in = run_in, cx);
            }),
        ))
        .into_any_element()
}
