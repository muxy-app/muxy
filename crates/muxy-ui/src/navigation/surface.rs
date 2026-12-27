use gpui::{Div, Hsla, InteractiveElement, Stateful, StatefulInteractiveElement, Styled};

use super::State;
use crate::Style;
use crate::controls::{DISABLED, focus_ring};
use crate::fills::Strengths;
use crate::theme::Theme;

#[derive(Clone, Copy)]
pub(crate) enum Fill {
    Clear,
    Surface,
    Selection,
    Bare,
}

pub(crate) struct Fills {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
}

impl Fill {
    pub(crate) fn states(self, theme: &Theme, state: State) -> Fills {
        let strengths = Strengths::of(theme);
        let (own, pressed) = match self {
            Self::Bare => {
                let none = theme.fg_alpha(0.0);
                return Fills {
                    rest: none,
                    hover: none,
                    pressed: none,
                };
            }
            Self::Clear => (0.0, strengths.pressed),
            Self::Surface => (theme.surface.a, strengths.pressed),
            Self::Selection => (0.0, strengths.current),
        };
        let over = |alpha| theme.fg_alpha(1.0 - (1.0 - own) * (1.0 - alpha));
        if state.current && !state.child_current {
            let current = over(strengths.current);
            return Fills {
                rest: current,
                hover: current,
                pressed: current,
            };
        }
        let hover = over(strengths.hover);
        Fills {
            rest: if state.open { hover } else { over(0.0) },
            hover,
            pressed: over(pressed),
        }
    }
}

pub(super) fn interactive(
    style: &Style,
    element: Stateful<Div>,
    state: State,
    fill: Fill,
) -> Stateful<Div> {
    let mut fills = fill.states(&style.theme, state);
    if state.highlighted && !state.current {
        fills.rest = Fill::Selection.states(&style.theme, State::default()).hover;
    }
    let element = element.aria_disabled(state.disabled);
    if state.disabled {
        return element.bg(fills.rest).opacity(DISABLED);
    }
    paint(style, element, &fills)
}

pub(crate) fn paint(style: &Style, element: Stateful<Div>, fills: &Fills) -> Stateful<Div> {
    paint_with(style, element, fills, style.theme.fg)
}

pub(super) fn paint_with(
    style: &Style,
    element: Stateful<Div>,
    fills: &Fills,
    hovered: Hsla,
) -> Stateful<Div> {
    paint_unhovered(style, element, fills).hover(|hover| hover.bg(fills.hover).text_color(hovered))
}

pub(crate) fn paint_unhovered(
    style: &Style,
    element: Stateful<Div>,
    fills: &Fills,
) -> Stateful<Div> {
    element
        .bg(fills.rest)
        .cursor_pointer()
        .active(|active| active.bg(fills.pressed))
        .focus_visible(|focus| focus.opacity(1.0).shadow(focus_ring(style, true)))
}
