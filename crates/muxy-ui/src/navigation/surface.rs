use gpui::{Div, Hsla, InteractiveElement, Stateful, StatefulInteractiveElement, Styled};

use super::State;
use crate::Style;
use crate::controls::{DISABLED, focus_ring};
use crate::theme::Theme;

struct Strengths {
    hover: f32,
    current: f32,
    pressed: f32,
}

impl Strengths {
    fn of(theme: &Theme) -> Self {
        if theme.bg.l >= 0.5 {
            Self {
                hover: 0.04,
                current: 0.08,
                pressed: 0.1,
            }
        } else {
            Self {
                hover: 0.06,
                current: 0.13,
                pressed: 0.13,
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Fill {
    Clear,
    Surface,
}

pub(super) struct Fills {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
}

impl Fill {
    pub(super) fn states(self, theme: &Theme, state: State) -> Fills {
        let strengths = Strengths::of(theme);
        let own = match self {
            Self::Clear => 0.0,
            Self::Surface => theme.surface.a,
        };
        let current = if state.current {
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
    let theme = &style.theme;
    let fills = fill.states(theme, state);
    let element = element.bg(fills.rest).aria_disabled(state.disabled);
    if state.disabled {
        return element.opacity(DISABLED);
    }
    element
        .cursor_pointer()
        .hover(|hover| hover.bg(fills.hover).text_color(theme.fg))
        .active(|active| active.bg(fills.pressed))
        .focus_visible(|focus| focus.opacity(1.0).shadow(focus_ring(style, true)))
}
