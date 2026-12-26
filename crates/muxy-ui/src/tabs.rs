use std::sync::Arc;

use crate::components::{IconGlyph, SymbolGlyph, h_flex};
use crate::controls::{ControlSize, DISABLED, choice_surface, state_surface};
use crate::fills::Fills;
use crate::icon::Icon;
use crate::theme::{Elevation, Theme};
use crate::{
    Align, BorderWidth, Cursor, Drawing, Gradient, Identified, Image, Justify, Length, Paint,
    Radius, ScrollState, Sides, Space, Stack, Style, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Role,
    SharedString, StatefulInteractiveElement, Styled, point, px,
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
    pub fn foreground(self) -> Paint {
        if self.current && !self.inactive_group {
            Paint::Fg
        } else {
            Paint::FgMuted
        }
    }
}

fn current_fill(theme: &Theme, fills: &Fills, tint: Option<Hsla>) -> Hsla {
    tint.map_or(fills.current_tab, |tint| theme.bg.blend(tint.opacity(0.18)))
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
    let current = current_fill(theme, &fills, state.tint);
    let rest = state.tint.map(|tint| theme.bg.blend(tint.opacity(0.04)));
    let hover = rest.map_or(fills.hovered_tab, |fill| fill.blend(fills.hovered_tab));
    let face = h_flex()
        .id(id.clone())
        .when_some(rest, Styled::bg)
        .when(state.open, |face| face.bg(hover));
    let face = if state.drag == TabDrag::Idle {
        choice_surface(
            style,
            face.group(id),
            Radius::px(0.0),
            state.current,
            hover,
            current,
        )
    } else {
        face.when(state.current, |face| face.bg(current))
            .cursor_pointer()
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
        .text_paint(state.foreground())
        .when(state.drag == TabDrag::Lifted, |tab| tab.opacity(0.4))
}

#[derive(Clone, Debug)]
pub enum PaneIcon {
    Tinted(SharedString, Hsla),
    Logo(SharedString),
    Symbol {
        name: SharedString,
        fallback: SharedString,
        color: Hsla,
    },
    Page {
        whole: Arc<gpui::Image>,
        cut: Option<Arc<gpui::Image>>,
    },
    Website {
        whole: Arc<gpui::RenderImage>,
        cut: Option<Arc<gpui::RenderImage>>,
    },
}

impl PaneIcon {
    pub fn tinted(icon: Icon, color: Hsla) -> Self {
        Self::Tinted(icon.path(), color)
    }

    pub fn whole(self, style: &Style, size: Pixels) -> Stack {
        self.drawn(style, size, false)
    }

    fn drawn(self, style: &Style, size: Pixels, cut: bool) -> Stack {
        let path = |path: SharedString| {
            if cut {
                crate::icon::cut::path(&path)
            } else {
                path
            }
        };
        let image = match self {
            Self::Tinted(icon, color) => Image::svg(style, path(icon), color),
            Self::Logo(logo) => Image::asset(style, path(logo)),
            Self::Page { whole, cut: open } => {
                Image::encoded(style, open.filter(|_| cut).unwrap_or(whole))
            }
            Self::Website { whole, cut: open } => {
                Image::bitmap(style, open.filter(|_| cut).unwrap_or(whole))
            }
            Self::Symbol {
                name,
                fallback,
                color,
            } => {
                return Stack::new(style)
                    .fixed()
                    .child(SymbolGlyph::new(name, size, color).or(fallback).cut(cut));
            }
        };
        image.size(size).into_element().fixed()
    }
}

#[derive(Clone, Debug)]
pub enum Behind {
    Pane(PaneIcon),
    Count(usize, Hsla),
}

pub const STACK_FRONT: f32 = 13.0;

pub fn pane_stack(style: &Style, front: impl IntoElement, behind: Behind) -> Stack {
    let slot = Stack::block(style)
        .relative()
        .fixed()
        .size(Length::CONTROL_SMALL);
    let slot = match behind {
        Behind::Pane(icon) => slot.child(
            icon.drawn(style, style.metrics.icon_xs(), true)
                .absolute()
                .left(Length::scaled(3.0))
                .top(Length::scaled(3.0))
                .opacity(0.75),
        ),
        Behind::Count(count, color) => slot.child(
            Stack::new(style)
                .absolute()
                .left(Length::scaled(2.0))
                .top(Length::scaled(1.0))
                .width(Length::scaled(8.0))
                .height(Length::scaled(9.0))
                .align(Align::Center)
                .text_style(TextStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                .text_paint(color)
                .opacity(0.75)
                .child(SharedString::from(count.to_string())),
        ),
    };
    slot.child(
        Stack::new(style)
            .absolute()
            .right(Length::ZERO)
            .bottom(Length::ZERO)
            .size(Length::scaled(STACK_FRONT))
            .child(front),
    )
}

pub fn tab_label(
    style: &Style,
    tab: impl Into<SharedString>,
    glyph: impl IntoElement,
    title: Option<SharedString>,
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
                .truncate()
                .child(title)
        }))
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

