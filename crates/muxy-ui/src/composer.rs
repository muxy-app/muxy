use crate::activity::{LampSize, lamp};
use crate::bars::{BarState, bar_button};
use crate::components::IconGlyph;
use crate::controls::{Button, ButtonKind, ControlSize, emphasis};
use crate::icon::Icon;
use crate::text_input::TextInput;
use crate::theme::{Theme, contrast_ratio};
use crate::{
    Align, BorderWidth, ClickInfo, Direction, Identified, Justify, Length, Paint, Radius, Sides,
    Space, Stack, Style, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    App, Entity, Focusable, FontWeight, Hsla, IntoElement, MouseButton, SharedString, Window,
};

pub const READABLE_CONTRAST: f32 = 4.5;

pub fn backgrounds(theme: &Theme) -> [Hsla; 2] {
    [theme.bg, crate::popover::surface_color(theme)]
}

pub fn muted_text(theme: &Theme) -> Hsla {
    let fills = backgrounds(theme);
    [0.65, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95]
        .into_iter()
        .map(|alpha| theme.fg_alpha(alpha))
        .find(|text| {
            fills
                .iter()
                .all(|fill| contrast_ratio(fill.blend(*text), *fill) >= READABLE_CONTRAST)
        })
        .unwrap_or(theme.fg)
}

