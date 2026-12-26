use super::{Category, SettingsEvent, SettingsView};
use crate::l10n::tr;
use crate::model::preferences::Change;
use muxy_ui::controls::{self, ButtonKind, collection};
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement, Keystroke};

fn bindings_label(keymap: &muxy_app_core::settings::Keymap, id: &str) -> Option<String> {
    let chords = keymap.chords(id);
    (!chords.is_empty()).then(|| {
        chords
            .iter()
            .map(|chord| chord.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    })
}

pub(super) fn matching(pane: &SettingsView) -> Vec<usize> {
    pane.shortcut_names
        .iter()
        .enumerate()
        .filter_map(|(index, name)| pane.matches(Category::Keyboard, name).then_some(index))
        .collect()
}

pub(super) fn matching_extensions(pane: &SettingsView) -> Vec<usize> {
    pane.snapshot
        .extension_shortcuts
        .iter()
        .enumerate()
        .filter_map(|(index, shortcut)| {
            let name = format!("{} {}", shortcut.extension, shortcut.title);
            pane.matches(Category::Keyboard, &name).then_some(index)
        })
        .collect()
}

pub(super) fn extension_row(
    pane: &SettingsView,
    index: usize,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let shortcut = &pane.snapshot.extension_shortcuts[index];
    let id = shortcut.id.clone();
    let recording = pane.recording.as_deref() == Some(id.as_str());
    let label = if recording {
        pane.recording_label()
    } else {
        shortcut.chord.as_ref().map_or_else(
            || tr!("Not assigned"),
            |chord| chord.as_str().to_owned().into(),
        )
    };
    let focus = &pane.results.extension_focus[&id];
    let (record, reset, unassign) = (id.clone(), id.clone(), id.clone());
    let style = &pane.layout_style();
    let control = collection::actions(style)
        .min_height(pane.metrics.control_medium())
        .wrap(true)
        .child(
            controls::Button::new(style, format!("settings-button-{id}"), &label)
                .kind(ButtonKind::Recorder { recording })
                .size(controls::ControlSize::Small)
                .named(&tr!("%@: %@", &shortcut.title, &label))
                .on_activate(cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(&record, window, cx);
                }))
                .track_focus(&focus[0]),
        )
        .child(
            controls::Button::new(style, format!("settings-button-reset-{id}"), &tr!("Reset"))
                .kind(ButtonKind::Ghost)
                .size(controls::ControlSize::Small)
                .named(&tr!("Reset %@", &shortcut.title))
                .on_activate(cx.listener(move |pane, _, _, cx| {
                    pane.recording = None;
                    cx.emit(SettingsEvent::Change(Change::Binding(reset.clone(), None)));
                }))
                .track_focus(&focus[1]),
        )
        .child(
            controls::Button::new(
                style,
                format!("settings-button-unassign-{id}"),
                &tr!("Unassign"),
            )
            .kind(ButtonKind::Ghost)
            .size(controls::ControlSize::Small)
            .named(&tr!("Unassign %@", &shortcut.title))
            .on_activate(cx.listener(move |pane, _, _, cx| {
                pane.recording = None;
                cx.emit(SettingsEvent::Change(Change::Unassign(unassign.clone())));
            }))
            .track_focus(&focus[2]),
        );
    pane.text_row(
        &id,
        &shortcut.title,
        None,
        control.into_any_element(),
        pane.compact,
    )
}

pub(super) fn row(pane: &SettingsView, index: usize, cx: &mut Context<SettingsView>) -> AnyElement {
    let shortcut = &muxy_core::shortcuts::ALL[index];
    let id = shortcut.id;
    let description = shortcut
        .feature()
        .and_then(|feature| pane.snapshot.capabilities.reason(feature))
        .or_else(|| shortcut.description().map(muxy_core::l10n::translate));
    let recording = pane.recording.as_deref() == Some(id);
    let label = if recording {
        pane.recording_label()
    } else {
        bindings_label(&pane.snapshot.settings.keymap, id)
            .map_or_else(|| tr!("Not assigned"), Into::into)
    };
    let name = muxy_core::l10n::translate(&pane.shortcut_names[index]);
    let name = name.as_ref();
    let style = &pane.layout_style();
    let control = collection::actions(style)
        .min_height(pane.metrics.control_medium())
        .wrap(true)
        .child(
            controls::Button::new(style, format!("settings-button-{id}"), &label)
                .kind(ButtonKind::Recorder { recording })
                .size(controls::ControlSize::Small)
                .named(&tr!("%@: %@", name, &label))
                .on_activate(cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(id, window, cx);
                }))
                .track_focus(&pane.results.shortcut_focus[index][0]),
        )
        .child(
            controls::Button::new(style, format!("settings-button-reset-{id}"), &tr!("Reset"))
                .kind(ButtonKind::Ghost)
                .size(controls::ControlSize::Small)
                .named(&tr!("Reset %@", name))
                .on_activate(cx.listener(move |pane, _, _, cx| {
                    pane.recording = None;
                    cx.emit(SettingsEvent::Change(Change::Binding(id.into(), None)));
                }))
                .track_focus(&pane.results.shortcut_focus[index][1]),
        );
    pane.text_row(
        id,
        name,
        description.as_deref(),
        control.into_any_element(),
        pane.compact,
    )
}

