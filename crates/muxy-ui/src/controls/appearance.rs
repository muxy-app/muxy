use super::ButtonKind;
use crate::text_input::InputStyle;
use crate::theme::{Theme, contrast_ratio};
use crate::{Length, Radius, Space, Style, TextStyle};
use gpui::{BoxShadow, Hsla, Pixels, point, px};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    ExtraSmall,
    Small,
    #[default]
    Medium,
    Large,
}

impl ControlSize {
    pub fn height(self) -> Length {
        match self {
            Self::ExtraSmall => Length::CONTROL_SMALL,
            Self::Small => Length::CONTROL_MEDIUM,
            Self::Medium => Length::scaled(28.0),
            Self::Large => Length::scaled(36.0),
        }
    }

    pub fn icon(self) -> Length {
        match self {
            Self::ExtraSmall | Self::Small => Length::ICON_MD,
            Self::Medium | Self::Large => Length::ICON_LG,
        }
    }

    pub(crate) fn radius(self) -> Radius {
        match self {
            Self::ExtraSmall | Self::Small => Radius::SM,
            Self::Medium | Self::Large => Radius::MD,
        }
    }

    pub(super) fn text(self) -> TextStyle {
        match self {
            Self::ExtraSmall => TextStyle::FOOTNOTE,
            Self::Small => TextStyle::EMPHASIS,
            Self::Medium | Self::Large => TextStyle::HEADLINE,
        }
    }

    pub(super) fn padding(self) -> Space {
        match self {
            Self::ExtraSmall => Space::S3,
            Self::Small => Space::S4,
            Self::Medium => Space::S5,
            Self::Large => Space::scaled(14.0),
        }
    }

    pub(super) fn gap(self) -> Space {
        match self {
            Self::ExtraSmall => Space::S2,
            Self::Small => Space::scaled(5.0),
            Self::Medium => Space::S3,
            Self::Large => Space::S4,
        }
    }

    pub fn input_style(self, style: &Style) -> InputStyle {
        let Style { theme, metrics } = style;
        let mut input = InputStyle::field(theme, metrics);
        if matches!(self, Self::Medium | Self::Large) {
            input.font_size = metrics.font_headline();
            input.line_height = metrics.scaled(20.0);
        }
        input
    }
}

pub const DISABLED: f32 = 0.45;

pub(crate) fn emphasis(theme: &Theme, color: Hsla, fill: Hsla) -> Hsla {
    tint(theme, color, fill, 3.0)
}

pub(super) fn tint(theme: &Theme, color: Hsla, fill: Hsla, minimum: f32) -> Hsla {
    for strength in [0.0, 0.2, 0.4, 0.6, 0.8] {
        let candidate = color.blend(theme.fg_alpha(strength));
        if contrast_ratio(candidate, fill) >= minimum {
            return candidate;
        }
    }
    theme.fg
}

pub(super) fn focus_color(theme: &Theme) -> Hsla {
    emphasis(theme, theme.accent, theme.bg)
}

pub(crate) fn focus_ring(style: &Style, inset: bool) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: focus_color(&style.theme).opacity(0.8),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: style.space(Space::S1),
        inset,
    }]
}

pub(super) fn button_fill(theme: &Theme) -> Hsla {
    if theme.bg.l >= 0.5 {
        theme.bg
    } else {
        theme.popover().blend(theme.surface)
    }
}

pub(super) fn field_edge(theme: &Theme) -> Hsla {
    theme.border_solid().blend(theme.fg_alpha(0.1))
}

pub(super) fn field_fill(theme: &Theme) -> Hsla {
    if theme.bg.l >= 0.5 {
        theme.bg
    } else {
        theme.sunken()
    }
}

pub(super) fn slider_hover_ring(style: &Style, color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.opacity(0.14),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: style.metrics.scaled(3.0),
        inset: false,
    }]
}

pub(super) fn lift(color: Hsla, blur_radius: Pixels) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(1.)),
        blur_radius,
        spread_radius: px(0.),
        inset: false,
    }]
}

pub(crate) fn pressed(theme: &Theme) -> Hsla {
    theme.fg_alpha(0.13)
}

pub(super) struct ButtonColors {
    pub fill: Hsla,
    pub edge: Hsla,
    pub label: Hsla,
    pub icon: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub raised: bool,
}

impl ButtonColors {
    pub(super) fn new(theme: &Theme, kind: ButtonKind) -> Self {
        let clear = gpui::transparent_black();
        let light = theme.bg.l >= 0.5;
        match kind {
            ButtonKind::Primary => Self {
                fill: theme.accent,
                edge: clear,
                label: theme.accent_foreground,
                icon: theme.accent_foreground.opacity(0.8),
                hover: theme.accent.blend(theme.fg_alpha(0.09)),
                pressed: theme.accent.blend(theme.fg_alpha(0.18)),
                raised: light,
            },
            ButtonKind::Secondary => {
                let fill = button_fill(theme);
                Self {
                    fill,
                    edge: if light { theme.border } else { clear },
                    label: theme.fg,
                    icon: theme.fg_muted,
                    hover: fill.blend(theme.hover),
                    pressed: fill.blend(pressed(theme)),
                    raised: light,
                }
            }
            ButtonKind::Danger => {
                let pressed = theme.danger.opacity(0.26);
                let label = theme.readable_over(theme.danger, theme.raised().blend(pressed));
                Self {
                    fill: theme.danger.opacity(0.13),
                    edge: clear,
                    label,
                    icon: label,
                    hover: theme.danger.opacity(0.2),
                    pressed,
                    raised: false,
                }
            }
            ButtonKind::Link => {
                let pressed = pressed(theme);
                let label = tint(theme, theme.accent, theme.raised().blend(pressed), 4.5);
                Self {
                    fill: clear,
                    edge: clear,
                    label,
                    icon: label,
                    hover: theme.hover,
                    pressed,
                    raised: false,
                }
            }
            ButtonKind::Recorder { recording } => {
                let fill = field_fill(theme);
                Self {
                    fill,
                    edge: if recording {
                        focus_color(theme)
                    } else {
                        field_edge(theme)
                    },
                    label: if recording { theme.fg_muted } else { theme.fg },
                    icon: theme.fg_muted,
                    hover: fill,
                    pressed: fill.blend(pressed(theme)),
                    raised: false,
                }
            }
            ButtonKind::Outlined | ButtonKind::Ghost => Self {
                fill: clear,
                edge: if kind == ButtonKind::Ghost {
                    clear
                } else {
                    theme.border_solid().blend(theme.hover)
                },
                label: theme.fg_muted,
                icon: theme.fg_muted,
                hover: theme.hover,
                pressed: pressed(theme),
                raised: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::Assets;

    #[test]
    fn a_plain_button_stands_apart_from_a_popover_in_every_dark_bundled_theme() -> gpui::Result<()>
    {
        let vanishing: Vec<_> = Assets::default()
            .themes()?
            .into_iter()
            .filter_map(|(name, scheme)| {
                let theme = Theme::from_scheme(&scheme);
                let ratio = contrast_ratio(button_fill(&theme), theme.popover());
                (theme.bg.l < 0.5 && ratio < 1.1).then_some((name, ratio))
            })
            .collect();
        assert!(vanishing.is_empty(), "{vanishing:?}");
        Ok(())
    }
}
