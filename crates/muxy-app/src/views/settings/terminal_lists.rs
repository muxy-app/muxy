use muxy_app_core::settings::{FontMap, KeyChord, TerminalAction, TerminalEdit};
use muxy_ui::form::Form;
use muxy_ui::runtime::{self, AnyElement, Context, FluentBuilder, Focusable, IntoElement, Window};
use muxy_ui::{
    Direction, Space, Stack,
    controls::{self, collection},
};

use super::pickers::FontSlot;
use super::terminal::change_button;
use super::{PickerKind, SettingsEvent, SettingsView};
use crate::l10n::{tr, tr_key};
use crate::model::preferences::Change;
use crate::views::command_palette::chord_label;

pub(super) const BINDING_ACTION: &str = "keybind-action";
pub(super) const BINDING_CHORD: &str = "keybind-chord";
const BINDING_PARAMETER: &str = "keybind-parameter";
const CODEPOINT_RANGE: &str = "codepoint-range";
pub(super) const EDITOR_FIELDS: [&str; 2] = [CODEPOINT_RANGE, BINDING_PARAMETER];

const ACTIONS: [(&str, &str); 17] = [
    ("text", tr_key!("Send text")),
    ("esc", tr_key!("Send Escape sequence")),
    ("csi", tr_key!("Send CSI sequence")),
    ("copy_to_clipboard", tr_key!("Copy")),
    ("paste_from_clipboard", tr_key!("Paste")),
    ("select_all", tr_key!("Select all")),
    ("clear_screen", tr_key!("Clear screen")),
    ("scroll_to_top", tr_key!("Scroll to top")),
    ("scroll_to_bottom", tr_key!("Scroll to bottom")),
    ("scroll_page_up", tr_key!("Scroll page up")),
    ("scroll_page_down", tr_key!("Scroll page down")),
    ("increase_font_size", tr_key!("Increase font size")),
    ("decrease_font_size", tr_key!("Decrease font size")),
    ("reset_font_size", tr_key!("Reset font size")),
    ("reload_config", tr_key!("Reload terminal settings")),
    ("ignore", tr_key!("Ignore key")),
    ("unbind", tr_key!("Remove built-in binding")),
];

pub(super) struct CodepointEditor {
    previous: Option<FontMap>,
    family: String,
}

impl CodepointEditor {
    pub(super) fn family(&self) -> &String {
        &self.family
    }
}

pub(super) struct BindingEditor {
    previous: Option<KeyChord>,
    chord: Option<KeyChord>,
    action: &'static str,
}

fn takes_parameter(action: &str) -> bool {
    matches!(
        action,
        "text" | "esc" | "csi" | "increase_font_size" | "decrease_font_size"
    )
}

fn action_label(action: &str) -> runtime::SharedString {
    super::fields::choice_label(&ACTIONS, action).unwrap_or_else(|| action.to_owned().into())
}

fn split_action(action: &TerminalAction) -> (&'static str, String) {
    let text = action.to_string();
    let (name, parameter) = text.split_once(':').unwrap_or((&text, ""));
    let name = ACTIONS
        .iter()
        .map(|(id, _)| *id)
        .find(|id| *id == name)
        .unwrap_or("text");
    (name, parameter.to_owned())
}

fn range_text(map: &FontMap) -> String {
    if map.start == map.end {
        format!("U+{:04X}", map.start)
    } else {
        format!("U+{:04X}-U+{:04X}", map.start, map.end)
    }
}

pub(super) fn action_choices(pane: &SettingsView) -> (String, super::fields::Choices) {
    (
        pane.binding_editor
            .as_ref()
            .map_or("text", |editor| editor.action)
            .to_owned(),
        &ACTIONS,
    )
}

fn list_row(
    pane: &SettingsView,
    label: String,
    controls: impl IntoIterator<Item = AnyElement>,
) -> Stack {
    collection::actions(&pane.layout_style())
        .min_height(controls::ControlSize::Medium.height())
        .child(collection::title(&pane.style()).flexible().child(label))
        .children(controls)
}