pub fn input_area(style: &Style, id: &'static str, input: &Entity<TextInput>) -> Stack<Identified> {
    let input = input.clone();
    Stack::new(style)
        .direction(Direction::Column)
        .id(id)
        .test_selector(|| id.into())
        .on_press(MouseButton::Left, move |_, window, cx| {
            if !window.default_prevented() {
                window.focus(&input.focus_handle(cx), cx);
                window.prevent_default();
            }
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolSize {
    Toolbar,
    Compact,
    Dismiss,
    Tag,
}

impl ToolSize {
    fn square(self) -> Length {
        match self {
            Self::Toolbar => ControlSize::Medium.height(),
            Self::Compact | Self::Dismiss => ControlSize::ExtraSmall.height(),
            Self::Tag => Length::scaled(16.0),
        }
    }

    fn glyph(self) -> f32 {
        match self {
            Self::Toolbar | Self::Compact => 14.0,
            Self::Dismiss => 12.0,
            Self::Tag => 10.0,
        }
    }

    fn radius(self) -> Radius {
        match self {
            Self::Toolbar => ControlSize::Medium.radius(),
            Self::Compact | Self::Dismiss => ControlSize::ExtraSmall.radius(),
            Self::Tag => Radius::scaled(3.0),
        }
    }
}

#[derive(Debug)]
#[must_use]
pub struct Tool<'a> {
    style: &'a Style,
    id: SharedString,
    name: SharedString,
    tooltip: Option<SharedString>,
    icon: Icon,
    size: ToolSize,
    open: Option<bool>,
    enabled: bool,
}

impl<'a> Tool<'a> {
    pub fn new(
        style: &'a Style,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        icon: Icon,
        size: ToolSize,
    ) -> Self {
        Self {
            style,
            id: id.into(),
            name: name.into(),
            tooltip: None,
            icon,
            size,
            open: None,
            enabled: true,
        }
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn on_activate(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let Self {
            style,
            id,
            name,
            tooltip,
            icon,
            size,
            open,
            enabled,
        } = self;
        let tooltip = tooltip.unwrap_or_else(|| name.clone());
        let glyph = style.metrics.scaled(size.glyph());
        let state = match open {
            _ if !enabled => BarState::Disabled,
            Some(true) => BarState::Open,
            _ => BarState::Rest,
        };
        let selector = id.to_string();
        bar_button(style, id.clone(), tooltip, state, |_, color| {
            IconGlyph::new(icon, glyph, color)
        })
        .margin(Sides::RIGHT, Space::ZERO)
        .on_press(MouseButton::Left, |_, window, _| window.prevent_default())
        .when(enabled, |button| button.on_activate(handler))
        .size(size.square())
        .radius(size.radius())
        .accessibility_id(id)
        .label(name)
        .test_selector(|| selector)
        .when_some(open, Stack::expanded)
        .when(size == ToolSize::Dismiss, |button| {
            button.margin(Sides::ALL, Length::scaled(-6.0))
        })
    }
}

pub fn send_button(
    style: &Style,
    id: &'static str,
    name: &str,
    enabled: bool,
    handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack {
    let button = Button::new(style, id, "")
        .named(name)
        .kind(ButtonKind::Primary)
        .size(ControlSize::Medium)
        .enabled(enabled)
        .preserve_focus()
        .test_selector(|| id.into())
        .surface()
        .padding(Space::ZERO)
        .width(ControlSize::Medium.height())
        .child(IconGlyph::new(
            Icon::ArrowUp,
            style.metrics.icon_md(),
            style.theme.accent_foreground,
        ))
        .map(|button| {
            if enabled {
                button.on_activate(handler)
            } else {
                button.tab_stop(true)
            }
        });
    Stack::new(style)
        .align(Align::Center)
        .justify(Justify::Center)
        .fixed()
        .size(Length::CONTROL_LARGE)
        .child(button)
}

pub fn target(
    style: &Style,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .flexible()
        .min_width(Length::ZERO)
        .gap(Space::S3)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(Paint::Color(muted_text(&style.theme)))
        .child(lamp(style, LampSize::ExtraSmall, Paint::DiffAdd))
        .child(
            Stack::block(style)
                .min_width(Length::ZERO)
                .shrink(8.0)
                .truncate()
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
                .child(name.into()),
        )
        .child(
            Stack::block(style)
                .min_width(Length::ZERO)
                .truncate()
                .child(detail.into()),
        )
}

pub fn attachment(style: &Style, name: impl Into<SharedString>, remove: impl IntoElement) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .gap(Space::S2)
        .height(ControlSize::ExtraSmall.height())
        .padding_on(Sides::LEFT, Space::scaled(5.0))
        .padding_on(Sides::RIGHT, Space::scaled(1.0))
        .radius(ControlSize::ExtraSmall.radius())
        .background(Paint::Surface)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .text_style(TextStyle::XS)
        .text_paint(Paint::FgMuted)
        .child(IconGlyph::new(
            Icon::File,
            style.metrics.font_xs(),
            style.theme.fg_muted,
        ))
        .child(name.into())
        .child(remove)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Pending,
    Preview,
    Error,
}

pub fn notice(
    style: &Style,
    id: &'static str,
    tone: NoticeTone,
    title: impl Into<SharedString>,
    trailing: impl IntoIterator<Item = Stack<Identified>>,
) -> Stack<Identified> {
    let theme = &style.theme;
    let title = title.into();
    let tinted = |color: Hsla| (color.opacity(0.08), color.opacity(0.28));
    let (icon, color, (fill, edge)) = match tone {
        NoticeTone::Pending => (Icon::Sparkles, theme.accent, (theme.surface, theme.border)),
        NoticeTone::Preview => (Icon::Sparkles, theme.accent, tinted(theme.accent)),
        NoticeTone::Error => (Icon::AlertCircle, theme.danger, tinted(theme.danger)),
    };
    let heading = Stack::new(style)
        .align(Align::Center)
        .fixed()
        .gap(Space::S3)
        .text_style(match tone {
            NoticeTone::Preview => TextStyle::CAPTION.weight(FontWeight::SEMIBOLD),
            NoticeTone::Pending | NoticeTone::Error => TextStyle::CAPTION,
        })
        .text_paint(match tone {
            NoticeTone::Error => Paint::Fg,
            NoticeTone::Pending | NoticeTone::Preview => Paint::FgMuted,
        })
        .child(IconGlyph::new(
            icon,
            style.metrics.font_caption(),
            emphasis(theme, color, theme.raised().blend(fill)),
        ))
        .child(
            Stack::block(style)
                .id("title")
                .flexible()
                .min_width(Length::ZERO)
                .map(|text| {
                    if tone == NoticeTone::Error {
                        text.line_clamp(4).tooltip(title.clone())
                    } else {
                        text.truncate()
                    }
                })
                .child(title),
        )
        .children(trailing);
    let frame = Stack::new(style)
        .direction(Direction::Column)
        .id(id)
        .test_selector(|| id.into())
        .radius(Radius::MD)
        .background(fill)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(edge)
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .child(heading);
    match tone {
        NoticeTone::Pending => frame.fixed().padding_on(Sides::VERTICAL, Space::S3),
        NoticeTone::Preview => frame
            .shrink(1.0)
            .min_height(Length::ZERO)
            .clip(true)
            .gap(Space::S3)
            .padding_on(Sides::VERTICAL, Space::S4),
        NoticeTone::Error => frame
            .fixed()
            .justify(Justify::Center)
            .min_height(Length::scaled(26.0))
            .padding_on(Sides::VERTICAL, Space::S2),
    }
}
