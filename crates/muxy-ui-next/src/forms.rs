use rune::{El, Tx};
use rune_kit::Kit;

use crate::{Size, State, theme::Metrics, tr};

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
    fn snap(self, raw: f64) -> f64 {
        if raw <= self.min {
            return self.min;
        }
        if self.max - raw < self.step / 2.0 {
            return self.max;
        }
        let ticks = ((raw - self.min) / self.step).round();
        rune_kit::headless::number_field::round_to_decimals(self.min + ticks * self.step, 12)
            .clamp(self.min, self.max)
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

#[cfg(test)]
mod tests;
