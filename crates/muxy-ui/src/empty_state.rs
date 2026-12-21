use crate::components::IconGlyph;
use crate::controls::{Button, ButtonKind, ControlSize};
use crate::icon::Icon;
use crate::{
    Align, BorderWidth, ClickInfo, Direction, FontWeight, Identified, Justify, Length, Paint,
    Radius, Sides, Space, Stack, Style, TextAlign, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, App, ElementId, IntoElement, Window};

pub fn message(
    style: &Style,
    icon: Icon,
    title: impl IntoElement,
    detail: impl IntoElement,
    actions: Vec<AnyElement>,
) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .align(Align::Center)
        .gap(Space::S4)
        .max_width(Length::FULL)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .justify(Justify::Center)
                .fixed()
                .size(ControlSize::Large.height())
                .margin(Sides::BOTTOM, Space::S2)
                .radius(Radius::LG)
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .background(Paint::Surface)
                .child(IconGlyph::new(
                    icon,
                    style.metrics.icon_lg(),
                    style.theme.fg_muted,
                )),
        )
        .child(
            Stack::block(style)
                .max_width(Length::FULL)
                .text_style(
                    TextStyle::TITLE_LARGE
                        .weight(FontWeight::SEMIBOLD)
                        .align(TextAlign::Center),
                )
                .text_paint(Paint::Fg)
                .child(title),
        )
        .child(
            Stack::block(style)
                .max_width(Length::scaled(360.0))
                .text_style(
                    TextStyle::HEADLINE
                        .align(TextAlign::Center)
                        .line_height(Length::scaled(20.0)),
                )
                .text_paint(Paint::FgMuted)
                .child(detail),
        )
        .when(!actions.is_empty(), |view| {
            view.child(
                Stack::new(style)
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .margin(Sides::TOP, Space::S4)
                    .gap(Space::S4)
                    .max_width(Length::FULL)
                    .wrap(true)
                    .children(actions),
            )
        })
}

pub fn action(
    style: &Style,
    id: impl Into<ElementId>,
    label: &str,
    kind: ButtonKind,
    shortcut: Option<String>,
    on_activate: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    Button::new(style, id, label)
        .kind(kind)
        .preserve_focus()
        .on_activate(on_activate)
        .tab_stop(false)
        .when_some(shortcut, |button, hint| {
            button.child(
                Stack::block(style)
                    .fixed()
                    .text_style(TextStyle::FOOTNOTE)
                    .opacity(0.8)
                    .child(hint),
            )
        })
}
