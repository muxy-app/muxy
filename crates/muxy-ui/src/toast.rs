use gpui::prelude::FluentBuilder;
use gpui::{
    Div, FontWeight, Hsla, InteractiveElement, ParentElement, Stateful, StatefulInteractiveElement,
    Styled, div, px, relative,
};

use crate::{
    accessibility::Announcement,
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

pub fn announced(
    element: Stateful<Div>,
    kind: ToastKind,
    message: &str,
    body: Option<&str>,
) -> Announcement {
    let text = match body {
        Some(body) => format!("{message}\n{body}"),
        None => message.to_owned(),
    };
    crate::accessibility::announced(element, text, kind != ToastKind::Success)
}

pub fn toast(kind: ToastKind, message: &str, body: Option<&str>, theme: &Theme, m: Metrics) -> Div {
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

    fn node_of(kind: ToastKind, body: Option<&str>) -> Node {
        let mut node = Node::new(Role::Unknown);
        announced(div().id("toast"), kind, "Saved", body).write_a11y_info(&mut node);
        node
    }

    #[test]
    fn problems_interrupt_and_read_their_body() {
        for kind in [ToastKind::Warning, ToastKind::Error] {
            let node = node_of(kind, Some("Disk full"));
            assert_eq!(node.live(), Some(Live::Assertive));
            assert_eq!(node.label(), Some("Saved\nDisk full"));
        }
    }

    #[test]
    fn a_success_waits_its_turn() {
        let node = node_of(ToastKind::Success, None);
        assert_eq!(node.live(), Some(Live::Polite));
        assert_eq!(node.label(), Some("Saved"));
    }
}
