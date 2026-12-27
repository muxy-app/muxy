use crate::theme::{Metrics, Theme};
use crate::{Color, FontWeight, TextAlign, font};
use gpui::{Pixels, Styled, px};
use std::ops::{BitOr, Neg};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub struct Style {
    pub theme: Rc<Theme>,
    pub metrics: Metrics,
}

impl Style {
    pub fn new(theme: Rc<Theme>, metrics: Metrics) -> Self {
        Self { theme, metrics }
    }

    pub(crate) fn length(&self, length: impl Into<Length>) -> gpui::Length {
        match length.into().0 {
            Unit::Absolute(distance) => distance.resolve(self.metrics).into(),
            Unit::Rems(value) => (self.metrics.rem_size() * value).into(),
            Unit::Relative(value) => gpui::relative(value).into(),
            Unit::Auto => gpui::auto(),
        }
    }

    pub fn space(&self, space: Space) -> Pixels {
        space.0.resolve(self.metrics)
    }

    pub fn radius(&self, radius: Radius) -> Pixels {
        radius.0.resolve(self.metrics)
    }

    pub fn border_width(&self, width: BorderWidth) -> Pixels {
        match width {
            BorderWidth::Hairline => px(1.0),
            BorderWidth::Thin => self.metrics.scaled(1.5),
            BorderWidth::Thick => px(2.0),
            BorderWidth::Pixels(value) => px(value),
        }
    }

    pub fn paint(&self, paint: impl Into<Paint>) -> Color {
        let theme = &self.theme;
        match paint.into() {
            Paint::Bg => theme.bg,
            Paint::Fg => theme.fg,
            Paint::FgMuted => theme.fg_muted,
            Paint::FgSoft => theme.fg_alpha(theme.fg_muted.a.midpoint(1.0)),
            Paint::FgDim => theme.fg_dim,
            Paint::FgAlpha(alpha) => theme.fg_alpha(alpha),
            Paint::Surface => theme.surface,
            Paint::Border => theme.border,
            Paint::BorderSolid => theme.border_solid(),
            Paint::Hover => theme.hover,
            Paint::Accent => theme.accent,
            Paint::AccentSoft => theme.accent_soft,
            Paint::AccentForeground => theme.accent_foreground,
            Paint::Warning => theme.warning,
            Paint::Danger => theme.danger,
            Paint::Backdrop => theme.backdrop,
            Paint::DiffAdd => theme.diff_add,
            Paint::DiffRemove => theme.diff_remove,
            Paint::DiffHunk => theme.diff_hunk,
            Paint::Raised => theme.raised(),
            Paint::Sidebar => theme.sidebar(),
            Paint::Sunken => theme.sunken(),
            Paint::Color(color) => color,
        }
    }

    pub(crate) fn ink(&self, paint: impl Into<Paint>) -> Color {
        let paint = paint.into();
        let color = self.paint(paint);
        match paint {
            Paint::Accent
            | Paint::Warning
            | Paint::Danger
            | Paint::DiffAdd
            | Paint::DiffRemove
            | Paint::DiffHunk => self.theme.readable(color),
            _ => color,
        }
    }