fn editor_buttons(
    pane: &SettingsView,
    field: &'static str,
    cx: &mut Context<SettingsView>,
) -> Stack {
    collection::actions(&pane.layout_style())
        .child(
            controls::Button::new(
                &pane.layout_style(),
                format!("settings-button-{field}-save"),
                &tr!("Save"),
            )
            .on_activate(cx.listener(move |pane, _, _, cx| pane.save_terminal_editor(field, cx))),
        )
        .child(
            controls::Button::new(
                &pane.layout_style(),
                format!("settings-button-{field}-cancel"),
                &tr!("Cancel"),
            )
            .on_activate(cx.listener(move |pane, _, _, cx| pane.cancel_terminal_editor(field, cx))),
        )
}

type ListControl = (AnyElement, Option<AnyElement>);

fn entries(pane: &SettingsView, rows: Vec<Stack>) -> Option<AnyElement> {
    (!rows.is_empty()).then(|| {
        Stack::new(&pane.layout_style())
            .direction(Direction::Column)
            .gap(Space::S3)
            .children(rows)
            .into_any_element()
    })
}

pub(super) fn fallbacks(
    pane: &SettingsView,
    label: &str,
    cx: &mut Context<SettingsView>,
) -> ListControl {
    let names = pane
        .snapshot
        .terminal
        .font_families
        .get(1..)
        .unwrap_or_default()
        .to_vec();
    let last = names.len().saturating_sub(1);
    let rows: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let moved = |target: usize| {
                let mut names = names.clone();
                names.swap(index, target);
                Change::TerminalEdit(TerminalEdit::Fallbacks(names))
            };
            let mut removed = names.clone();
            removed.remove(index);
            list_row(
                pane,
                format!("{}. {name}", index + 1),
                [
                    change_button(
                        pane,
                        &format!("fallback-up-{index}"),
                        controls::Button::secondary(&tr!("Move Up"))
                            .named(&tr!("Move %@ Up", name))
                            .enabled(index > 0)
                            .size(controls::ControlSize::Small),
                        moved(index.saturating_sub(1)),
                        cx,
                    ),
                    change_button(
                        pane,
                        &format!("fallback-down-{index}"),
                        controls::Button::secondary(&tr!("Move Down"))
                            .named(&tr!("Move %@ Down", name))
                            .enabled(index < last)
                            .size(controls::ControlSize::Small),
                        moved((index + 1).min(last)),
                        cx,
                    ),
                    change_button(
                        pane,
                        &format!("fallback-remove-{index}"),
                        controls::Button::row_danger(&tr!("Remove"))
                            .named(&tr!("Remove %@", name))
                            .size(controls::ControlSize::Small),
                        Change::TerminalEdit(TerminalEdit::Fallbacks(removed)),
                        cx,
                    ),
                ],
            )
        })
        .collect();
    (
        pane.picker(
            PickerKind::Font(FontSlot::Fallback),
            label,
            &tr!("Add Font…"),
            cx,
        ),
        entries(pane, rows),
    )
}

fn delete_button(
    pane: &SettingsView,
    id: &str,
    button: controls::Button<'_>,
    question: [String; 3],
    change: Change,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let selector = format!("settings-{id}");
    button
        .target(&pane.layout_style(), format!("settings-button-{id}"))
        .test_selector(move || selector)
        .on_activate(cx.listener(move |pane, _, window, cx| {
            pane.confirm_removal(question.clone(), change.clone(), window, cx);
        }))
        .into_any_element()
}

