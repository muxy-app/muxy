use super::{Category, SettingsEvent, SettingsView};
use crate::l10n::tr;
use crate::model::preferences::Change;
use muxy_ui::controls::{self, ButtonKind, collection};
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement, Keystroke};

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
        tr!("Press a shortcut…")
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
    let chord = pane.snapshot.settings.keymap.binding(id);
    let label = if recording {
        tr!("Press a shortcut…")
    } else {
        chord.map_or_else(
            || tr!("Not assigned"),
            |chord| chord.as_str().to_owned().into(),
        )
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
                .size(controls::ControlSize::Small)
                .named(&tr!("Reset %@", name))
                .on_activate(cx.listener(move |pane, _, _, cx| {
                    pane.recording = None;
                    cx.emit(SettingsEvent::Change(Change::Binding(id.into(), None)));
                }))
                .track_focus(&pane.results.shortcut_focus[index][1]),
        )
        .child(
            controls::Button::new(
                style,
                format!("settings-button-unassign-{id}"),
                &tr!("Unassign"),
            )
            .size(controls::ControlSize::Small)
            .named(&tr!("Unassign %@", name))
            .enabled(chord.is_some())
            .on_activate(cx.listener(move |pane, _, _, cx| {
                pane.recording = None;
                cx.emit(SettingsEvent::Change(Change::Unassign(id.into())));
            }))
            .track_focus(&pane.results.shortcut_focus[index][2]),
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
        self.errors.remove(id);
        self.recorder_focus.recording = window.focused(cx).filter(|focus| *focus != self.focus);
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn record_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(id) = self.recording.take() else {
            return;
        };
        self.recorder_focus.restore = self.recorder_focus.recording.take();
        self.results.dirty = true;
        cx.stop_propagation();
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            cx.notify();
            return;
        }
        match recorded_chord(keystroke) {
            Ok(chord) if id == super::terminal_lists::BINDING_CHORD => {
                self.record_terminal_chord(chord);
            }
            Ok(chord) => cx.emit(SettingsEvent::Change(Change::Binding(id, Some(chord)))),
            Err(error) => {
                self.errors.insert(id, format!("{error}"));
            }
        }
        cx.notify();
    }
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