    pub(crate) fn apply_text<E: Styled>(&self, mut element: E, text: TextStyle) -> E {
        let target = element.text_style();
        if let gpui::Length::Definite(size) = self.length(text.size) {
            let rem = self.metrics.rem_size();
            let base = text.scale.map_or(rem, |step| self.metrics.scaled(step));
            target.font_size = Some(size.to_pixels(base.into(), rem).into());
        }
        if let gpui::Length::Definite(height) = self.length(text.line_height) {
            target.line_height = Some(height);
        }
        if let Some(weight) = text.weight {
            target.font_weight = Some(weight);
        }
        if let Some(family) = text.family {
            target.font_family = Some(family.resolve());
        }
        if let Some(align) = text.align {
            target.text_align = Some(align);
        }
        if let Some(paint) = text.paint {
            target.color = Some(self.ink(paint));
        }
        element
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Distance {
    Pixels(f32),
    Scaled(f32),
}

impl Distance {
    fn resolve(self, metrics: Metrics) -> Pixels {
        match self {
            Self::Pixels(value) => px(value),
            Self::Scaled(value) => metrics.scaled(value),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Length(Unit);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Unit {
    Absolute(Distance),
    Rems(f32),
    Relative(f32),
    #[default]
    Auto,
}

impl Length {
    pub const ZERO: Self = Self::px(0.0);
    pub const FULL: Self = Self::relative(1.0);

    pub const fn px(value: f32) -> Self {
        Self(Unit::Absolute(Distance::Pixels(value)))
    }

    pub const fn scaled(value: f32) -> Self {
        Self(Unit::Absolute(Distance::Scaled(value)))
    }

    pub const fn rems(value: f32) -> Self {
        Self(Unit::Rems(value))
    }

    pub const fn relative(fraction: f32) -> Self {
        Self(Unit::Relative(fraction))
    }

    pub const fn auto() -> Self {
        Self(Unit::Auto)
    }
}

impl From<Pixels> for Length {
    fn from(value: Pixels) -> Self {
        Self::px(value.into())
    }
}

impl From<Space> for Length {
    fn from(space: Space) -> Self {
        Self(Unit::Absolute(space.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space(Distance);

impl Space {
    pub const ZERO: Self = Self::scaled(0.0);

    pub const fn px(value: f32) -> Self {
        Self(Distance::Pixels(value))
    }

    pub const fn scaled(value: f32) -> Self {
        Self(Distance::Scaled(value))
    }
}

impl Neg for Space {
    type Output = Self;

    fn neg(self) -> Self {
        match self.0 {
            Distance::Pixels(value) => Self::px(-value),
            Distance::Scaled(value) => Self::scaled(-value),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius(Distance);

impl Radius {
    pub const FULL: Self = Self::px(9999.0);

    pub const fn px(value: f32) -> Self {
        Self(Distance::Pixels(value))
    }

    pub const fn scaled(value: f32) -> Self {
        Self(Distance::Scaled(value))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BorderWidth {
    Hairline,
    Thin,
    Thick,
    Pixels(f32),
}

impl BorderWidth {
    pub const fn px(value: f32) -> Self {
        Self::Pixels(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sides(u8);

impl Sides {
    pub const TOP: Self = Self(1);
    pub const RIGHT: Self = Self(2);
    pub const BOTTOM: Self = Self(4);
    pub const LEFT: Self = Self(8);
    pub const HORIZONTAL: Self = Self(Self::LEFT.0 | Self::RIGHT.0);
    pub const VERTICAL: Self = Self(Self::TOP.0 | Self::BOTTOM.0);
    pub const ALL: Self = Self(Self::HORIZONTAL.0 | Self::VERTICAL.0);

    pub const fn contains(self, sides: Self) -> bool {
        self.0 & sides.0 == sides.0
    }
}

impl BitOr for Sides {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Bg,
    Fg,
    FgMuted,
    FgSoft,
    FgDim,
    FgAlpha(f32),
    Surface,
    Border,
    BorderSolid,
    Hover,
    Accent,
    AccentSoft,
    AccentForeground,
    Warning,
    Danger,
    Backdrop,
    DiffAdd,
    DiffRemove,
    DiffHunk,
    Raised,
    Sidebar,
    Sunken,
    Color(Color),
}

impl From<Color> for Paint {
    fn from(color: Color) -> Self {
        Self::Color(color)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FontFamily {
    Ui,
    Monospace,
    Named(&'static str),
}

impl FontFamily {
    pub(crate) fn resolve(self) -> gpui::SharedString {
        match self {
            Self::Ui => ".SystemUIFont".into(),
            Self::Monospace => font::monospace(),
            Self::Named(name) => name.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[must_use]
pub struct TextStyle {
    scale: Option<f32>,
    size: Length,
    line_height: Length,
    weight: Option<FontWeight>,
    family: Option<FontFamily>,
    align: Option<TextAlign>,
    paint: Option<Paint>,
}

impl TextStyle {
    pub const FIELD: Self = Self::EMPHASIS.line_height(Length::LINE_HEIGHT_FIELD);
    pub const COMPACT: Self = Self::BODY.line_height(Length::LINE_HEIGHT_COMPACT);

    pub(crate) const fn scaled(step: f32) -> Self {
        Self {
            scale: Some(step),
            size: Length::scaled(step),
            line_height: Length::auto(),
            weight: None,
            family: None,
            align: None,
            paint: None,
        }
    }

    pub const fn size(mut self, size: Length) -> Self {
        self.size = size;
        self
    }

    pub const fn line_height(mut self, height: Length) -> Self {
        self.line_height = height;
        self
    }

    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }

    pub const fn family(mut self, family: FontFamily) -> Self {
        self.family = Some(family);
        self
    }

    pub const fn align(mut self, align: TextAlign) -> Self {
        self.align = Some(align);
        self
    }

    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.paint = Some(paint.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color;
    use crate::text_input::InputStyle;
    use crate::theme::ColorScheme;
    use gpui::{StyleRefinement, relative};

    #[test]
    fn surfaces_sharing_a_theme_resolve_only_the_scaled_units_at_their_own_scale() {
        let theme = Rc::new(Theme::from_scheme(&ColorScheme::default()));
        let layout = Style::new(theme.clone(), Metrics::new(1.25));
        let content = Style::new(theme, layout.metrics.times(1.15));
        for style in [layout, content] {
            let m = style.metrics;
            let resolved = StyleRefinement::default()
                .w(style.length(Length::px(114.5)))
                .h(style.length(Length::rems(0.875)))
                .left(style.length(Length::relative(0.5)))
                .ml(style.length(Space::scaled(-7.0)))
                .mr(style.length(-Space::S1))
                .mt(style.length(-Space::px(1.5)))
                .gap(style.space(Space::px(1.0)))
                .rounded(style.radius(Radius::px(3.5)))
                .border(style.border_width(BorderWidth::Hairline))
                .border_r(style.border_width(BorderWidth::px(1.5)))
                .border_b(style.border_width(BorderWidth::Thin));
            let original = StyleRefinement::default()
                .w(px(114.5))
                .h(m.scaled(14.0))
                .left(relative(0.5))
                .ml(m.scaled(-7.0))
                .mr(-style.space(Space::S1))
                .mt(px(-1.5))
                .gap(px(1.0))
                .rounded(px(3.5))
                .border_1()
                .border_r(px(1.5))
                .border_b(m.scaled(1.5));
            assert_eq!(resolved, original);
            assert_eq!(
                StyleRefinement::default()
                    .h(style.length(Length::auto()))
                    .mx(style.length(Length::auto()))
                    .rounded(style.radius(Radius::FULL))
                    .border(style.border_width(BorderWidth::Thick)),
                StyleRefinement::default()
                    .h_auto()
                    .mx_auto()
                    .rounded_full()
                    .border_2()
            );
        }
    }

    #[test]
    fn type_steps_preserve_inherited_text_and_allow_explicit_overrides() {
        let style = Style::new(
            Rc::new(Theme::from_scheme(&ColorScheme::default())),
            Metrics::new(1.4),
        );
        let inherited = StyleRefinement::default()
            .font_weight(FontWeight::MEDIUM)
            .line_height(relative(1.3))
            .text_color(style.theme.fg_muted);
        assert_eq!(
            style.apply_text(inherited.clone(), TextStyle::BODY.size(Length::px(12.5))),
            inherited.clone().text_size(px(12.5))
        );
        let field = InputStyle::field(&style.theme, &style.metrics);
        assert_eq!(
            style.apply_text(inherited.clone(), TextStyle::FIELD),
            inherited
                .clone()
                .text_size(field.font_size)
                .line_height(field.line_height)
        );
        let custom = TextStyle::FIELD
            .size(Length::scaled(12.5))
            .line_height(Length::relative(1.55))
            .weight(FontWeight::SEMIBOLD)
            .family(FontFamily::Monospace)
            .align(TextAlign::Center)
            .paint(Paint::Accent);
        assert_eq!(
            style.apply_text(inherited, custom),
            StyleRefinement::default()
                .text_size(style.metrics.scaled(12.5))
                .line_height(relative(1.55))
                .font_weight(FontWeight::SEMIBOLD)
                .font_family(font::monospace())
                .text_align(TextAlign::Center)
                .text_color(style.theme.readable(style.theme.accent))
        );
    }

    #[test]
    fn a_role_follows_the_surface_theme_while_a_data_color_keeps_its_alpha() {
        let data = color::hsla(0.31, 0.62, 0.54, 0.37);
        for bg in ["#faf9f5", "#19171f"] {
            let scheme = ColorScheme::parse(&format!("background = {bg}"));
            let style = Style::new(Rc::new(Theme::from_scheme(&scheme)), Metrics::new(1.0));
            assert_eq!(color::hex(bg), Some(style.paint(Paint::Bg)));
            assert_eq!(style.paint(data), data);
        }
    }
}
