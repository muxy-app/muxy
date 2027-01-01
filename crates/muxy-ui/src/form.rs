use crate::components::{IconGlyph, v_flex};
use crate::icon::Icon;
use crate::{BorderWidth, Direction, FontWeight, Length, Sides, Space};
use crate::{ClickInfo, Identified, LiveRegion, Paint, Stack, Style, TextStyle};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Div, FocusHandle, InteractiveElement, ParentElement, SharedString, Styled,
    Window, div, px, relative,
};

gpui::actions!(form, [NextControl, PreviousControl]);

pub const KEY_CONTEXT: &str = "Form";

const TEXT_WIDTH: f32 = 240.0;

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

    fn label(&self, label: &str) -> Stack {
        Stack::block(self.0)
            .text_style(
                TextStyle::EMPHASIS
                    .weight(FontWeight::MEDIUM)
                    .line_height(Length::scaled(13.2)),
            )
            .text_paint(Paint::Fg)
            .child(label.to_owned())
    }

    pub fn labeled(&self, label: &str, control: AnyElement) -> Stack {
        Stack::new(self.0)
            .direction(Direction::Column)
            .gap(Space::S3)
            .child(self.label(label))
            .child(control)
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
            .gap(Space::S3)
            .child(crate::controls::Switch::new(self.0, id, label, value).on_activate(on_click))
            .child(self.label(label))
    }

    fn help(&self, text: SharedString, paint: Paint, error: bool) -> Stack {
        let theme = &self.0.theme;
        let color = theme.readable(self.0.paint(paint));
        if !error {
            return Stack::block(self.0)
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(color)
                .child(text);
        }
        Stack::new(self.0)
            .gap(Space::S3)
            .text_style(TextStyle::EMPHASIS)
            .text_paint(color)
            .child(
                Stack::block(self.0)
                    .fixed()
                    .padding_on(Sides::TOP, Space::S1)
                    .child(IconGlyph::new(
                        Icon::Alert,
                        self.0.metrics.font_emphasis(),
                        color,
                    )),
            )
            .child(Stack::block(self.0).min_width(Length::ZERO).child(text))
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
        self.help(text.clone(), paint.into(), assertive)
            .id(id)
            .accessibility_id(selector.clone())
            .test_selector(|| selector)
            .label(text)
            .live_region(if assertive {
                LiveRegion::Assertive
            } else {
                LiveRegion::Polite
            })
    }

    pub fn frame(&self) -> Stack {
        Stack::block(self.0)
            .min_width(Length::ZERO)
            .border_width(Sides::BOTTOM, BorderWidth::Hairline)
            .border_paint(Paint::Border)
    }

    pub fn action_row(&self) -> Stack {
        self.frame()
            .flex_layout(Direction::Row)
            .align(crate::Align::Center)
            .wrap(true)
            .gap(Space::S3)
            .padding_on(Sides::VERTICAL, Space::S8)
    }

    pub fn framed_row(
        &self,
        label: &str,
        description: Option<&str>,
        control: AnyElement,
        stacked: bool,
    ) -> Stack {
        self.frame()
            .child(self.row(label, description, control, stacked))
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

    pub fn section_header(&self) -> Stack {
        self.frame()
            .padding_on(Sides::TOP, Space::S8)
            .padding_on(Sides::BOTTOM, Space::S6)
    }

    pub fn section_heading(&self, id: impl Into<gpui::ElementId>, title: &str) -> Stack {
        self.section_header().child(
            crate::controls::collection::heading(self.0)
                .child(crate::accessibility::label(id, title.to_owned())),
        )
    }

    pub fn note(&self, text: &str, error: bool) -> Stack {
        self.help(
            text.to_owned().into(),
            if error { Paint::Danger } else { Paint::FgMuted },
            error,
        )
        .padding_on(Sides::VERTICAL, Space::S7)
    }
}

fn row(
    style: &Style,
    label: &str,
    description: Option<&str>,
    control: AnyElement,
    stacked: bool,
) -> Div {
    let Style { theme, metrics } = style;
    let text = v_flex()
        .min_w(px(0.0))
        .gap(metrics.spacing2())
        .child(
            div()
                .text_size(metrics.font_headline())
                .font_weight(FontWeight::MEDIUM)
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
        .map(|row| {
            let control = div().min_w(px(0.0)).child(control);
            if stacked {
                row.flex_col()
                    .gap(metrics.spacing6())
                    .child(text.flex_1())
                    .child(control.flex_none())
            } else {
                row.flex_wrap()
                    .items_center()
                    .gap_x(metrics.spacing9())
                    .gap_y(metrics.spacing6())
                    .child(text.flex_grow(1.0).when(description.is_some(), |text| {
                        text.flex_basis(metrics.scaled(TEXT_WIDTH))
                    }))
                    .child(control)
            }
        })
}

fn list_row(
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
