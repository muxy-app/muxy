use super::{Category, SettingsEvent, SettingsView};
use crate::model::preferences::Change;
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, Keystroke, ParentElement, Styled, div,
};
use muxy_ui::{controls, tr};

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
    let label = if pane.recording.as_deref() == Some(id.as_str()) {
        tr!("Press a shortcut…")
    } else {
        shortcut.chord.as_ref().map_or_else(
            || tr!("Not assigned"),
            |chord| chord.as_str().to_owned().into(),
        )
    };
    let focus = &pane.results.extension_focus[&id];
    let (record, reset, unassign) = (id.clone(), id.clone(), id.clone());
    let control = div()
        .flex()
        .flex_wrap()
        .gap(pane.layout_metrics.scaled(6.0))
        .child(
            controls::button(
                pane.style(),
                &id,
                controls::Button::secondary(&label).named(&tr!("%@: %@", &shortcut.title, &label)),
                cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(&record, window, cx);
                }),
            )
            .track_focus(&focus[0]),
        )
        .child(
            controls::button(
                pane.style(),
                &format!("reset-{id}"),
                controls::Button::secondary(&tr!("Reset")).named(&tr!("Reset %@", &shortcut.title)),
                cx.listener(move |pane, _, _, cx| {
                    pane.recording = None;
                    cx.emit(SettingsEvent::Change(Change::Binding(reset.clone(), None)));
                }),
            )
            .track_focus(&focus[1]),
        )
        .child(
            controls::button(
                pane.style(),
                &format!("unassign-{id}"),
                controls::Button::secondary(&tr!("Unassign"))
                    .named(&tr!("Unassign %@", &shortcut.title)),
                cx.listener(move |pane, _, _, cx| {
                    pane.recording = None;
                    cx.emit(SettingsEvent::Change(Change::Unassign(unassign.clone())));
                }),
            )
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
    let control = div()
        .flex()
        .flex_wrap()
        .gap(pane.layout_metrics.scaled(6.0))
        .child(
            controls::button(
                pane.style(),
                id,
                controls::Button::secondary(&label).named(&tr!("%@: %@", name, &label)),
                cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(id, window, cx);
                }),
            )
            .track_focus(&pane.results.shortcut_focus[index][0]),
        )
        .child(
            controls::button(
                pane.style(),
                &format!("reset-{id}"),
                controls::Button::secondary(&tr!("Reset")).named(&tr!("Reset %@", name)),
                cx.listener(move |pane, _, _, cx| {
                    pane.recording = None;
                    cx.emit(SettingsEvent::Change(Change::Binding(id.into(), None)));
                }),
            )
            .track_focus(&pane.results.shortcut_focus[index][1]),
        );
    pane.row_with_description(
        id,
        &pane.shortcut_names[index],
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
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_quick_recording(cx);
        self.results.dirty = true;
        self.recording = Some(id.into());
        self.sequence.steps.clear();
        self.sequence.task = None;
        self.errors.remove(id);
        self.focus.focus(window);
        cx.notify();
    }

    pub(super) fn recording_label(&self) -> gpui::SharedString {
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
                    self.sequence.task = Some(cx.spawn(async move |pane, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(SEQUENCE_PAUSE_MS))
                            .await;
                        let _ = pane.update(cx, Self::commit_recording);
                    }));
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
        cx.notify();
    }

    fn commit_recording(&mut self, cx: &mut Context<Self>) {
        self.sequence.task = None;
        let steps = std::mem::take(&mut self.sequence.steps);
        let Some(id) = self.recording.take() else {
            return;
        };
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

const SEQUENCE_PAUSE_MS: u64 = 900;

#[derive(Default)]
pub(super) struct Sequence {
    pub(super) enabled: bool,
    pub(super) steps: Vec<String>,
    pub(super) task: Option<gpui::Task<()>>,
}

fn recorded_chord(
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
