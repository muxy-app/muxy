use rune::{Chord, ChordKey, El, PhysicalInput, PhysicalKeyCode, Tx, col, row, text};
use rune_kit::{
    Kit, NumberFieldState, ShortcutRecorderState,
    headless::{
        number_field::{parse_commit_number, round_to_decimals},
        shortcut::ShortcutStep,
    },
};

use crate::{Button, ButtonKind, Size, State, theme::Metrics, tr};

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

    pub fn picker_trigger(self, k: &Kit, key: &str, value: &str, width: f32) -> El {
        let m = k.ext::<Metrics>();
        row()
            .key(key)
            .role("combobox")
            .label(self.label)
            .a11y_value(value)
            .tab_always(true)
            .press_on_return()
            .cursor(rune::Cursor::Pointer)
            .center_y()
            .w(width)
            .h(m.control_medium())
            .px(m.space_8() + m.stroke())
            .gap(m.space_6())
            .radius(k.radius.sm)
            .fill(k.ext::<crate::theme::Colors>().surface)
            .border(m.stroke(), k.c.border_base)
            .hover_fill(k.c.hover)
            .focus_visible_within_ring(m.stroke(), -m.stroke(), k.c.bg_accent)
            .child(
                crate::Text::Caption
                    .truncated(k, value)
                    .font(k.caption())
                    .color(k.c.text_base)
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            )
            .child(crate::Icon::ChevronsUpDown.sized(m.icon_md(), k.c.text_muted))
    }

    pub fn row(self, k: &Kit, control: El, stacked: bool) -> El {
        self.list_row(k, control, stacked, None)
    }

    pub fn list_row(self, k: &Kit, mut control: El, stacked: bool, items: Option<El>) -> El {
        let m = k.ext::<Metrics>();
        let mut copy = col().min_w(0.0).shrink().gap(m.space_5());
        let mut label = self.label.to_owned();
        if self.required {
            control = control
                .required(true)
                .append_control_description(tr!("Required"));
            label.push_str(" *");
        }
        copy.push_child(
            text(label)
                .wrap()
                .font(m.form_text(m.headline()))
                .color(k.c.text_base),
        );
        if let Some(help) = self.help {
            copy.push_child(text(help).wrap().font(m.help()).color(k.c.text_muted));
            control = control.append_control_description(help);
        }
        let error = self.error.filter(|e| !e.trim().is_empty());
        if let Some(message) = error {
            control = control.invalid(true).append_control_description(message);
        }
        let control = self
            .state
            .finish(control, k, Size::Default, k.c.text_base, k.c.bg_base);
        let header = if stacked {
            col().gap(m.space_12()).child(copy)
        } else {
            row().center_y().gap(m.space_24()).child(copy.grow(1.0))
        };
        let mut field = col()
            .w_full()
            .pt(m.space_22())
            .pb(m.space_22() + m.stroke())
            .gap(m.space_12())
            .border_sides([0.0, 0.0, m.stroke(), 0.0], k.c.border_base)
            .child(header.child(control))
            .children(items);
        if let Some(message) = error {
            field = field.pb(m.space_16()).child(
                text(message)
                    .wrap()
                    .font(k.caption())
                    .color(k.c.danger.fg)
                    .role("alert"),
            );
        }
        field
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
            .height(k.ext::<Metrics>().control_medium())
            .caret_color(k.c.bg_accent)
            .text_style(k.ty.ui)
            .build(&crate::input::editor_kit(k, !state.text().is_empty()));
        crate::input::framed(k, field).key(key)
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
        row()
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
        let mut kit = k.clone();
        kit.c.layer_03 = k.c.border_base;
        kit.c.knob = k.c.text_contrast;
        kit.c.hover = kit.c.knob;
        kit.c.pressed = kit.c.knob;
        kit.c.border_base = crate::theme::TRANSPARENT;
        kit.elevation.knob.clear();
        rune_kit::Slider::new(key, value as f32)
            .range(self.min as f32..=self.max as f32)
            .keyboard_step(self.step as f32)
            .label(label)
            .hide_label()
            .control_size(rune_kit::ControlSize::Small)
            .width(k.ext::<Metrics>().slider_width())
            .on_change_tx(move |s, v, done, tx| change(s, self.snap(v.into()), done, tx))
            .build(&kit)
            .shrink()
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

    pub fn begin(&mut self) {
        self.capture.mark_unregistered();
        self.capture.begin();
    }
    pub fn listen<S: 'static>(
        button: El,
        access: impl Fn(&mut S) -> &mut Self + Clone + 'static,
        change: impl Fn(&mut S, String, &mut Tx) + 'static,
    ) -> El {
        let start = access.clone();
        button
            .on_press(move |s: &mut S| {
                let recorder = start(s);
                if recorder.recording() {
                    recorder.capture.cancel();
                } else {
                    recorder.begin();
                }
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
            })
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
        let content = chord.map_or_else(|| prompt.to_string(), crate::keybinding::shortcut);
        let button = Button::new(ButtonKind::Secondary, content)
            .build(k)
            .label(field.label)
            .key(key)
            .a11y_value(chord.unwrap_or(&prompt))
            .tab_always(true)
            .press_on_return();
        let button = Self::listen(button, access, change);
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
        let prompt = tr!("Browse…");
        let text = if value.is_empty() { &*prompt } else { value };
        let button = Button::new(ButtonKind::Secondary, text)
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
