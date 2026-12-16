use rune::{El, TextStyle, text};
use rune_kit::Kit;

use crate::theme::Metrics;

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
