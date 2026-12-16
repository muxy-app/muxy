use rune::{Chord, ChordKey, El, PhysicalInput, PhysicalKeyCode, Tx};
use rune_kit::{
    Kit, NumberFieldState, ShortcutRecorderState,
    headless::{
        number_field::{parse_commit_number, round_to_decimals},
        shortcut::ShortcutStep,
    },
};

use crate::{Button, ButtonKind, Icon, Size, State, theme::Metrics, tr};

#[derive(Clone, Copy, Debug, Default)]
pub struct Field<'a> {
    pub label: &'a str,
    pub required: bool,
    pub help: Option<&'a str>,
    pub error: Option<&'a str>,
    pub state: State,
}

impl<'a> Field<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            ..Self::default()
        }
    }

    pub fn build(self, k: &Kit, mut control: El) -> El {
        let mut field = rune_kit::Field::new();
        if self.required {
            control = control
                .required(true)
                .append_control_description(tr!("Required"));
            field = field.label(format!("{} *", self.label));
        } else {
            field = field.label(self.label);
        }
        if let Some(help) = self.help {
            field = field.suffix(help);
        }
        if let Some(error) = self.error.filter(|e| !e.trim().is_empty()) {
            control = control.invalid(true);
            field = field.error(error);
        }
        let control = self
            .state
            .finish(control, k, Size::Default, k.c.text_base, k.c.layer_02);
        field
            .control(control)
            .build(k)
            .gap(k.ext::<Metrics>().space_8())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NumberRange {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl NumberRange {
    pub fn number_field<S: 'static>(
        self,
        k: &Kit,
        key: &str,
        label: &str,
        state: &NumberFieldState,
        access: impl Fn(&mut S) -> &mut NumberFieldState + 'static,
        commit: impl Fn(&mut S, f64, &mut Tx) + 'static,
    ) -> El {
        let invalid = state.is_invalid();
        let focused = state.is_focused();
        let reverted = state
            .value()
            .filter(|_| parse_commit_number(state.text()).is_none());
        let field = rune_kit::NumberField::new(state)
            .range(self.min..=self.max)
            .step(self.step)
            .allow_empty(false)
            .label(label)
            .select_all_on_focus(true)
            .on_edit(access)
            .on_commit_tx(move |s, value, tx| {
                if let Some(v) = value
                    && value != reverted
                {
                    commit(s, v, tx);
                }
            })
            .width(None)
            .plain()
            .height(k.ext::<Metrics>().control())
            .text_style(k.ty.body)
            .build(&crate::input::editor_kit(k, !state.text().is_empty()));
        crate::input::chrome(k, field, State::Rest, focused, invalid).key(key)
    }

    pub fn slider_field<S: 'static>(
        self,
        k: &Kit,
        key: &str,
        label: &str,
        state: &NumberFieldState,
        access: impl Fn(&mut S) -> &mut NumberFieldState + Clone + 'static,
        change: impl Fn(&mut S, f64, bool, &mut Tx) + Clone + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        let commit = change.clone();
        let submit = move |s: &mut S, v, tx: &mut Tx| commit(s, v, true, tx);
        let number_key = format!("{key}-number");
        let number = self.number_field(k, &number_key, label, state, access.clone(), submit);
        let v = state.value().unwrap_or(self.min);
        let slider = self.slider(k, key, label, v, move |s, v, done, tx| {
            access(s).set_value(Some(v));
            change(s, v, done, tx);
        });
        rune::row()
            .w_full()
            .center_y()
            .gap(m.space_8())
            .child(slider)
            .child(number.w(m.number_width()))
    }

    fn snap(self, raw: f64) -> f64 {
        if raw <= self.min {
            return self.min;
        }
        if self.max - raw < self.step / 2.0 {
            return self.max;
        }
        let ticks = ((raw - self.min) / self.step).round();
        round_to_decimals(self.min + ticks * self.step, 12).clamp(self.min, self.max)
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Rune slider geometry and actions use f32"
    )]
    pub fn slider<S: 'static>(
        self,
        k: &Kit,
        key: &str,
        label: &str,
        value: f64,
        change: impl Fn(&mut S, f64, bool, &mut Tx) + 'static,
    ) -> El {
        rune_kit::Slider::new(key, value as f32)
            .range(self.min as f32..=self.max as f32)
            .keyboard_step(self.step as f32)
            .label(label)
            .hide_label()
            .fill()
            .on_change_tx(move |s, v, done, tx| change(s, self.snap(v.into()), done, tx))
            .build(k)
            .instant_changes()
            .motion(rune::Spring::NONE)
            .tab_always(true)
    }
}

#[derive(Debug, Default)]
pub struct ShortcutRecorder {
    capture: ShortcutRecorderState,
    function: bool,
}

