use super::{Category, SettingsEvent, SettingsView};
use crate::l10n::tr;
use crate::model::preferences::Change;
use crate::views::command_palette::chord_label;
use crate::views::workspace::commands::{GROUPS, shortcut_title, title_in_vertical_tabs};
use muxy_core::shortcuts::ALL;
use muxy_ui::Style;
use muxy_ui::controls::{self, ButtonKind, collection};
use muxy_ui::runtime::{self, AnyElement, Context, FocusHandle, IntoElement, Keystroke};

pub(super) fn matching(pane: &SettingsView) -> Vec<(&'static str, Vec<usize>)> {
    GROUPS
        .iter()
        .filter_map(|group| {
            let rows: Vec<_> = group
                .actions
                .iter()
                .filter(|action| {
                    let id = action.id.name();
                    let name = format!(
                        "{} {} {} {}",
                        shortcut_title(id).unwrap_or_default(),
                        title_in_vertical_tabs(action.id).unwrap_or_default(),
                        muxy_core::l10n::translate(group.heading),
                        id.replace(['_', '.'], " ")
                    );
                    pane.matches(Category::Keyboard, &name)
                })
                .map(|action| action.id as usize)
                .collect();
            (!rows.is_empty()).then_some((group.heading, rows))
        })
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
            |chord| chord_label(chord.as_str()).into(),
        )
    };
    let focus = &pane.results.extension_focus[&id];
    let (record, unassign) = (id.clone(), id.clone());
    let style = &pane.layout_style();
    let reset = shortcut
        .changed
        .then(|| reset_button(style, &id, &shortcut.title, focus, cx));
    let control = collection::actions(style)
        .min_height(pane.metrics.control_medium())
        .wrap(true)
        .children(reset)
        .child(
            controls::Button::new(style, format!("settings-button-{id}"), &label)
                .kind(ButtonKind::Recorder { recording })
                .size(controls::ControlSize::Small)
                .named(&tr!("%@: %@", &shortcut.title, &label))
                .on_activate(cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(&record, window, cx);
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

fn reset_button(
    style: &Style,
    id: &str,
    name: &str,
    focus: &[FocusHandle; 3],
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let reset = id.to_owned();
    let recorder = focus[1].clone();
    controls::Button::new(style, format!("settings-button-reset-{id}"), &tr!("Reset"))
        .size(controls::ControlSize::Small)
        .named(&tr!("Reset %@", name))
        .test_selector({
            let id = id.to_owned();
            move || format!("settings-reset-{id}")
        })
        .on_activate(cx.listener(move |pane, _, window, cx| {
            pane.recording = None;
            recorder.focus(window, cx);
            cx.emit(SettingsEvent::Change(Change::Binding(reset.clone(), None)));
        }))
        .track_focus(&focus[0])
        .into_any_element()
}

pub(super) fn row(pane: &SettingsView, index: usize, cx: &mut Context<SettingsView>) -> AnyElement {
    let shortcut = &ALL[index];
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
            |chord| chord_label(chord.as_str()).into(),
        )
    };
    let name = shortcut_title(id).unwrap_or_default();
    let name = name.as_ref();
    let style = &pane.layout_style();
    let focus = &pane.results.shortcut_focus[index];
    let reset = pane
        .snapshot
        .settings
        .keymap
        .changed(id)
        .then(|| reset_button(style, id, name, focus, cx));
    let control = collection::actions(style)
        .min_height(pane.metrics.control_medium())
        .wrap(true)
        .children(reset)
        .child(
            controls::Button::new(style, format!("settings-button-{id}"), &label)
                .kind(ButtonKind::Recorder { recording })
                .size(controls::ControlSize::Small)
                .named(&tr!("%@: %@", name, &label))
                .on_activate(cx.listener(move |pane, _, window, cx| {
                    pane.begin_recording(id, window, cx);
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
            .named(&tr!("Unassign %@", name))
            .enabled(chord.is_some())
            .on_activate(cx.listener(move |pane, _, _, cx| {
                pane.recording = None;
                cx.emit(SettingsEvent::Change(Change::Unassign(id.into())));
            }))
            .track_focus(&focus[2]),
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
                self.errors.insert(id, error);
            }
        }
        cx.notify();
    }
}

pub(crate) fn recorded_chord(
    keystroke: &Keystroke,
) -> Result<muxy_app_core::settings::KeyChord, String> {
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
    value
        .parse()
        .map_err(|_| tr!("That key can't be used in a shortcut.").to_string())
}
