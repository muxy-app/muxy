use gpui::{ElementId, InteractiveElement, IntoElement, Role, SharedString};

use crate::{
    Align, BorderWidth, Direction, FontWeight, Identified, Justify, Length, Paint, Radius, Sides,
    Space, Stack, Style, TextStyle,
    components::{IconGlyph, h_flex},
    controls::{choice_surface, emphasis},
    icon::Icon,
    popover::surface_color,
};

pub fn heading(style: &Style, title: impl IntoElement, detail: impl IntoElement) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .gap(Space::S4)
        .child(
            Stack::block(style)
                .text_style(
                    TextStyle::HERO
                        .weight(FontWeight::SEMIBOLD)
                        .line_height(Length::scaled(30.0)),
                )
                .text_paint(Paint::Fg)
                .child(title),
        )
        .child(
            Stack::block(style)
                .text_style(TextStyle::HEADLINE.line_height(Length::scaled(20.0)))
                .text_paint(Paint::FgMuted)
                .child(detail),
        )
}

pub fn point(style: &Style, icon: Icon, title: SharedString, detail: SharedString) -> Stack {
    Stack::new(style)
        .align(Align::Start)
        .gap(Space::S5)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(Length::scaled(28.0))
                .radius(Radius::MD)
                .background(Paint::AccentSoft)
                .child(IconGlyph::new(icon, style.metrics.icon_lg(), accent(style))),
        )
        .child(
            Stack::new(style)
                .direction(Direction::Column)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S1)
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::EMPHASIS.weight(FontWeight::MEDIUM))
                        .text_paint(Paint::Fg)
                        .child(title),
                )
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::BODY.line_height(Length::scaled(16.0)))
                        .text_paint(Paint::FgMuted)
                        .child(detail),
                ),
        )
}

pub fn numbered(style: &Style, number: &'static str, title: SharedString) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .gap(Space::S4)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(Length::scaled(16.0))
                .radius(Radius::FULL)
                .background(Paint::AccentSoft)
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                .text_paint(accent(style))
                .child(number),
        )
        .child(
            Stack::block(style)
                .text_style(TextStyle::EMPHASIS.weight(FontWeight::MEDIUM))
                .text_paint(Paint::Fg)
                .child(title),
        )
}

pub fn step_marker(
    style: &Style,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    index: usize,
    current: usize,
) -> Stack<Identified> {
    let target = choice_surface(
        style,
        h_flex().id(id),
        Radius::SM,
        index == current,
        style.theme.hover,
        gpui::transparent_black(),
    );
    let marker = match index.cmp(&current) {
        std::cmp::Ordering::Less => Stack::block(style).child(IconGlyph::new(
            Icon::CheckCircle,
            style.metrics.icon_sm(),
            style.theme.fg_muted,
        )),
        std::cmp::Ordering::Equal => Stack::block(style)
            .size(Length::scaled(8.0))
            .radius(Radius::FULL)
            .background(accent(style)),
        std::cmp::Ordering::Greater => Stack::block(style)
            .size(Length::scaled(7.0))
            .radius(Radius::FULL)
            .border_width(Sides::ALL, BorderWidth::Hairline)
            .border_paint(Paint::FgMuted),
    };
    Stack::from_element(style, target)
        .role(Role::Button)
        .label(label)
        .justify(Justify::Center)
        .size(Length::ICON_MD)
        .child(marker)
}

fn accent(style: &Style) -> gpui::Hsla {
    let theme = &style.theme;
    emphasis(
        theme,
        theme.accent,
        surface_color(theme).blend(theme.accent_soft),
    )
}
