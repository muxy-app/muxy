use crate::theme::Theme;
use gpui::Hsla;

pub(crate) struct Strengths {
    pub hover: f32,
    pub current: f32,
    pub pressed: f32,
}

impl Strengths {
    pub(crate) fn of(theme: &Theme) -> Self {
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

pub(crate) struct Fills {
    pub hover: Hsla,
    pub current: Hsla,
    pub pressed: Hsla,
}

impl Fills {
    pub(crate) fn new(theme: &Theme) -> Self {
        let strengths = Strengths::of(theme);
        let current = theme.fg_alpha(strengths.current);
        Self {
            hover: theme.fg_alpha(strengths.hover),
            current: if theme.bg.a < 1.0 {
                current
            } else {
                theme.bg.blend(current)
            },
            pressed: theme.fg_alpha(strengths.pressed),
        }
    }
}