impl ShortcutRecorder {
    fn input(&mut self, event: &PhysicalInput) -> ShortcutStep {
        match event {
            PhysicalInput::Key {
                key: PhysicalKeyCode::Fn,
                pressed,
                ..
            } => self.function = *pressed,
            PhysicalInput::FocusLost => self.function = false,
            _ => {}
        }
        self.capture.step_physical(event, false, true)
    }

    fn chord(&self, shortcut: Option<&rune::Shortcut>) -> Result<String, rune::ShortcutError> {
        let key = shortcut.map_or(ChordKey::Backspace, |v| v.to_chord().key());
        let m = shortcut.map(rune::Shortcut::modifiers).unwrap_or_default();
        let mut value = String::new();
        for (name, down) in [
            ("cmd-", m.logo),
            ("ctrl-", m.ctrl),
            ("alt-", m.alt),
            ("shift-", m.shift),
            ("fn-", self.function),
        ] {
            if down {
                value.push_str(name);
            }
        }
        match key {
            ChordKey::PrintScreen => {
                return Err(rune::ShortcutError::InvalidAccelerator(
                    Chord::new(key).to_string(),
                ));
            }
            ChordKey::Char(c) if c != ' ' => value.push(c),
            _ => value.push_str(&Chord::new(key).to_string()),
        }
        Ok(value)
    }

    pub fn recording(&self) -> bool {
        self.capture.is_recording()
    }

    pub fn build<S: 'static>(
        &self,
        k: &Kit,
        key: &str,
        field: Field<'_>,
        chord: Option<&str>,
        access: impl Fn(&mut S) -> &mut Self + Clone + 'static,
        change: impl Fn(&mut S, String, &mut Tx) + 'static,
    ) -> El {
        let prompt = if self.recording() {
            tr!("Press a shortcut…")
        } else {
            tr!("Not assigned")
        };
        let chord = chord.filter(|_| !self.recording());
        let content = chord.map_or_else(
            || crate::Text::Label.truncated(k, &*prompt),
            |v| crate::keybinding(k, v),
        );
        let button = rune_kit::Button::new(field.label)
            .skin(ButtonKind::Secondary.skin(k, self.recording()))
            .label_with(move |_, _| content)
            .build(k)
            .key(key)
            .a11y_value(chord.unwrap_or(&prompt))
            .tab_always(true)
            .press_on_return();
        let start = access.clone();
        let button = button
            .on_press(move |s: &mut S| {
                let recorder = start(s);
                recorder.capture.mark_unregistered();
                recorder.capture.begin();
            })
            .on_physical_input(move |s, event, tx| {
                let recorder = access(s);
                match recorder.input(event) {
                    ShortcutStep::Pass => false,
                    ShortcutStep::Consumed => true,
                    ShortcutStep::Propose(next) => {
                        match recorder.chord(next.as_ref()) {
                            Ok(value) => {
                                recorder.capture.finish_change(next, Ok(()));
                                change(s, value, tx);
                            }
                            Err(e) => recorder.capture.finish_change(next, Err(e)),
                        }
                        true
                    }
                }
            });
        let rejection = self.capture.rejection().map(|_| tr!("Unsupported key"));
        let error = rejection.as_deref().or(field.error);
        Field { error, ..field }.build(k, button)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PathPicker {
    File,
    Files,
    Folder,
}

impl PathPicker {
    pub fn build<S: 'static>(
        self,
        k: &Kit,
        key: &str,
        field: Field<'_>,
        value: &str,
        options: rune::FileDialogOptions,
        answer: impl Fn(&mut S, rune::FileDialogFilesResult, &mut Tx) + Clone + 'static,
    ) -> El {
        let icon = match self {
            Self::Folder => Icon::Folder,
            _ => Icon::File,
        };
        let prompt = tr!("Browse…");
        let text = if value.is_empty() { &*prompt } else { value };
        let button = Button::new(ButtonKind::Secondary, text)
            .icon(icon)
            .build(k)
            .key(key)
            .label(field.label)
            .a11y_value(value)
            .tab_always(true)
            .press_on_return()
            .on_press(move |_: &mut S, tx: &mut Tx| {
                let reply = answer.clone();
                let options = options.clone();
                if matches!(self, Self::Files) {
                    return tx.open_files(options, reply);
                }
                let single = move |s: &mut S, result: rune::FileDialogResult, tx: &mut Tx| {
                    reply(s, result.map(|path| path.map(|p| vec![p])), tx);
                };
                if matches!(self, Self::Folder) {
                    tx.open_folder(options, single);
                } else {
                    tx.open_file(options, single);
                }
            });
        field.build(k, button)
    }
}

#[cfg(test)]
mod tests;