pub(super) fn codepoint_maps(
    pane: &SettingsView,
    _: &str,
    cx: &mut Context<SettingsView>,
) -> ListControl {
    let editing = pane.codepoint_editor.is_some();
    let rows: Vec<_> = pane
        .snapshot
        .terminal
        .font
        .codepoints
        .iter()
        .enumerate()
        .map(|(index, map)| {
            let edit = map.clone();
            let row = format!("{} → {}", range_text(map), map.family);
            list_row(
                pane,
                row.clone(),
                [
                    controls::Button::new(
                        &pane.layout_style(),
                        format!("settings-button-codepoint-edit-{index}"),
                        &tr!("Edit"),
                    )
                    .size(controls::ControlSize::Small)
                    .named(&tr!("Edit %@", &row))
                    .enabled(!editing)
                    .on_activate(cx.listener(move |pane, _, window, cx| {
                        pane.edit_codepoint_map(Some(edit.clone()), window, cx);
                    }))
                    .into_any_element(),
                    delete_button(
                        pane,
                        &format!("codepoint-delete-{index}"),
                        controls::Button::row_danger(&tr!("Delete"))
                            .named(&tr!("Delete %@", &row))
                            .enabled(!editing)
                            .size(controls::ControlSize::Small),
                        [
                            tr!("Delete the Font Map for %@?", &range_text(map)).to_string(),
                            tr!("These characters use the other fonts again. To get the map back, you have to add it again.").to_string(),
                            tr!("Delete Map").to_string(),
                        ],
                        Change::TerminalEdit(TerminalEdit::CodepointMap {
                            previous: Some(map.clone()),
                            map: None,
                        }),
                        cx,
                    ),
                ],
            )
        })
        .collect();
    let add = controls::Button::new(
        &pane.layout_style(),
        "settings-button-codepoint-add",
        &tr!("Add Map"),
    )
    .enabled(!editing)
    .on_activate(cx.listener(|pane, _, window, cx| pane.edit_codepoint_map(None, window, cx)))
    .into_any_element();
    let rows = rows
        .into_iter()
        .chain(editing.then(|| codepoint_editor(pane, cx)))
        .collect();
    (add, entries(pane, rows))
}

fn codepoint_editor(pane: &SettingsView, cx: &mut Context<SettingsView>) -> Stack {
    let family = pane
        .codepoint_editor
        .as_ref()
        .map_or("", |editor| editor.family.as_str());
    let choose = tr!("Choose Font…");
    let label = tr!("Font");
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(Form::new(&pane.layout_style()).row(
            &tr!("Range"),
            Some(tr!("A Unicode range, such as U+E000-U+F8FF.").as_ref()),
            pane.field(CODEPOINT_RANGE),
            pane.compact,
        ))
        .child(Form::new(&pane.layout_style()).row(
            &label,
            None,
            pane.picker(
                PickerKind::Font(FontSlot::Codepoint),
                &label,
                if family.is_empty() { &choose } else { family },
                cx,
            ),
            pane.compact,
        ))
        .child(editor_buttons(pane, CODEPOINT_RANGE, cx))
}

