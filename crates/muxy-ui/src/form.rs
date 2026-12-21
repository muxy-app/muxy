use crate::components::{h_flex, v_flex};
use crate::{ClickInfo, Identified, LiveRegion, Paint, Stack, Style, TextStyle};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Div, FocusHandle, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px, relative,
};

gpui::actions!(form, [NextControl, PreviousControl]);

pub const KEY_CONTEXT: &str = "Form";

#[doc(hidden)]
pub trait FocusTraversal: Sized {
    #[must_use]
    fn contain_focus(self, container: &FocusHandle) -> Self;
}

#[doc(hidden)]
impl FocusTraversal for gpui::Stateful<Div> {
    fn contain_focus(self, container: &FocusHandle) -> Self {
        traversal(self.track_focus(container), container)
    }
}

pub(crate) fn traversal<E: InteractiveElement>(element: E, container: &FocusHandle) -> E {
    let next = container.clone();
    let previous = container.clone();
    element
        .on_action(move |_: &NextControl, window, cx| {
            advance_focus_within(&next, false, window, cx);
        })
        .on_action(move |_: &PreviousControl, window, cx| {
            advance_focus_within(&previous, true, window, cx);
        })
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

#[derive(Debug)]
pub struct Form<'a>(&'a Style);

impl<'a> Form<'a> {
    pub fn new(style: &'a Style) -> Self {
        Self(style)
    }

    pub fn labeled(&self, label: &str, control: AnyElement) -> Stack {
        Stack::from_element(self.0, labeled(self.0, label, control))
    }

    pub fn labeled_toggle(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &str,
        value: bool,
        on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack {
        Stack::new(self.0)
            .align(crate::Align::Center)
            .gap(crate::Space::S3)
            .child(crate::controls::Switch::new(self.0, id, label, value).on_activate(on_click))
            .child(
                Stack::block(self.0)
                    .text_style(TextStyle::FOOTNOTE)
                    .child(label.to_owned()),
            )
    }

    pub fn message(
        &self,
        id: impl Into<gpui::ElementId>,
        text: impl Into<SharedString>,
        paint: impl Into<Paint>,
        assertive: bool,
    ) -> Stack<Identified> {
        let text = text.into();
        let id = id.into();
        let selector = id.to_string();
        Stack::block(self.0)
            .id(id)
            .accessibility_id(selector.clone())
            .test_selector(|| selector)
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(paint)
            .label(text.clone())
            .live_region(if assertive {
                LiveRegion::Assertive
            } else {
                LiveRegion::Polite
            })
            .child(text)
    }

    pub fn row(
        &self,
        label: &str,
        description: Option<&str>,
        control: AnyElement,
        stacked: bool,
    ) -> Stack {
        Stack::from_element(self.0, row(self.0, label, description, control, stacked))
    }

    pub fn list_row(
        &self,
        label: &str,
        description: Option<&str>,
        action: AnyElement,
        items: Option<AnyElement>,
        compact: bool,
    ) -> Stack {
        Stack::from_element(
            self.0,
            list_row(self.0, label, description, action, items, compact),
        )
    }

    pub fn section_heading(&self, id: impl Into<gpui::ElementId>, title: &str) -> Stack {
        Stack::from_element(self.0, section_heading(self.0, id, title))
    }

    pub fn note(&self, text: &str, error: bool) -> Stack {
        Stack::from_element(self.0, note(self.0, text, error))
    }
}

pub fn labeled(style: &Style, label: &str, control: AnyElement) -> Div {
    let Style { theme, metrics } = style;
    v_flex()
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
    style: &Style,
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
    style: &Style,
    id: &str,
    label: &str,
    value: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .gap(style.metrics.spacing3())
        .child(crate::controls::toggle(style, id, label, value, on_click))
        .child(
            div()
                .text_size(style.metrics.font_footnote())
                .child(label.to_owned()),
        )
}

pub fn row(
    style: &Style,
    label: &str,
    description: Option<&str>,
    control: AnyElement,
    stacked: bool,
) -> Div {
    let Style { theme, metrics } = style;
    let text = v_flex()
        .flex_1()
        .min_w(px(0.0))
        .gap(metrics.spacing2())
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
        .py(metrics.spacing8())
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
    style: &Style,
    label: &str,
    description: Option<&str>,
    action: AnyElement,
    items: Option<AnyElement>,
    compact: bool,
) -> Div {
    let metrics = style.metrics;
    let has_items = items.is_some();
    v_flex()
        .min_w(px(0.0))
        .child(
            row(style, label, description, action, compact)
                .when(has_items, |header| header.pb(metrics.spacing6())),
        )
        .when_some(items, |list, items| {
            list.child(div().min_w(px(0.0)).pb(metrics.spacing8()).child(items))
        })
}

pub fn section_heading(style: &Style, id: impl Into<gpui::ElementId>, title: &str) -> Div {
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

pub fn note(style: &Style, text: &str, error: bool) -> Div {
    let Style { theme, metrics } = style;
    div()
        .py(metrics.spacing7())
        .text_size(metrics.font_footnote())
        .text_color(if error { theme.danger } else { theme.fg_muted })
        .child(text.to_owned())
}
