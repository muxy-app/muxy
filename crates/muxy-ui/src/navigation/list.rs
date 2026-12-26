use gpui::prelude::FluentBuilder;
use gpui::{
    ElementId, FontWeight, Hsla, MouseButton, Role, SharedString, StatefulInteractiveElement,
    Styled, white,
};

use super::surface::{self, Fill, Fills, interactive};
use super::{State, row_surface};
use crate::components::IconGlyph;
use crate::controls::Style;
use crate::icon::Icon;
use crate::theme::Theme;
use crate::{Align, Identified, Justify, Length, Radius, Space, Stack};

const TINT_REST: f32 = 0.16;
const TINT_HOVER: f32 = 0.23;

fn strongest_tint(theme: &Theme) -> f32 {
    if theme.bg.l >= 0.5 { 0.42 } else { 0.4 }
}

fn strongest_text(theme: &Theme) -> Hsla {
    if theme.bg.l >= 0.5 {
        theme.fg
    } else {
        theme.fg.blend(white().opacity(0.7))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RowColors {
    pub title: Hsla,
    pub icon: Hsla,
}

impl RowColors {
    pub fn new(theme: &Theme, state: State, hovered: bool, tint: Option<Hsla>) -> Self {
        let raised = hovered || state.open;
        if tint.is_some() {
            let icon = if state.current {
                strongest_text(theme)
            } else {
                theme.fg_alpha(0.85)
            };
            let title = if raised && !state.current {
                theme.fg
            } else {
                icon
            };
            return Self { title, icon };
        }
        let color = if state.current || raised {
            theme.fg
        } else {
            theme.fg_muted
        };
        Self {
            title: color,
            icon: color,
        }
    }
}

pub fn list_label(style: &Style, id: impl Into<ElementId>, state: State) -> Stack<Identified> {
    let Style { theme, metrics } = style;
    let element = row_surface(style, id)
        .role(Role::TreeItem)
        .h(metrics.control_medium())
        .pl(metrics.spacing4())
        .text_size(metrics.font_footnote())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if state.current || state.open {
            theme.fg
        } else {
            theme.fg_muted
        });
    let state = State {
        current: false,
        ..state
    };
    Stack::from_element(style, interactive(style, element, state, Fill::Selection))
}

pub fn list_row(
    style: &Style,
    id: impl Into<ElementId>,
    state: State,
    tint: Option<Hsla>,
) -> Stack<Identified> {
    let theme = &style.theme;
    let colors = RowColors::new(theme, state, false, tint);
    let hovered = RowColors::new(theme, state, true, tint);
    let element = row_surface(style, id)
        .role(Role::TreeItem)
        .aria_selected(state.current)
        .text_color(colors.title);
    let Some(tint) = tint else {
        return Stack::from_element(style, interactive(style, element, state, Fill::Selection));
    };
    let strongest = tint.opacity(strongest_tint(theme));
    let raised = tint.opacity(TINT_HOVER);
    let fills = if state.current {
        Fills {
            rest: strongest,
            hover: strongest,
            pressed: strongest,
        }
    } else {
        Fills {
            rest: if state.open || state.highlighted {
                raised
            } else {
                tint.opacity(TINT_REST)
            },
            hover: raised,
            pressed: strongest,
        }
    };
    Stack::from_element(
        style,
        surface::paint_with(style, element, &fills, hovered.title),
    )
}

pub fn row_slot(style: &Style) -> Stack {
    Stack::new(style)
        .fixed()
        .align(Align::Center)
        .justify(Justify::Center)
        .size(Length::CONTROL_SMALL)
}

pub fn row_end(style: &Style) -> Stack {
    Stack::new(style)
        .fixed()
        .align(Align::Center)
        .gap(Space::S1)
}

pub fn row_button(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    icon: Icon,
    color: Hsla,
) -> Stack<Identified> {
    let id = id.into();
    super::tile(
        style,
        id.clone(),
        name,
        style.metrics.control_small(),
        State::default(),
    )
    .radius(Radius::SM)
    .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .map(|button| {
        button.child(
            IconGlyph::new(icon, style.metrics.icon_md(), color).hover_in_group(id, style.theme.fg),
        )
    })
}
