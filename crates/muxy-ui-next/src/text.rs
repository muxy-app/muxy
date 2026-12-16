use rune::{El, HelpLook, TextStyle, text};
use rune_kit::{Kit, TooltipAppearance, TooltipStyle};

use crate::theme::Metrics;

pub fn help_look(k: &Kit) -> HelpLook {
    let m = k.ext::<Metrics>();
    TooltipStyle::from_kit(k, TooltipAppearance::Compact)
        .font(k.caption())
        .padding(m.space_8(), m.space_4())
        .radius(k.radius.md)
        .border(m.stroke(), k.c.border_base)
        .help_look()
        .gap(m.space_4())
        .margin(m.space_8())
        .fade(0.0, 0.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Caption,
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
        text(value.as_str())
            .font(self.style(k))
            .color(k.c.text_base)
            .truncate()
            .help_when_truncated(value)
    }
}
