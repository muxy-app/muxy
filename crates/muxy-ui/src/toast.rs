use gpui::prelude::FluentBuilder;
use gpui::{
    Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, relative,
};

use crate::{
    Identified, LiveRegion, Stack, Style,
    components::{IconGlyph, h_flex, v_flex},
    icon::Icon,
    theme::{Elevation, Metrics, Theme},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToastKind {
    Success,
    Warning,
    Error,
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
        let card = toast(kind, message, body, &style.theme, style.metrics);
        Self(
            Stack::from_element(style, card)
                .id(id)
                .label(announcement(message, body))
                .live_region(match kind {
                    ToastKind::Success => LiveRegion::Polite,
                    ToastKind::Warning | ToastKind::Error => LiveRegion::Assertive,
                }),
        )
    }
}

impl IntoElement for Banner {
    type Element = Stack<Identified>;

    fn into_element(self) -> Self::Element {
        self.0
    }
}

fn toast(kind: ToastKind, message: &str, body: Option<&str>, theme: &Theme, m: Metrics) -> Div {
    match kind {
        ToastKind::Success => notice(message, body, theme, m),
        ToastKind::Warning => problem(Icon::Alert, theme.warning, message, body, theme, m),
        ToastKind::Error => problem(Icon::OctagonX, theme.danger, message, body, theme, m),
    }
}

fn card(theme: &Theme) -> Div {
    h_flex()
        .debug_selector(|| "workspace-toast".into())
        .occlude()
        .relative()
        .max_w_full()
        .bg(theme.bg)
        .border_1()
        .border_color(theme.border)
        .shadow(Elevation::Modal.shadow(theme.bg))
}

fn notice(message: &str, body: Option<&str>, theme: &Theme, m: Metrics) -> Div {
    card(theme)
        .when(body.is_some(), Styled::items_start)
        .gap(m.spacing3())
        .px(m.scaled(14.0))
        .py(m.spacing4())
        .rounded_full()
        .child(IconGlyph::new(
            Icon::CheckCircle,
            m.icon_sm(),
            theme.diff_add,
        ))
        .child(
            div()
                .min_w(px(0.0))
                .max_w(m.scaled(360.0))
                .child(
                    div()
                        .debug_selector(|| "workspace-toast-message".into())
                        .text_size(m.font_body())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.fg)
                        .truncate()
                        .line_clamp(1)
                        .child(message.replace(['\r', '\n'], " ")),
                )
                .when_some(body, |content, body| {
                    content.child(
                        div()
                            .debug_selector(|| "workspace-toast-body".into())
                            .mt(m.spacing1())
                            .text_size(m.font_footnote())
                            .text_color(theme.fg_muted)
                            .line_clamp(2)
                            .child(body.replace(['\r', '\n'], " ")),
                    )
                }),
        )
}

fn problem(
    icon: Icon,
    color: Hsla,
    message: &str,
    body: Option<&str>,
    theme: &Theme,
    m: Metrics,
) -> Div {
    let badge = m.control_medium();
    card(theme)
        .items_start()
        .gap(m.spacing5())
        .w(m.scaled(380.0))
        .pl(m.spacing6())
        .pr(m.spacing4())
        .py(m.spacing6())
        .rounded(m.radius_xl())
        .child(
            h_flex()
                .flex_none()
                .justify_center()
                .size(badge)
                .rounded(m.radius_md())
                .bg(color.opacity(0.14))
                .child(IconGlyph::new(icon, m.icon_md(), color)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.0))
                .min_h(badge)
                .justify_center()
                .gap(m.spacing2())
                .child(
                    div()
                        .debug_selector(|| "workspace-toast-message".into())
                        .text_size(m.font_emphasis())
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(relative(1.3))
                        .text_color(theme.fg)
                        .line_clamp(3)
                        .child(message.replace(['\r', '\n'], " ")),
                )
                .when_some(body, |content, body| {
                    content.child(
                        div()
                            .id("workspace-toast-body")
                            .debug_selector(|| "workspace-toast-body".into())
                            .max_h(m.scaled(120.0))
                            .overflow_y_scroll()
                            .text_size(m.font_footnote())
                            .line_height(relative(1.45))
                            .text_color(theme.fg_muted)
                            .child(body.to_owned()),
                    )
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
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
