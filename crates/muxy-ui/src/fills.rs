use crate::theme::Theme;
use gpui::Hsla;

pub(crate) struct Strengths {
    pub hover: f32,
    pub current: f32,
    pub current_tab: f32,
    pub pressed: f32,
}

impl Strengths {
    pub(crate) fn of(theme: &Theme) -> Self {
        if theme.bg.l >= 0.5 {
            Self {
                hover: 0.04,
                current: 0.08,
                current_tab: 0.06,
                pressed: 0.1,
            }
        } else {
            Self {
                hover: 0.06,
                current: 0.13,
                current_tab: 0.06,
                pressed: 0.13,
            }
        }
    }
}

pub(crate) struct Fills {
    pub hover: Hsla,
    pub current: Hsla,
    pub current_tab: Hsla,
    pub hovered_tab: Hsla,
    pub pressed: Hsla,
}

impl Fills {
    pub(crate) fn new(theme: &Theme) -> Self {
        let strengths = Strengths::of(theme);
        let over_background = |strength| {
            let fill = theme.fg_alpha(strength);
            if theme.bg.a < 1.0 {
                fill
            } else {
                theme.bg.blend(fill)
            }
        };
        Self {
            hover: theme.fg_alpha(strengths.hover),
            current: over_background(strengths.current),
            current_tab: over_background(strengths.current_tab),
            hovered_tab: theme.fg_alpha(strengths.current_tab * 0.5),
            pressed: theme.fg_alpha(strengths.pressed),
        }
    }
}