impl SettingsView {
    pub(crate) fn show_keyboard(&mut self, cx: &mut Context<Self>) {
        self.finish_slider(cx);
        self.recording = None;
        self.cancel_quick_recording(cx);
        self.category = Category::Keyboard;
        self.section = None;
        self.query.clear();
        self.results.reset();
        self.search.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    pub(crate) fn begin_recording(
        &mut self,
        id: &str,
        window: &mut runtime::Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_quick_recording(cx);
        self.results.dirty = true;
        self.recording = Some(id.into());
        self.sequence.steps.clear();
        self.sequence.task = None;
        self.errors.remove(id);
        self.recorder_focus.recording = window.focused(cx).filter(|focus| *focus != self.focus);
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn recording_label(&self) -> runtime::SharedString {
        if self.sequence.steps.is_empty() {
            tr!("Press a shortcut…")
        } else {
            format!("{} …", self.sequence.steps.join(" ")).into()
        }
    }

    pub(super) fn record_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(id) = self.recording.clone() else {
            return;
        };
        self.results.dirty = true;
        cx.stop_propagation();
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            self.recording = None;
            self.sequence.steps.clear();
            self.sequence.task = None;
            self.restore_recorder_focus();
            cx.notify();
            return;
        }
        let sequence = self.sequence_recording()
            && id != super::terminal_lists::BINDING_CHORD
            && muxy_app_core::settings::Keymap::allows_sequence(&id);
        match recorded_chord(keystroke) {
            Ok(step) if sequence => {
                self.sequence.steps.push(step.to_string());
                if self.sequence.steps.len() >= muxy_app_core::settings::MAX_SEQUENCE_STEPS {
                    self.commit_recording(cx);
                } else {
                    self.sequence.task = Some(muxy_ui::task::after(
                        cx,
                        SEQUENCE_PAUSE,
                        Self::commit_recording,
                    ));
                }
            }
            Ok(chord) if id == super::terminal_lists::BINDING_CHORD => {
                self.recording = None;
                self.record_terminal_chord(chord);
            }
            Ok(chord) => {
                self.recording = None;
                cx.emit(SettingsEvent::Change(Change::Binding(id, Some(chord))));
            }
            Err(error) => {
                self.recording = None;
                self.sequence.steps.clear();
                self.sequence.task = None;
                self.errors.insert(id, format!("{error}"));
            }
        }
        self.restore_recorder_focus();
        cx.notify();
    }

    fn restore_recorder_focus(&mut self) {
        if self.recording.is_none()
            && let Some(focus) = self.recorder_focus.recording.take()
        {
            self.recorder_focus.restore = Some(focus);
        }
    }

    fn commit_recording(&mut self, cx: &mut Context<Self>) {
        self.sequence.task = None;
        let steps = std::mem::take(&mut self.sequence.steps);
        let Some(id) = self.recording.take() else {
            return;
        };
        self.restore_recorder_focus();
        if steps.is_empty() {
            return;
        }
        match steps.join(" ").parse::<muxy_app_core::settings::KeyChord>() {
            Ok(chord) => cx.emit(SettingsEvent::Change(Change::Binding(id, Some(chord)))),
            Err(error) => {
                self.errors.insert(id, format!("{error}"));
            }
        }
        self.results.dirty = true;
        cx.notify();
    }
}

pub(super) const SEQUENCE_PAUSE: std::time::Duration = std::time::Duration::from_millis(900);

#[derive(Default)]
pub(super) struct Sequence {
    pub(super) enabled: bool,
    pub(super) steps: Vec<String>,
    pub(super) task: Option<runtime::Task<()>>,
}

pub(crate) fn recorded_chord(
    keystroke: &Keystroke,
) -> muxy_app_core::settings::Result<muxy_app_core::settings::KeyChord> {
    let modifiers = keystroke.modifiers;
    let mut value = String::new();
    for (name, enabled) in [
        ("cmd", modifiers.platform),
        ("ctrl", modifiers.control),
        ("alt", modifiers.alt),
        ("shift", modifiers.shift),
        ("fn", modifiers.function),
    ] {
        if enabled {
            value.push_str(name);
            value.push('-');
        }
    }
    value.push_str(&keystroke.key);
    value.parse()
}