pub(super) fn bindings(
    pane: &SettingsView,
    _: &str,
    cx: &mut Context<SettingsView>,
) -> ListControl {
    let editing = pane.binding_editor.is_some();
    let bindings = &pane.snapshot.terminal.keybindings.bindings;
    let rows: Vec<_> = bindings
        .iter()
        .enumerate()
        .map(|(index, (chord, action))| {
            let (name, parameter) = split_action(action);
            let label = action_label(name);
            let description = if parameter.is_empty() {
                label.to_string()
            } else {
                format!("{label}: {parameter}")
            };
            let edit = (chord.clone(), action.clone());
            let row = format!("{}  ·  {description}", chord_label(chord.as_str()));
            list_row(
                pane,
                row.clone(),
                [
                    controls::Button::new(
                        &pane.layout_style(),
                        format!("settings-button-keybind-edit-{index}"),
                        &tr!("Edit"),
                    )
                    .size(controls::ControlSize::Small)
                    .named(&tr!("Edit %@", &row))
                    .enabled(!editing)
                    .on_activate(cx.listener(move |pane, _, window, cx| {
                        pane.edit_binding(Some(edit.clone()), window, cx);
                    }))
                    .into_any_element(),
                    delete_button(
                        pane,
                        &format!("keybind-delete-{index}"),
                        controls::Button::row_danger(&tr!("Delete"))
                            .named(&tr!("Delete %@", &row))
                            .enabled(!editing)
                            .size(controls::ControlSize::Small),
                        [
                            tr!("Delete the Binding for %@?", chord_label(chord.as_str())).to_string(),
                            tr!("The key does what it did before you added the binding. To get the binding back, you have to add it again.").to_string(),
                            tr!("Delete Binding").to_string(),
                        ],
                        Change::TerminalEdit(TerminalEdit::Binding {
                            previous: Some(chord.clone()),
                            binding: None,
                        }),
                        cx,
                    ),
                ],
            )
        })
        .collect();
    let add = controls::Button::new(
        &pane.layout_style(),
        "settings-button-keybind-add",
        &tr!("Add Binding"),
    )
    .enabled(!editing)
    .on_activate(cx.listener(|pane, _, window, cx| pane.edit_binding(None, window, cx)))
    .into_any_element();
    let empty = (bindings.is_empty() && !editing).then(|| {
        Stack::block(&pane.layout_style()).child(pane.readable_note(
            "settings-no-key-bindings",
            &tr!("No custom key bindings yet."),
        ))
    });
    let rows = empty
        .into_iter()
        .chain(rows)
        .chain(editing.then(|| binding_editor(pane, cx)))
        .collect();
    (add, entries(pane, rows))
}

fn binding_editor(pane: &SettingsView, cx: &mut Context<SettingsView>) -> Stack {
    let Some(editor) = &pane.binding_editor else {
        return Stack::block(&pane.layout_style());
    };
    let recording = pane.recording.as_deref() == Some(BINDING_CHORD);
    let key = editor.chord.as_ref().map_or_else(
        || tr!("Record Key"),
        |chord| chord_label(chord.as_str()).into(),
    );
    let prompt = tr!("Press a key…");
    let hint = if editor.action.ends_with("font_size") {
        tr!("Points to change the font size by, such as 1.")
    } else {
        tr!(
            "Text to send. Write special keys as escapes, such as \\e for Escape or \\x01 for Control-A."
        )
    };
    let label = tr!("Action");
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(
            Form::new(&pane.layout_style()).row(
                &tr!("Key"),
                None,
                controls::Button::recorder(
                    &pane.layout_style(),
                    format!("settings-button-{BINDING_CHORD}"),
                    &key,
                    &prompt,
                    recording,
                )
                .named(&tr!("Key: %@", if recording { &prompt } else { &key }))
                .on_activate(cx.listener(|pane, _, window, cx| {
                    pane.begin_recording(BINDING_CHORD, window, cx);
                }))
                .track_focus(&pane.recorder_focus.chord)
                .into_any_element(),
                pane.compact,
            ),
        )
        .child(Form::new(&pane.layout_style()).row(
            &label,
            None,
            pane.picker(
                PickerKind::Terminal(BINDING_ACTION),
                &label,
                &action_label(editor.action),
                cx,
            ),
            pane.compact,
        ))
        .when(takes_parameter(editor.action), |body| {
            body.child(Form::new(&pane.layout_style()).row(
                &tr!("Value"),
                Some(hint.as_ref()),
                pane.field(BINDING_PARAMETER),
                pane.compact,
            ))
        })
        .when_some(pane.errors.get(BINDING_CHORD), |body, error| {
            body.child(super::announced_error(
                pane.note(error, true),
                BINDING_CHORD,
                error,
            ))
        })
        .child(editor_buttons(pane, BINDING_PARAMETER, cx))
}

impl SettingsView {
    pub(super) fn add_fallback(&mut self, name: String, cx: &mut Context<Self>) {
        let mut names = self
            .snapshot
            .terminal
            .font_families
            .get(1..)
            .unwrap_or_default()
            .to_vec();
        if names.contains(&name) {
            return;
        }
        names.push(name);
        cx.emit(SettingsEvent::Change(Change::TerminalEdit(
            TerminalEdit::Fallbacks(names),
        )));
    }

