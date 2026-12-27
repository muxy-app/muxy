use super::ButtonKind;
use crate::fills::PRESSED;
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

const PRIMARY_HOVER: f32 = 0.12;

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

pub(crate) fn focus_ring(style: &Style, inset: bool) -> Vec<BoxShadow> {
    vec![ring(style.theme.focus(), style.space(Space::S1), inset)]
}

pub(super) fn detached_focus_ring(style: &Style) -> Vec<BoxShadow> {
    let width = style.space(Space::S1);
    vec![
        ring(style.theme.focus(), width * 2., false),
        ring(style.theme.bg, width, false),
    ]
}

fn ring(color: Hsla, spread_radius: Pixels, inset: bool) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius,
        inset,
    }
}

pub(super) fn accent_badge_label(theme: &Theme) -> Hsla {
    let surface = theme.selected_fill().blend(theme.accent_soft);
    tint(theme, theme.accent, surface, 4.5)
}

fn danger_label(theme: &Theme) -> Hsla {
    let surfaces = [
        theme.bg,
        theme.sidebar(),
        theme.raised(),
        theme.popover(),
        theme.footer(),
        theme.selection_bar_fill(),
    ];
    let tint = theme.danger.opacity(0.26);
    let fills: Vec<_> = surfaces
        .into_iter()
        .flat_map(|surface| [surface, surface.blend(tint)])
        .collect();
    theme.readable_on(theme.danger, &fills)
}

pub(super) fn button_fill(theme: &Theme) -> Hsla {
    if theme.bg.l >= 0.5 {
        theme.bg
    } else {
        theme.popover().blend(theme.surface)
    }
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
    theme.fg_alpha(PRESSED)
}

#[derive(Clone, Copy, Debug)]
pub struct SwitchColors {
    pub track: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub knob: Hsla,
}

impl SwitchColors {
    pub fn new(theme: &Theme, on: bool) -> Self {
        let track = if on {
            theme.accent
        } else {
            theme.control_edge()
        };
        let hover = track.blend(theme.hover);
        let pressed = track.blend(pressed(theme));
        let fg_shows = theme.bg.l < 0.5
            && [track, hover, pressed]
                .iter()
                .all(|fill| contrast_ratio(theme.fg, *fill) >= 3.0);
        let knob = if on {
            theme.accent_foreground
        } else if fg_shows {
            theme.fg
        } else {
            theme.bg
        };
        Self {
            track,
            hover,
            pressed,
            knob,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ButtonColors {
    pub fill: Hsla,
    pub edge: Hsla,
    pub label: Hsla,
    pub icon: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub raised: bool,
}

impl ButtonColors {
    pub fn new(theme: &Theme, kind: ButtonKind) -> Self {
        let clear = gpui::transparent_black();
        let light = theme.bg.l >= 0.5;
        match kind {
            ButtonKind::Primary => {
                let fill = theme.readable_over(theme.accent, theme.accent_foreground);
                let shows =
                    contrast_ratio(fill, fill.blend(gpui::black().opacity(PRIMARY_HOVER))) >= 1.1;
                let shade = if shows { gpui::black() } else { gpui::white() };
                let shaded = |strength| fill.blend(shade.opacity(strength));
                Self {
                    fill,
                    edge: clear,
                    label: theme.accent_foreground,
                    icon: theme.accent_foreground.opacity(0.8),
                    hover: shaded(PRIMARY_HOVER),
                    pressed: shaded(0.22),
                    raised: light,
                }
            }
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
            ButtonKind::Danger | ButtonKind::RowDanger => {
                let tint = |strength| theme.danger.opacity(strength);
                let label = danger_label(theme);
                let (fill, hover, pressed) = if kind == ButtonKind::Danger {
                    (tint(0.13), tint(0.2), tint(0.26))
                } else {
                    (clear, tint(0.13), tint(0.2))
                };
                Self {
                    fill,
                    edge: clear,
                    label,
                    icon: label,
                    hover,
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
                        theme.focus()
                    } else {
                        theme.control_edge()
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
    fn a_plain_button_stands_apart_from_what_holds_it_in_every_dark_bundled_theme()
    -> gpui::Result<()> {
        let vanishing: Vec<_> = Assets::default()
            .themes()?
            .into_iter()
            .filter_map(|(name, scheme)| {
                let theme = Theme::from_scheme(&scheme);
                let ratio = [theme.popover(), theme.selection_bar_fill()]
                    .map(|surface| contrast_ratio(button_fill(&theme), surface))
                    .into_iter()
                    .fold(f32::MAX, f32::min);
                (theme.bg.l < 0.5 && ratio < 1.1).then_some((name, ratio))
            })
            .collect();
        assert!(vanishing.is_empty(), "{vanishing:?}");
        Ok(())
    }

    #[test]
    fn an_accent_badge_is_readable_on_a_selected_row_in_every_bundled_theme() -> gpui::Result<()> {
        let faint: Vec<_> = Assets::default()
            .themes()?
            .into_iter()
            .filter_map(|(name, scheme)| {
                let theme = Theme::from_scheme(&scheme);
                let fill = theme.selected_fill().blend(theme.accent_soft);
                let ratio = contrast_ratio(accent_badge_label(&theme), fill);
                (ratio < 4.5).then_some((name, ratio))
            })
            .collect();
        assert!(faint.is_empty(), "{faint:?}");
        Ok(())
    }
}
