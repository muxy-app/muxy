use super::appearance::{button_fill, emphasis, tint};
use super::{ControlSize, DISABLED, FOCUS_ROOM, card, focus_ring, pressed, toggled};
use crate::components::{IconGlyph, h_flex};
use crate::form::Form;
use crate::icon::Icon;
use crate::{
    Align, BorderWidth, Cursor, Direction, Identified, Justify, Length, Paint, Radius, Sides,
    Space, Stack, Style, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    FontWeight, InteractiveElement, IntoElement, Role, SharedString, StatefulInteractiveElement,
    Styled,
};

pub fn title(style: &Style) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .text_style(TextStyle::BODY.weight(FontWeight::MEDIUM))
        .text_paint(Paint::Fg)
}

pub fn description(style: &Style) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(Paint::FgMuted)
}

pub fn labels(style: &Style) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .min_width(Length::ZERO)
        .gap(Space::S1)
}

pub fn actions(style: &Style) -> Stack {
    Stack::new(style).align(Align::Center).gap(Space::S3)
}

pub fn heading(style: &Style) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .text_style(
            TextStyle::HEADLINE
                .weight(FontWeight::SEMIBOLD)
                .line_height(Length::scaled(15.6)),
        )
        .text_paint(Paint::Fg)
}

pub fn page_title(style: &Style) -> Stack {
    Stack::block(style)
        .text_style(TextStyle::DISPLAY.weight(FontWeight::SEMIBOLD))
        .text_paint(Paint::Fg)
}

pub fn section(style: &Style, label: impl IntoElement, end: impl IntoElement) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .fixed()
        .width(Length::FULL)
        .gap(Space::S8)
        .child(
            Form::new(style)
                .section_header()
                .flex_layout(Direction::Row)
                .align(Align::Center)
                .wrap(true)
                .justify(Justify::SpaceBetween)
                .gap(Space::S6)
                .child(heading(style).child(label))
                .child(end),
        )
}

pub fn row(style: &Style) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .min_width(Length::ZERO)
        .gap(Space::S6)
}

fn selection_fill(style: &Style) -> gpui::Hsla {
    style.theme.selected_fill()
}

fn list_row(style: &Style) -> Stack {
    Form::new(style).action_row().wrap(false).gap(Space::S6)
}

pub fn selectable_row(style: &Style, selected: bool) -> Stack {
    list_row(style)
        .align(Align::Start)
        .gap(Space::S5)
        .when(selected, |row| row.background(selection_fill(style)))
        .when(!selected, |row| {
            row.hover(|row| row.background(style.theme.bg.blend(style.theme.hover)))
        })
}

pub fn selection_bar(style: &Style, selected: bool, checkbox: impl IntoElement) -> Stack {
    Form::new(style)
        .action_row()
        .when(selected, |bar| bar.background(selection_fill(style)))
        .child(
            Stack::new(style)
                .fixed()
                .height(ControlSize::Medium.height())
                .align(Align::Center)
                .child(checkbox),
        )
}

pub fn row_frame(style: &Style, id: &str) -> Stack<Identified> {
    let theme = &style.theme;
    let hover = theme.bg.blend(theme.hover);
    let active = theme.bg.blend(pressed(theme));
    Form::new(style)
        .frame()
        .id(SharedString::from(format!("{id}-frame")))
        .hover(|frame| frame.background(hover))
        .active(|frame| frame.background(active))
}

#[derive(Clone, Copy, Debug)]
pub enum Entry {
    Card,
    Row,
}

impl Entry {
    pub fn button(self, style: &Style, id: impl Into<SharedString>) -> Stack<Identified> {
        let id = id.into();
        let theme = &style.theme;
        let item = match self {
            Self::Card => {
                let fill = theme.bg;
                let hover = fill.blend(theme.hover);
                let active = fill.blend(pressed(theme));
                card(style)
                    .flex_layout(Direction::Column)
                    .id(id.clone())
                    .hover(|card| {
                        card.border_paint(theme.border.blend(theme.fg_alpha(0.2)))
                            .background(hover)
                    })
                    .focus_visible(|card| {
                        card.border_paint(theme.focus())
                            .ring(focus_ring(style, false))
                    })
                    .active(|card| card.background(active))
            }
            Self::Row => row(style)
                .padding_on(Sides::VERTICAL, Space::S8)
                .margin(Sides::HORIZONTAL, -FOCUS_ROOM)
                .padding_on(Sides::HORIZONTAL, FOCUS_ROOM)
                .radius(Radius::MD)
                .id(id.clone())
                .focus_visible(|row| row.ring(focus_ring(style, true))),
        };
        item.role(Role::Button)
            .accessibility_id(id.clone())
            .test_selector(move || id.to_string())
            .cursor(Cursor::PointingHand)
    }
}