#[must_use]
pub fn scroll_fade_width(style: &Style) -> Pixels {
    style.metrics.scaled(24.0)
}

pub fn scroll_fades(style: &Style, state: &ScrollState) -> Stack {
    let state = state.clone();
    let shade = style.theme.bg;
    let clear = shade.opacity(0.0);
    let width = scroll_fade_width(style);
    Drawing::new(style, move |bounds, drawing| {
        let width = width.min(bounds.size.width);
        let offset = state.offset().x;
        let hidden_after = state.max_offset().x + offset;
        let mut fade = |left: Pixels, from: Hsla, to: Hsla| {
            drawing.gradient_polygon(
                &[
                    point(left, bounds.top()),
                    point(left + width, bounds.top()),
                    point(left + width, bounds.bottom()),
                    point(left, bounds.bottom()),
                ],
                Gradient {
                    angle: 90.0,
                    from: Paint::Color(from),
                    to: Paint::Color(to),
                    opacity: 1.0,
                },
            );
        };
        if offset < px(-0.5) {
            fade(bounds.left(), shade, clear);
        }
        if hidden_after > px(0.5) {
            fade(bounds.right() - width, clear, shade);
        }
    })
    .fill()
    .into_element()
    .absolute()
    .inset(Sides::ALL, Length::ZERO)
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
        .background(current_fill(theme, &Fills::new(theme), tint))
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
    let glyph = IconGlyph::new(icon, style.length(size), theme.fg_muted);
    let glyph = if enabled {
        glyph.hover_in_group(id, theme.fg)
    } else {
        glyph
    };
    title_surface(style, id, enabled).label(name).child(glyph)
}

fn title_surface(style: &Style, id: &'static str, enabled: bool) -> Stack<Identified> {
    let fills = Fills::new(&style.theme);
    let element = h_flex().id(id).group(id);
    let element = if enabled {
        state_surface(style, element, Radius::SM, None, fills.hover, fills.pressed)
    } else {
        element.opacity(DISABLED)
    };
    Stack::from_element(style, element)
        .role(Role::Button)
        .accessibility_id(id)
        .disabled(!enabled)
        .test_selector(|| id.into())
        .fixed()
        .justify(Justify::Center)
        .size(Length::scaled(22.0))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

pub fn title_menu_button(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    icon: Icon,
    open: bool,
) -> Stack<Identified> {
    let glyph = |style: &Style| {
        let size = style.length(Length::ICON_MD);
        let color = if open {
            style.theme.fg
        } else {
            style.theme.fg_muted
        };
        IconGlyph::new(icon, size, color).hover_in_group(id, style.theme.fg)
    };
    let button = title_surface(style, id, true).child(glyph(style));
    let button = if open {
        button.background(Fills::new(&style.theme).hover)
    } else {
        button
    };
    button.label(name).expanded(open)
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
