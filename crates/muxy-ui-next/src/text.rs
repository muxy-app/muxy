use rune::{El, HelpLook, TextStyle, text};
use rune_kit::{Kit, TooltipAppearance, TooltipStyle};

use crate::theme::Metrics;

pub fn help_look(k: &Kit) -> HelpLook {
    let m = k.ext::<Metrics>();
    let (enter, exit, scale) = crate::motion::TOOLTIP_FADE;
    TooltipStyle::from_kit(k, TooltipAppearance::Compact)
        .font(k.caption())
        .max_width(m.notice_width())
        .padding(m.space_8(), m.space_4())
        .radius(m.space_5())
        .border(m.stroke(), k.c.border_base)
        .help_look()
        .gap(m.space_4())
        .margin(m.space_8())
        .fade(enter, exit, scale)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Caption,
    Button,
    Field,
    Label,
    Body,
    Title,
    Heading,
    Display,
    Mono,
}

impl Text {
    pub fn style(self, k: &Kit) -> TextStyle {
        match self {
            Self::Caption => k.caption(),
            Self::Button => k.ty.small_medium.lh(k.ext::<Metrics>().space_16()),
            Self::Field => k.ty.ui,
            Self::Label => k.ty.text_xsmall_medium,
            Self::Body => k.ty.body,
            Self::Title => k.ext::<Metrics>().title(),
            Self::Heading => k.ext::<Metrics>().heading(),
            Self::Display => k.ext::<Metrics>().display(),
            Self::Mono => k.ty.mono,
        }
    }

    pub fn truncated(self, k: &Kit, value: impl Into<String>) -> El {
        let value = value.into();
        let label = text(value.as_str())
            .font(self.style(k))
            .color(k.c.text_base)
            .truncate();
        Tooltip::new(value).when_truncated().build(label)
    }
}

#[derive(Debug)]
#[must_use]
pub struct Tooltip {
    text: String,
    truncated: bool,
}

impl Tooltip {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            truncated: false,
        }
    }

    pub fn when_truncated(mut self) -> Self {
        self.truncated = true;
        self
    }

    pub fn shortcut(mut self, chord: &str) -> Self {
        let shortcut = crate::keybinding::shortcut(chord);
        if !shortcut.is_empty() {
            self.text = format!("{} ({shortcut})", self.text);
        }
        self
    }

    pub fn build(self, trigger: El) -> El {
        if self.truncated {
            trigger.help_when_truncated(self.text)
        } else {
            trigger.help(self.text)
        }
    }
}
