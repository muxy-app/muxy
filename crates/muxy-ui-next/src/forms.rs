use rune::El;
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

#[cfg(test)]
mod tests;
