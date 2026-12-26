use super::{Options, Stack, StackState, Text};
use crate::{Color, FontFamily, FontWeight, Paint, Style};
use gpui::{
    App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, StyledText, TextRun, Window,
    div,
};

#[derive(Clone, Debug)]
#[must_use]
pub struct Span {
    text: SharedString,
    weight: Option<FontWeight>,
    family: Option<SharedString>,
    paint: Option<Paint>,
    background: Option<Color>,
}

impl Span {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            weight: None,
            family: None,
            paint: None,
            background: None,
        }
    }

    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }

    pub fn family(mut self, family: FontFamily) -> Self {
        self.family = Some(family.resolve());
        self
    }

    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.paint = Some(paint.into());
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }
}

pub(super) struct Run {
    len: usize,
    weight: Option<FontWeight>,
    family: Option<SharedString>,
    color: Option<Color>,
    background: Option<Color>,
}

impl Run {
    fn resolve(self, inherited: &gpui::TextStyle) -> TextRun {
        let mut run = inherited.to_run(self.len);
        if let Some(weight) = self.weight {
            run.font.weight = weight;
        }
        if let Some(family) = self.family {
            run.font.family = family;
        }
        if let Some(color) = self.color {
            run.color = color;
        }
        run.background_color = self.background;
        run
    }
}

pub(super) enum Content {
    Plain(SharedString),
    Spans(String, Vec<Run>),
}

#[derive(IntoElement)]
struct StyledSpans {
    text: StyledText,
    runs: Vec<Run>,
}

impl RenderOnce for StyledSpans {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let inherited = window.text_style();
        let runs = self
            .runs
            .into_iter()
            .map(|run| run.resolve(&inherited))
            .collect();
        self.text.with_runs(runs)
    }
}

impl Text {
    #[track_caller]
    pub fn new(style: &Style, text: impl Into<SharedString>) -> Self {
        Self {
            style: style.clone(),
            element: div(),
            options: Options::default(),
            content: Content::Plain(text.into()),
        }
    }
}

impl<S: StackState> Text<S> {
    pub fn span(mut self, span: Span) -> Self {
        if span.text.is_empty() {
            return self;
        }
        let (mut text, mut runs) = match self.content {
            Content::Plain(prefix) => {
                let mut runs = Vec::new();
                if !prefix.is_empty() {
                    runs.push(Run {
                        len: prefix.len(),
                        weight: None,
                        family: None,
                        color: None,
                        background: None,
                    });
                }
                (prefix.to_string(), runs)
            }
            Content::Spans(text, runs) => (text, runs),
        };
        text.push_str(&span.text);
        runs.push(Run {
            len: span.text.len(),
            weight: span.weight,
            family: span.family,
            color: span.paint.map(|paint| self.style.paint(paint)),
            background: span.background,
        });
        self.content = Content::Spans(text, runs);
        self
    }

    pub fn truncate(mut self) -> Self {
        self.element = self.element.truncate().line_clamp(1);
        self
    }

    pub fn line_clamp(mut self, lines: usize) -> Self {
        self.element = self
            .element
            .whitespace_normal()
            .text_ellipsis()
            .line_clamp(lines.max(1));
        self
    }
}

impl<S: StackState> IntoElement for Text<S> {
    type Element = Stack<S>;

    fn into_element(self) -> Self::Element {
        let element = match self.content {
            Content::Plain(text) => self.element.child(text),
            Content::Spans(text, runs) => self.element.child(StyledSpans {
                text: StyledText::new(text),
                runs,
            }),
        };
        Stack {
            style: self.style,
            element,
            options: self.options,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, Metrics, Theme};
    use std::rc::Rc;

    #[test]
    fn run_fonts_inherit_the_base_independently_across_multibyte_spans() {
        let style = Style::new(
            Rc::new(Theme::from_scheme(&ColorScheme::default())),
            Metrics::new(1.0),
        );
        let base = gpui::TextStyle {
            font_family: "base".into(),
            font_weight: FontWeight::MEDIUM,
            ..gpui::TextStyle::default()
        };
        let prefix = "日本語";
        let bold = "é";
        let code = "λ";
        let text = Text::new(&style, prefix)
            .span(Span::new(bold).weight(FontWeight::BOLD))
            .span(Span::new(code).family(FontFamily::Monospace));
        let Content::Spans(content, runs) = text.content else {
            panic!("missing styled runs");
        };
        let runs = runs
            .into_iter()
            .map(|run| run.resolve(&base))
            .collect::<Vec<_>>();
        let mut emphasis = base.to_run(bold.len());
        emphasis.font.weight = FontWeight::BOLD;
        let mut monospace = base.to_run(code.len());
        monospace.font.family = crate::font::monospace();
        assert_eq!(runs, [base.to_run(prefix.len()), emphasis, monospace]);
        let _ = StyledText::new(content).with_runs(runs);
    }
}
