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
}

pub(crate) struct Fills {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
}

impl Fill {
    pub(crate) fn states(self, theme: &Theme, state: State) -> Fills {
        let strengths = Strengths::of(theme);
        let own = match self {
            Self::Clear => 0.0,
            Self::Surface => theme.surface.a,
        };
        let current = if state.current && !state.child_current {
            strengths.current
        } else {
            0.0
        };
        let over = |overlay: f32| {
            let clear = (1.0 - own) * (1.0 - current) * (1.0 - overlay);
            theme.fg_alpha(1.0 - clear)
        };
        let hover = over(strengths.hover);
        Fills {
            rest: if state.open { hover } else { over(0.0) },
            hover,
            pressed: over(strengths.pressed),
        }
    }
}

pub(super) fn interactive(
    style: &Style,
    element: Stateful<Div>,
    state: State,
    fill: Fill,
) -> Stateful<Div> {
    let fills = fill.states(&style.theme, state);
    let element = element.aria_disabled(state.disabled);
    if state.disabled {
        return element.bg(fills.rest).opacity(DISABLED);
    }
    paint(style, element, &fills)
}

pub(crate) fn paint(style: &Style, element: Stateful<Div>, fills: &Fills) -> Stateful<Div> {
    element
        .bg(fills.rest)
        .cursor_pointer()
        .hover(|hover| hover.bg(fills.hover).text_color(style.theme.fg))
        .active(|active| active.bg(fills.pressed))
        .focus_visible(|focus| focus.opacity(1.0).shadow(focus_ring(style, true)))
}