pub fn artwork_well(surface: Stack) -> Stack {
    surface.background(Paint::Sunken)
}

pub fn artwork_button(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    icon: Icon,
) -> Stack<Identified> {
    let theme = &style.theme;
    let fill = theme.raised();
    let active = fill.blend(pressed(theme));
    Stack::new(style)
        .align(Align::Center)
        .justify(Justify::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .test_selector(move || id.into())
        .label(name)
        .size(ControlSize::Medium.height())
        .radius(Radius::FULL)
        .background(fill)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .cursor(Cursor::PointingHand)
        .hover(|button| button.background(fill.blend(theme.hover)))
        .active(|button| button.background(active))
        .focused(|button| button.border_paint(emphasis(theme, theme.accent, active)))
        .child(IconGlyph::new(
            icon,
            style.length(ControlSize::Medium.icon()),
            theme.fg,
        ))
}

pub fn artwork(style: &Style, height: impl Into<Length>) -> Stack {
    artwork_well(Stack::block(style))
        .fixed()
        .width(Length::FULL)
        .height(height)
        .radius_on(Sides::TOP, Radius::LG)
        .border_width(Sides::BOTTOM, BorderWidth::Hairline)
        .border_paint(Paint::Border)
}

pub fn icon_group(
    style: &Style,
    id: &'static str,
    label: impl Into<SharedString>,
) -> Stack<Identified> {
    Stack::new(style)
        .align(Align::Center)
        .id(id)
        .role(Role::RadioGroup)
        .label(label)
        .fixed()
        .gap(Space::px(1.0))
        .padding(Space::px(1.0))
        .radius(Radius::MD)
        .background(Paint::Sunken)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
}

pub fn icon_option(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    icon: Icon,
    selected: bool,
) -> Stack<Identified> {
    let theme = &style.theme;
    let choice = super::choice_surface(
        style,
        h_flex().id(id),
        Radius::SM,
        selected,
        theme.hover,
        button_fill(theme),
    );
    Stack::from_element(style, choice)
        .role(Role::RadioButton)
        .accessibility_id(id)
        .test_selector(move || id.into())
        .label(name)
        .toggled(toggled(selected))
        .justify(Justify::Center)
        .size(ControlSize::Small.height())
        .when(selected, |button| {
            button
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border)
        })
        .child(IconGlyph::new(
            icon,
            style.length(ControlSize::Small.icon()),
            if selected { theme.fg } else { theme.fg_muted },
        ))
}

#[derive(Clone, Copy, Debug)]
pub enum Filter {
    Chip { enabled: bool },
    Tab,
}

impl Filter {
    pub fn button(
        self,
        style: &Style,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        selected: bool,
    ) -> Stack<Identified> {
        let theme = &style.theme;
        let id = id.into();
        let selector = id.clone();
        let name = name.into();
        let enabled = !matches!(self, Self::Chip { enabled: false });
        let fill = selection_fill(style);
        let surface = h_flex().id(id).when(enabled, |button| {
            button
                .cursor_pointer()
                .when(!selected, |button| {
                    button
                        .hover(|hover| hover.bg(theme.bg.blend(theme.hover)).text_color(theme.fg))
                        .active(|active| active.bg(fill))
                })
                .focus_visible(|focus| focus.shadow(focus_ring(style, true)))
        });
        Stack::from_element(style, surface)
            .accessibility_id(selector.clone())
            .test_selector(move || selector.to_string())
            .label(name.clone())
            .padding_on(Sides::HORIZONTAL, Space::S5)
            .text_style(TextStyle::EMPHASIS)
            .text_paint(Paint::FgMuted)
            .when(selected, |button| {
                button
                    .background(fill)
                    .text_paint(tint(theme, theme.accent, fill, 4.5))
                    .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
            })
            .map(|button| match self {
                Self::Chip { .. } => button
                    .role(Role::RadioButton)
                    .toggled(toggled(selected))
                    .height(ControlSize::Small.height())
                    .radius(Radius::FULL)
                    .border_width(Sides::ALL, BorderWidth::Hairline)
                    .border_paint(if selected {
                        theme.accent.opacity(0.5)
                    } else {
                        theme.border
                    })
                    .when(!enabled, |chip| chip.disabled(true).opacity(DISABLED)),
                Self::Tab => button
                    .role(Role::Tab)
                    .selected(selected)
                    .height(ControlSize::Medium.height())
                    .radius(Radius::MD),
            })
            .child(name)
    }
}
