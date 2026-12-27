use gpui::prelude::FluentBuilder;
use gpui::{
    Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::{
    Align, BorderWidth, Direction, Identified, Length, LiveRegion, Paint, Radius, Sides, Space,
    Stack, Style, TextStyle,
    components::{IconGlyph, v_flex},
    controls::emphasis,
    icon::Icon,
    popover::{self, Popover},
    theme::Theme,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToastKind {
    Success,
    Warning,
    Error,
}

impl ToastKind {
    #[must_use]
    pub fn accent(self, theme: &Theme) -> (Icon, Hsla) {
        match self {
            Self::Success => (Icon::CheckCircle, theme.diff_add),
            Self::Warning => (Icon::Alert, theme.warning),
            Self::Error => (Icon::OctagonX, theme.danger),
        }
    }
}

fn announcement(message: &str, body: Option<&str>) -> String {
    match body {
        Some(body) => format!("{message}\n{body}"),
        None => message.to_owned(),
    }
}

#[derive(Debug)]
#[must_use]
pub struct Banner(Stack<Identified>);

impl Banner {
    pub fn new(
        style: &Style,
        id: impl Into<gpui::ElementId>,
        kind: ToastKind,
        message: &str,
        body: Option<&str>,
    ) -> Self {
        let notice = kind == ToastKind::Success;
        let (icon, color) = kind.accent(&style.theme);
        let card = card(style)
            .test_selector(|| "workspace-toast".into())
            .relative()
            .max_width(Length::FULL)
            .when(!notice, |panel| panel.width(Length::scaled(380.0)))
            .child(mark(style, icon, color))
            .child(content(style, message, body, notice))
            .id(id)
            .label(announcement(message, body))
            .live_region(if notice {
                LiveRegion::Polite
            } else {
                LiveRegion::Assertive
            });
        Self(card)
    }
}

impl IntoElement for Banner {
    type Element = Stack<Identified>;

    fn into_element(self) -> Self::Element {
        self.0
    }
}

fn card(style: &Style) -> Stack {
    Popover::new(style)
        .surface()
        .direction(Direction::Row)
        .align(Align::Start)
        .gap(Space::S5)
        .padding_on(Sides::VERTICAL, Space::S5)
        .padding_on(Sides::HORIZONTAL, Space::S6)
}

fn mark(style: &Style, icon: Icon, color: Hsla) -> Stack {
    let ink = emphasis(&style.theme, color, popover::surface_color(&style.theme));
    Stack::block(style)
        .fixed()
        .padding_on(Sides::TOP, Space::S1)
        .child(IconGlyph::new(icon, style.metrics.icon_lg(), ink))
}

fn content(style: &Style, message: &str, body: Option<&str>, notice: bool) -> Div {
    let Style { theme, metrics: m } = style;
    v_flex()
        .min_w(px(0.0))
        .gap(m.spacing1())
        .when(notice, |text| text.max_w(m.scaled(360.0)))
        .when(!notice, Styled::flex_1)
        .child(
            div()
                .debug_selector(|| "workspace-toast-message".into())
                .text_size(m.font_headline())
                .font_weight(FontWeight::MEDIUM)
                .line_height(m.spacing8())
                .when(notice, Styled::truncate)
                .line_clamp(if notice { 1 } else { 3 })
                .child(message.replace(['\r', '\n'], " ")),
        )
        .when_some(body, |content, body| {
            let detail = div()
                .debug_selector(|| "workspace-toast-body".into())
                .text_size(m.font_emphasis())
                .line_height(m.line_height_field())
                .text_color(theme.fg_muted);
            if notice {
                content.child(detail.line_clamp(2).child(body.replace(['\r', '\n'], " ")))
            } else {
                content.child(
                    detail
                        .id("workspace-toast-body")
                        .max_h(m.scaled(120.0))
                        .overflow_y_scroll()
                        .child(body.to_owned()),
                )
            }
        })
}

pub fn compact_status(
    style: &Style,
    text: impl Into<SharedString>,
    kind: Option<ToastKind>,
) -> Stack {
    let theme = &style.theme;
    let color = kind.map_or(theme.fg_at_least(0.8), |kind| {
        theme.readable(kind.accent(theme).1)
    });
    Stack::block(style)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(color)
        .child(text.into())
}

pub fn tip(style: &Style, title: SharedString, text: impl IntoElement) -> Stack {
    card(style)
        .direction(Direction::Column)
        .align(Align::Stretch)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .gap(Space::S3)
                .text_style(TextStyle::EMPHASIS.weight(FontWeight::MEDIUM))
                .child(mark(style, Icon::Lightbulb, style.theme.accent))
                .child(title),
        )
        .child(
            Stack::block(style)
                .text_style(TextStyle::EMPHASIS.line_height(Length::scaled(18.0)))
                .text_paint(Paint::FgMuted)
                .child(text),
        )
}

pub fn callout(
    style: &Style,
    kind: ToastKind,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Stack {
    let (icon, color) = kind.accent(&style.theme);
    Stack::new(style)
        .align(Align::Start)
        .gap(Space::S5)
        .padding_on(Sides::VERTICAL, Space::S5)
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .radius(Radius::LG)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(color.opacity(0.28))
        .background(color.opacity(0.08))
        .child(mark(style, icon, color))
        .child(
            Stack::new(style)
                .direction(Direction::Column)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S1)
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::HEADLINE.weight(FontWeight::MEDIUM))
                        .text_paint(Paint::Fg)
                        .child(title.into()),
                )
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::EMPHASIS)
                        .text_paint(Paint::FgMuted)
                        .child(detail.into()),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Metrics;
    use gpui::Element;
    use gpui::accesskit::{Live, Node, Role};

    #[gpui::test]
    fn banners_announce_the_full_detail_with_the_right_urgency(cx: &mut gpui::TestAppContext) {
        use crate::theme::ColorScheme;
        cx.update(|_| {
            let style = Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            );
            for (kind, role, urgency) in [
                (ToastKind::Success, Role::Status, Live::Polite),
                (ToastKind::Warning, Role::Alert, Live::Assertive),
                (ToastKind::Error, Role::Alert, Live::Assertive),
            ] {
                let message = "Backup";
                let detail = "Drive A\nDrive B";
                let banner =
                    Banner::new(&style, "result", kind, message, Some(detail)).into_element();
                let mut node = Node::new(banner.a11y_role().expect("role"));
                banner.write_a11y_info(&mut node);
                assert_eq!(node.role(), role);
                assert_eq!(node.live(), Some(urgency));
                assert_eq!(node.label(), Some(format!("{message}\n{detail}").as_str()));
            }
        });
    }
}
