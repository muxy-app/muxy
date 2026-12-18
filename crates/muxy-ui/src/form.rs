use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Div, FocusHandle, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use muxy_core::shortcuts::ShortcutId;

use crate::controls::Style;

gpui::actions!(form, [NextControl, PreviousControl]);

pub fn register_shortcuts(registry: &mut crate::shortcuts::Registry<'_>) {
    registry.register(ShortcutId::FormNextControl, &NextControl);
    registry.register(ShortcutId::FormPreviousControl, &PreviousControl);
}

pub fn advance_focus(fields: &[FocusHandle], backwards: bool, window: &mut Window, cx: &mut App) {
    let count = fields.len();
    let next = match fields.iter().position(|field| field.is_focused(window)) {
        Some(index) if backwards => (index + count - 1) % count,
        Some(index) => (index + 1) % count,
        None if backwards => count.wrapping_sub(1),
        None => 0,
    };
    if let Some(field) = fields.get(next) {
        field.focus(window, cx);
    }
}

pub fn advance_focus_within(
    container: &FocusHandle,
    backwards: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let advance = |window: &mut Window, cx: &mut App| {
        if backwards {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
    };
    advance(window, cx);
    let first = window.focused(cx);
    while !container.contains_focused(window, cx) {
        advance(window, cx);
        if window.focused(cx) == first {
            container.focus(window, cx);
            break;
        }
    }
}

pub fn labeled(style: Style, label: &str, control: AnyElement) -> Div {
    let Style { theme, metrics } = style;
    div()
        .debug_selector(|| format!("git-field-{label}"))
        .flex()
        .flex_col()
        .gap(metrics.spacing3())
        .child(
            div()
                .text_size(metrics.font_footnote())
                .text_color(theme.fg_muted)
                .child(label.to_owned()),
        )
        .child(control)
}

pub fn message(
    style: Style,
    id: &'static str,
    text: impl Into<SharedString>,
    color: Hsla,
    assertive: bool,
) -> AnyElement {
    let text = text.into();
    crate::accessibility::announced(
        div()
            .id(id)
            .accessibility_id(id)
            .debug_selector(|| id.into())
            .text_size(style.metrics.font_footnote())
            .text_color(color),
        text.clone(),
        assertive,
    )
    .child(text)
    .into_any_element()
}

pub fn labeled_toggle(
    style: Style,
    id: &str,
    label: &str,
    value: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(style.metrics.spacing3())
        .child(crate::controls::toggle(style, id, label, value, on_click))
        .child(
            div()
                .text_size(style.metrics.font_footnote())
                .child(label.to_owned()),
        )
}

pub fn row(
    style: Style,
    label: &str,
    description: Option<&str>,
    control: AnyElement,
    stacked: bool,
) -> Div {
    let Style { theme, metrics } = style;
    let text = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(metrics.scaled(5.0))
        .child(
            div()
                .text_size(metrics.font_headline())
                .text_color(theme.fg)
                .child(label.to_owned()),
        )
        .when_some(description, |text, description| {
            text.child(
                div()
                    .text_size(metrics.font_emphasis())
                    .line_height(relative(1.55))
                    .text_color(theme.fg_muted)
                    .child(description.to_owned()),
            )
        });
    div()
        .flex()
        .min_w(px(0.0))
        .py(metrics.scaled(22.0))
        .gap(metrics.spacing9())
        .map(|row| {
            if stacked {
                row.flex_col().gap(metrics.spacing6())
            } else {
                row.items_center()
            }
        })
        .child(text)
        .child(div().flex_none().min_w(px(0.0)).child(control))
}

pub fn list_row(
    style: Style,
    label: &str,
    description: Option<&str>,
    action: AnyElement,
    items: Option<AnyElement>,
    compact: bool,
) -> Div {
    let metrics = style.metrics;
    let has_items = items.is_some();
    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .child(
            row(style, label, description, action, compact)
                .when(has_items, |header| header.pb(metrics.spacing6())),
        )
        .when_some(items, |list, items| {
            list.child(div().min_w(px(0.0)).pb(metrics.scaled(22.0)).child(items))
        })
}

pub fn section_heading(style: Style, id: impl Into<gpui::ElementId>, title: &str) -> Div {
    let Style { theme, metrics } = style;
    div()
        .pt(metrics.spacing8())
        .pb(metrics.spacing6())
        .border_b_1()
        .border_color(theme.border)
        .font_family(".SystemUIFontMonospaced")
        .text_size(metrics.font_body())
        .text_color(theme.fg_muted)
        .child(crate::accessibility::label(id, title.to_owned()))
}

pub fn note(style: Style, text: &str, error: bool) -> Div {
    let Style { theme, metrics } = style;
    div()
        .py(metrics.spacing7())
        .text_size(metrics.font_footnote())
        .text_color(if error { theme.danger } else { theme.fg_muted })
        .child(text.to_owned())
}