    pub(super) fn choose_codepoint_font(&mut self, name: String, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.codepoint_editor {
            editor.family = name;
        }
        self.results.dirty = true;
        cx.notify();
    }

    pub(super) fn choose_binding_action(&mut self, action: &str, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.binding_editor
            && let Some((id, _)) = ACTIONS.iter().find(|(id, _)| *id == action)
        {
            editor.action = id;
        }
        self.results.dirty = true;
        cx.notify();
    }

    pub(super) fn record_terminal_chord(&mut self, chord: KeyChord) {
        if let Some(editor) = &mut self.binding_editor {
            editor.chord = Some(chord);
        }
        self.errors.remove(BINDING_CHORD);
    }

    fn edit_codepoint_map(
        &mut self,
        previous: Option<FontMap>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = previous.as_ref().map_or_else(String::new, range_text);
        self.fields[CODEPOINT_RANGE].update(cx, |input, cx| input.set_text(range, cx));
        self.codepoint_editor = Some(CodepointEditor {
            family: previous
                .as_ref()
                .map_or_else(String::new, |map| map.family.clone()),
            previous,
        });
        self.errors.remove("font-codepoint-map");
        self.results.dirty = true;
        self.fields[CODEPOINT_RANGE]
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn edit_binding(
        &mut self,
        previous: Option<(KeyChord, TerminalAction)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (action, parameter) = previous
            .as_ref()
            .map_or(("text", String::new()), |(_, action)| split_action(action));
        self.fields[BINDING_PARAMETER].update(cx, |input, cx| input.set_text(parameter, cx));
        let chord = previous.map(|(chord, _)| chord);
        self.binding_editor = Some(BindingEditor {
            previous: chord.clone(),
            chord,
            action,
        });
        self.errors.remove("terminal-keybindings");
        self.errors.remove(BINDING_CHORD);
        if self
            .binding_editor
            .as_ref()
            .is_some_and(|editor| editor.chord.is_none())
        {
            self.begin_recording(BINDING_CHORD, window, cx);
            self.recorder_focus.recording = Some(self.recorder_focus.chord.clone());
        } else {
            self.results.dirty = true;
            cx.notify();
        }
    }

    pub(super) fn save_terminal_editor(&mut self, field: &'static str, cx: &mut Context<Self>) {
        let parameter = self.fields[field].read(cx).text().to_owned();
        let edit = if field == CODEPOINT_RANGE {
            let Some(editor) = &self.codepoint_editor else {
                return;
            };
            TerminalEdit::CodepointMap {
                previous: editor.previous.clone(),
                map: Some((parameter, editor.family.clone())),
            }
        } else {
            let Some(editor) = &self.binding_editor else {
                return;
            };
            let Some(chord) = editor.chord.clone() else {
                self.errors
                    .insert(BINDING_CHORD.into(), tr!("Record a key first.").to_string());
                self.results.dirty = true;
                cx.notify();
                return;
            };
            let action = match editor.action {
                "esc" => format!("text:\\e{parameter}"),
                "csi" => format!("text:\\e[{parameter}"),
                action if takes_parameter(action) => format!("{action}:{parameter}"),
                action => action.to_owned(),
            };
            TerminalEdit::Binding {
                previous: editor.previous.clone(),
                binding: Some((chord, action)),
            }
        };
        self.recording = None;
        cx.emit(SettingsEvent::Change(Change::TerminalEdit(edit)));
    }

    pub(super) fn cancel_terminal_editor(&mut self, field: &'static str, cx: &mut Context<Self>) {
        if field == CODEPOINT_RANGE {
            self.codepoint_editor = None;
            self.errors.remove("font-codepoint-map");
        } else {
            self.binding_editor = None;
            self.recording = None;
            self.errors.remove("terminal-keybindings");
            self.errors.remove(BINDING_CHORD);
        }
        self.results.dirty = true;
        cx.notify();
    }
}
