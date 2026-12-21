use crate::activity::{LampSize, lamp};
use crate::bars::{BarState, bar_button};
use crate::components::{IconGlyph, v_flex};
use crate::controls::{Button, ButtonKind, ControlSize, DISABLED, emphasis, field_surface};
use crate::icon::Icon;
use crate::text_input::TextInput;
use crate::{
    Align, BorderWidth, ClickInfo, Direction, Identified, Justify, Length, Paint, Radius, Sides,
    Space, Stack, Style, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Entity, Focusable, FontWeight, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, RenderOnce, Role, SharedString, Styled, Window, px,
};

#[derive(Debug, IntoElement)]
#[must_use]
pub struct InputGroup {
    style: Style,
    id: SharedString,
    input: Entity<TextInput>,
    content: Vec<ContentSlot>,
}

struct ContentSlot(AnyElement);

impl std::fmt::Debug for ContentSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContentSlot")
    }
}

impl InputGroup {
    pub fn new(style: &Style, id: impl Into<SharedString>, input: &Entity<TextInput>) -> Self {
        Self {
            style: style.clone(),
            id: id.into(),
            input: input.clone(),
            content: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.content.push(ContentSlot(child.into_any_element()));
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.content.extend(
            children
                .into_iter()
                .map(|child| ContentSlot(child.into_any_element())),
        );
        self
    }
}

impl RenderOnce for InputGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            style,
            id,
            input,
            content,
        } = self;
        let focus = input.focus_handle(cx);
        let selector = id.clone();
        field_surface(
            v_flex().id(id).debug_selector(move || selector.to_string()),
            &style,
            ControlSize::Medium,
            focus.is_focused(window),
            false,
        )
        .rounded(style.radius(Radius::LG))
        .p(style.space(Space::S4) - px(1.0))
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !window.default_prevented() {
                window.focus(&focus, cx);
                window.prevent_default();
            }
        })
        .children(content.into_iter().map(|slot| slot.0))
    }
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
            Self::Toolbar => 11.0,
            Self::Compact => 10.0,
            Self::Dismiss | Self::Tag => 8.0,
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
        let button = if enabled {
            let state = if open == Some(true) {
                BarState::Open
            } else {
                BarState::Rest
            };
            bar_button(style, id.clone(), tooltip, state, |_, color| {
                IconGlyph::new(icon, glyph, color)
            })
            .margin(Sides::RIGHT, Space::ZERO)
            .on_press(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_activate(handler)
        } else {
            Stack::new(style)
                .id(id.clone())
                .align(Align::Center)
                .justify(Justify::Center)
                .fixed()
                .role(Role::Button)
                .disabled(true)
                .opacity(DISABLED)
                .tooltip(tooltip)
                .child(IconGlyph::new(icon, glyph, style.theme.fg_muted))
        };
        let selector = id.to_string();
        button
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
            style.metrics.icon_sm(),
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
        .text_style(TextStyle::CAPTION)
        .child(lamp(style, LampSize::ExtraSmall, Paint::DiffAdd))
        .child(
            Stack::block(style)
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::FgMuted)
                .child(name.into()),
        )
        .child(
            Stack::block(style)
                .fixed()
                .text_paint(Paint::FgDim)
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
    dismiss: Option<Stack<Identified>>,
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
            emphasis(theme, color, theme.bg.blend(fill)),
        ))
        .child(
            Stack::block(style)
                .id("title")
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .when(tone == NoticeTone::Error, |text| {
                    text.tooltip(title.clone())
                })
                .child(title),
        )
        .children(dismiss);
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
            .height(Length::scaled(26.0)),
    }
}
