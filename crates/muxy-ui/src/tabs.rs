use crate::components::{IconGlyph, h_flex};
use crate::controls::{ControlSize, DISABLED, state_surface};
use crate::fills::Fills;
use crate::icon::Icon;
use crate::theme::{Elevation, Theme};
use crate::{
    Align, BorderWidth, Cursor, Identified, Justify, Length, Paint, Radius, Sides, Space, Stack,
    Style, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Role,
    SharedString, StatefulInteractiveElement, Styled,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TabDrag {
    #[default]
    Idle,
    Other,
    Lifted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TabState {
    pub current: bool,
    pub inactive_group: bool,
    pub open: bool,
    pub drag: TabDrag,
    pub tint: Option<Hsla>,
}

impl TabState {
    #[must_use]
    pub fn emphasized(self) -> bool {
        self.open || self.current && !self.inactive_group
    }
}

fn tinted_tab(theme: &Theme, tint: Hsla, current: bool) -> Hsla {
    theme
        .bg
        .blend(tint.opacity(if current { 0.18 } else { 0.04 }))
}

pub fn tab(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    width: f32,
    state: TabState,
) -> Stack<Identified> {
    let theme = &style.theme;
    let fills = Fills::new(theme);
    let id = id.into();
    let (fill, hover) = match state.tint {
        Some(tint) => {
            let fill = tinted_tab(theme, tint, state.current);
            let fill = if state.open {
                fill.blend(fills.hover)
            } else {
                fill
            };
            (Some(fill), fills.hover)
        }
        None if state.current => (Some(fills.current_tab), gpui::transparent_black()),
        None if state.open => (Some(fills.hovered_tab), gpui::transparent_black()),
        None => (None, fills.hovered_tab),
    };
    let face = h_flex().id(id.clone());
    let face = if state.drag == TabDrag::Idle {
        state_surface(
            style,
            face.group(id),
            Radius::px(0.0),
            fill,
            hover,
            if state.current {
                gpui::transparent_black()
            } else {
                fills.pressed
            },
        )
    } else {
        face.when_some(fill, Styled::bg).cursor_pointer()
    };
    Stack::from_element(style, face)
        .role(Role::Tab)
        .label(name)
        .selected(state.current)
        .relative()
        .shrink(0.0)
        .width(Length::px(width))
        .height(Length::FULL)
        .clip(true)
        .border_width(Sides::RIGHT, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .text_style(TextStyle::BODY)
        .text_paint(if state.emphasized() {
            Paint::Fg
        } else {
            Paint::FgMuted
        })
        .when(state.drag == TabDrag::Lifted, |tab| tab.opacity(0.4))
}

pub fn tab_label(
    style: &Style,
    tab: impl Into<SharedString>,
    glyph: impl IntoElement,
    title: Option<SharedString>,
    current: bool,
    closes: bool,
) -> Stack {
    let titled = title.is_some();
    Stack::new(style)
        .align(Align::Center)
        .flexible()
        .min_width(Length::ZERO)
        .gap(Space::S3)
        .height(Length::FULL)
        .map(|label| {
            if titled {
                label
                    .padding_on(Sides::LEFT, Space::S6)
                    .padding_on(Sides::RIGHT, Space::scaled(28.0))
            } else {
                label.justify(Justify::Center)
            }
        })
        .child(
            Stack::new(style)
                .fixed()
                .when(!titled && closes, |icon| {
                    icon.group_hover(tab, |icon| icon.opacity(0.0))
                })
                .child(glyph),
        )
        .children(title.map(|title| {
            Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .text_style(TextStyle::default().weight(if current {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                }))
                .truncate()
                .child(title)
        }))
}

pub fn tab_glyph(
    style: &Style,
    tab: impl Into<SharedString>,
    emphasized: bool,
    icon: impl Fn(Hsla) -> gpui::AnyElement,
) -> gpui::AnyElement {
    let theme = &style.theme;
    if emphasized {
        return icon(theme.fg);
    }
    let tab = tab.into();
    Stack::new(style)
        .relative()
        .fixed()
        .child(
            Stack::new(style)
                .group_hover(tab.clone(), |icon| icon.opacity(0.0))
                .child(icon(theme.fg_muted)),
        )
        .child(
            Stack::new(style)
                .absolute()
                .inset(Sides::ALL, Length::ZERO)
                .opacity(0.0)
                .group_hover(tab, |icon| icon.opacity(1.0))
                .child(icon(theme.fg)),
        )
        .into_any_element()
}

pub fn close_button(
    style: &Style,
    id: impl Into<SharedString>,
    tab: impl Into<SharedString>,
    titled: bool,
    shown: bool,
) -> Stack<Identified> {
    let Style { theme, metrics } = style;
    let fills = Fills::new(theme);
    let id = id.into();
    let size = ControlSize::ExtraSmall;
    let tile = h_flex()
        .id("tile")
        .flex_none()
        .justify_center()
        .size(style.length(size.height()))
        .rounded(style.radius(size.radius()))
        .group_hover(id.clone(), |tile| tile.bg(fills.hover))
        .group_active(id.clone(), |tile| tile.bg(fills.pressed))
        .child(
            IconGlyph::new(Icon::X, metrics.icon_xs(), theme.fg_muted)
                .hover_in_group(id.clone(), theme.fg),
        );
    Stack::new(style)
        .id(id.clone())
        .group(id)
        .absolute()
        .top(Length::ZERO)
        .align(Align::Center)
        .justify(Justify::Center)
        .height(Length::FULL)
        .map(|close| {
            if titled {
                close.width(size.height()).right(Space::scaled(7.0))
            } else {
                close
                    .width(Length::scaled(14.0))
                    .left(Length::relative(0.5))
                    .margin(Sides::LEFT, -Space::scaled(7.0))
            }
        })
        .opacity(if shown { 1.0 } else { 0.0 })
        .group_hover(tab, |close| close.opacity(1.0))
        .cursor(Cursor::PointingHand)
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(tile)
}

pub fn drag_preview(
    style: &Style,
    label: impl Into<SharedString>,
    glyph: impl IntoElement,
    tint: Option<Hsla>,
    max_width: f32,
) -> Stack {
    let theme = &style.theme;
    Stack::new(style)
        .align(Align::Center)
        .gap(Space::S3)
        .max_width(Length::px(max_width))
        .height(style.metrics.control_large())
        .padding_on(Sides::HORIZONTAL, Space::S5)
        .radius(Radius::LG)
        .background(tint.map_or_else(
            || Fills::new(theme).current_tab,
            |tint| tinted_tab(theme, tint, true),
        ))
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::BorderSolid)
        .shadow(Elevation::Elevated)
        .text_paint(Paint::Fg)
        .text_style(TextStyle::BODY.weight(FontWeight::MEDIUM))
        .child(Stack::new(style).align(Align::Center).fixed().child(glyph))
        .child(
            Stack::block(style)
                .min_width(Length::ZERO)
                .truncate()
                .child(label.into()),
        )
}

pub fn title(style: &Style, title: impl Into<SharedString>) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .truncate()
        .text_style(TextStyle::BODY.weight(FontWeight::SEMIBOLD))
        .child(title.into())
}

pub fn title_mark(style: &Style, color: Hsla) -> Stack {
    Stack::block(style)
        .size(Length::scaled(8.0))
        .fixed()
        .radius(Radius::FULL)
        .background(color)
}

pub fn title_button(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    icon: Icon,
    size: Length,
    enabled: bool,
) -> Stack<Identified> {
    let theme = &style.theme;
    let fills = Fills::new(theme);
    let glyph = IconGlyph::new(icon, style.length(size), theme.fg_muted);
    let element = h_flex().id(id).group(id);
    let (element, glyph) = if enabled {
        (
            state_surface(style, element, Radius::SM, None, fills.hover, fills.pressed),
            glyph.hover_in_group(id, theme.fg),
        )
    } else {
        (element.opacity(DISABLED), glyph)
    };
    Stack::from_element(style, element)
        .role(Role::Button)
        .accessibility_id(id)
        .label(name)
        .disabled(!enabled)
        .test_selector(|| id.into())
        .fixed()
        .justify(Justify::Center)
        .size(Length::scaled(22.0))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(glyph)
}

pub fn caption_button(
    style: &Style,
    id: &'static str,
    icon: Icon,
    size: Pixels,
    alert: Option<Hsla>,
) -> Stack<Identified> {
    let theme = &style.theme;
    let fills = Fills::new(theme);
    let ([hover, pressed], lifted) = match alert {
        Some(alert) => ([alert; 2], gpui::white()),
        None => ([fills.hover, fills.pressed], theme.fg),
    };
    Stack::new(style)
        .id(id)
        .group(id)
        .test_selector(|| id.into())
        .align(Align::Center)
        .justify(Justify::Center)
        .fixed()
        .hover(|button| button.background(hover))
        .active(|button| button.background(pressed))
        .child(IconGlyph::new(icon, size, theme.fg_muted).hover_in_group(id, lifted))
}
