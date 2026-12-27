use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    SharedString, Styled, canvas, div, px,
};
use std::cell::Cell;
use std::rc::Rc;

use crate::{
    Align, BorderWidth, Direction, Identified, Length, LiveRegion, Paint, Radius, Scroll, Sides,
    Space, Stack, Style, TextStyle,
    components::{IconGlyph, v_flex},
    controls::emphasis,
    icon::Icon,
    popover::{self, Popover},
    theme::Theme,
};

const WIDTH: f32 = 380.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToastKind {
    Success,
    Info,
    Warning,
    Error,
}

impl ToastKind {
    #[must_use]
    pub fn accent(self, theme: &Theme) -> (Icon, Hsla) {
        match self {
            Self::Success => (Icon::CheckCircle, theme.diff_add),
            Self::Info => (Icon::Info, theme.accent),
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
        let text = passing(style, message, body).into_any_element();
        Self::build(style, id.into(), kind, message, body, text, None)
    }

    pub fn lasting(
        style: &Style,
        id: impl Into<gpui::ElementId>,
        kind: ToastKind,
        message: &str,
        body: Option<&str>,
    ) -> Self {
        let edge = Rc::new(Cell::new(Pixels::ZERO));
        let text = lasting_text(style, message, body, edge.clone());
        Self::build(style, id.into(), kind, message, body, text, Some(edge))
    }

    fn build(
        style: &Style,
        id: gpui::ElementId,
        kind: ToastKind,
        message: &str,
        body: Option<&str>,
        text: AnyElement,
        scrollbar_edge: Option<Rc<Cell<Pixels>>>,
    ) -> Self {
        let (icon, color) = kind.accent(&style.theme);
        let lasting = scrollbar_edge.is_some();
        let card = card(style)
            .test_selector(|| "workspace-toast".into())
            .relative()
            .max_width(if lasting {
                Length::FULL
            } else {
                Length::scaled(WIDTH)
            })
            .when(lasting, |panel| panel.width(Length::scaled(WIDTH)))
            .child(mark(style, icon, color))
            .child(text)
            .children(scrollbar_edge.map(|edge| {
                canvas(
                    move |bounds, _, _| edge.set(bounds.right()),
                    |_, (), _, _| (),
                )
                .absolute()
                .inset_0()
            }))
            .id(id)
            .label(announcement(message, body))
            .live_region(match kind {
                ToastKind::Success | ToastKind::Info => LiveRegion::Polite,
                ToastKind::Warning | ToastKind::Error => LiveRegion::Assertive,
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

fn title(style: &Style, message: &str) -> Div {
    let m = &style.metrics;
    div()
        .debug_selector(|| "workspace-toast-message".into())
        .text_size(m.font_headline())
        .font_weight(FontWeight::MEDIUM)
        .line_height(m.spacing8())
        .child(message.to_owned())
}

fn detail(style: &Style, body: &str) -> Div {
    let Style { theme, metrics: m } = style;
    div()
        .debug_selector(|| "workspace-toast-body".into())
        .text_size(m.font_emphasis())
        .line_height(m.line_height_field())
        .text_color(theme.fg_muted)
        .child(body.to_owned())
}

fn passing(style: &Style, message: &str, body: Option<&str>) -> Div {
    let m = &style.metrics;
    v_flex()
        .min_w(px(0.0))
        .gap(m.spacing1())
        .child(title(style, &message.replace(['\r', '\n'], " ")).line_clamp(3))
        .when_some(body, |content, body| {
            content.child(detail(style, body).line_clamp(6))
        })
}

fn lasting_text(
    style: &Style,
    message: &str,
    body: Option<&str>,
    scrollbar_edge: Rc<Cell<Pixels>>,
) -> AnyElement {
    let m = &style.metrics;
    let region = v_flex()
        .flex_1()
        .min_w(px(0.0))
        .max_h(m.scaled(168.0))
        .gap(m.spacing1());
    Scroll::region(style, "workspace-toast-text".into(), region, None)
        .indicator_at(scrollbar_edge)
        .child(title(style, message).flex_shrink_0())
        .children(body.map(|body| detail(style, body).flex_shrink_0()))
        .into_element()
        .into_any_element()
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
