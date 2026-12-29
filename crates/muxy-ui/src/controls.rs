mod appearance;
pub mod collection;

use crate::components::{ButtonInteraction, IconGlyph, h_flex, v_flex};
use crate::icon::Icon;
use crate::text_input::TextInput;
use crate::{BorderWidth, ClickInfo, Identified, Length, Paint, Radius, Space, Stack, TextStyle};
pub use appearance::ButtonColors;
pub use appearance::ControlSize;
pub use appearance::DISABLED;
pub use appearance::SwitchColors;
use appearance::{detached_focus_ring, field_fill, lift, slider_hover_ring};
pub(crate) use appearance::{emphasis, focus_ring, pressed};
use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, ClickEvent, ElementId, Entity, Focusable,
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Pixels, Point, RenderOnce, Rgba, Role, SharedString, StatefulInteractiveElement, Styled,
    Toggled, Window, div, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;

pub const CONTROL_WIDTH: f32 = 210.0;
pub const SLIDER_WIDTH: f32 = 220.0;
pub const FOCUS_ROOM: Space = Space::S2;

pub use crate::Style;

#[derive(Clone, Debug)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub enabled: bool,
}

impl Choice {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            enabled: true,
        }
    }
}

pub(crate) fn field_surface(
    element: gpui::Stateful<gpui::Div>,
    style: &Style,
    size: ControlSize,
    focused: bool,
    invalid: bool,
    hovered: Option<Hsla>,
) -> gpui::Stateful<gpui::Div> {
    let theme = &style.theme;
    let edge = theme.control_edge();
    let highlight = if invalid {
        emphasis(theme, theme.danger, theme.bg)
    } else {
        theme.focus()
    };
    element
        .px(style.space(if size == ControlSize::Small {
            Space::S3
        } else {
            Space::S4
        }))
        .rounded(style.radius(size.radius()))
        .bg(field_fill(theme))
        .border_1()
        .border_color(if focused || invalid { highlight } else { edge })
        .when(!focused && !invalid, |field| {
            field.hover(|hover| {
                let hover = hover.border_color(edge.blend(theme.fg_alpha(0.35)));
                match hovered {
                    Some(fill) => hover.bg(fill),
                    None => hover,
                }
            })
        })
}

#[derive(Debug)]
#[must_use]
pub struct Switch<'a> {
    style: &'a Style,
    id: ElementId,
    name: &'a str,
    value: bool,
    enabled: bool,
}

impl<'a> Switch<'a> {
    pub fn new(style: &'a Style, id: impl Into<ElementId>, name: &'a str, value: bool) -> Self {
        Self {
            style,
            id: id.into(),
            name,
            value,
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn on_activate(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let style = self.style;
        let enabled = self.enabled;
        Stack::from_element(style, switch_surface(self))
            .when(enabled, |switch| switch.on_activate(handler))
    }
}

fn switch_surface(switch: Switch) -> gpui::Stateful<gpui::Div> {
    let Switch {
        style,
        id,
        name,
        value,
        enabled,
    } = switch;
    let selector = id.to_string();
    let Style { theme, metrics } = style;
    let colors = SwitchColors::new(theme, value);
    let knob = div()
        .size(style.length(Length::ICON_MD))
        .flex_none()
        .rounded_full()
        .bg(colors.knob)
        .when(enabled, |knob| {
            knob.shadow(lift(theme.backdrop, metrics.spacing1()))
        });

    h_flex()
        .id(id)
        .role(Role::Switch)
        .accessibility_id(selector.clone())
        .aria_label(name.to_owned())
        .aria_toggled(toggled(value))
        .aria_disabled(!enabled)
        .debug_selector(move || selector.clone())
        .flex_none()
        .w(metrics.scaled(30.0))
        .h(metrics.scaled(18.0))
        .px(metrics.spacing1())
        .rounded_full()
        .bg(colors.track)
        .when(value, Styled::justify_end)
        .when(!enabled, |control| control.opacity(DISABLED))
        .when(enabled, |control| {
            control
                .cursor_pointer()
                .hover(|hover| hover.bg(colors.hover))
                .active(|active| active.bg(colors.pressed))
                .focus_visible(|focus| focus.shadow(detached_focus_ring(style)))
        })
        .child(knob)
}

pub(crate) fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

pub fn card(style: &Style) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .radius(Radius::LG)
        .background(Paint::Bg)
        .border_width(crate::Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
}

pub fn badge(style: &Style, active: bool) -> Stack {
    let theme = &style.theme;
    let (fill, edge, label) = if active {
        (
            theme.accent_soft,
            theme.accent.opacity(0.32),
            appearance::accent_badge_label(theme),
        )
    } else {
        (theme.surface, theme.border, theme.fg_at_least(0.85))
    };
    Stack::new(style)
        .fixed()
        .align(crate::Align::Center)
        .no_wrap()
        .height(Length::CONTROL_SMALL)
        .padding_on(crate::Sides::HORIZONTAL, Space::scaled(5.0))
        .radius(Radius::SM)
        .background(fill)
        .border_width(crate::Sides::ALL, BorderWidth::Hairline)
        .border_paint(edge)
        .text_style(TextStyle::COMPACT.weight(FontWeight::MEDIUM))
        .text_paint(label)
}

pub fn count_on_accent(style: &Style, count: usize) -> Stack {
    Stack::new(style)
        .fixed()
        .align(crate::Align::Center)
        .justify(crate::Justify::Center)
        .min_width(Length::CONTROL_SMALL)
        .height(Length::scaled(18.0))
        .padding_on(crate::Sides::HORIZONTAL, Space::scaled(5.0))
        .radius(Radius::SM)
        .background(Paint::AccentForeground)
        .text_paint(style.theme.accent)
        .text_style(TextStyle::COMPACT.weight(FontWeight::SEMIBOLD))
        .child(count.to_string())
}

pub fn compact_tag(style: &Style, label: impl Into<SharedString>) -> Stack {
    Stack::block(style)
        .fixed()
        .no_wrap()
        .padding_on(crate::Sides::HORIZONTAL, Space::S2)
        .padding_on(crate::Sides::VERTICAL, Space::scaled(1.0))
        .radius(Radius::SM)
        .background(Paint::Surface)
        .text_style(TextStyle::MICRO.weight(FontWeight::SEMIBOLD))
        .child(label.into())
}

#[derive(Debug)]
#[must_use]
pub struct Checkbox<'a> {
    style: &'a Style,
    id: ElementId,
    name: &'a str,
    state: Toggled,
    enabled: bool,
}

impl<'a> Checkbox<'a> {
    pub fn new(style: &'a Style, id: impl Into<ElementId>, name: &'a str, checked: bool) -> Self {
        Self {
            style,
            id: id.into(),
            name,
            state: toggled(checked),
            enabled: true,
        }
    }

    pub fn mixed(mut self, mixed: bool) -> Self {
        if mixed && self.state == Toggled::False {
            self.state = Toggled::Mixed;
        }
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn on_activate(
        self,
        on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let Self {
            style,
            id,
            name,
            state,
            enabled,
        } = self;
        let selector = id.to_string();
        let group = SharedString::from(selector.clone());
        let mark = checkbox_mark(style, state, enabled.then(|| group.clone()));
        let element = h_flex()
            .id(id)
            .group(group)
            .role(Role::CheckBox)
            .accessibility_id(selector.clone())
            .aria_label(name.to_owned())
            .aria_toggled(state)
            .aria_disabled(!enabled)
            .flex_none()
            .justify_center()
            .rounded(style.metrics.radius_sm())
            .when(!enabled, |control| control.opacity(DISABLED))
            .when(enabled, |control| {
                control
                    .cursor_pointer()
                    .focus_visible(|focus| focus.shadow(detached_focus_ring(style)))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            })
            .child(mark);
        Stack::from_element(style, element)
            .test_selector(|| selector)
            .when(enabled, |control| control.on_activate(on_click))
    }
}

pub(crate) fn checkbox_mark(
    style: &Style,
    state: Toggled,
    group: Option<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    let Style { theme, metrics } = style;
    let on = state != Toggled::False;
    let fill = if on { theme.accent } else { field_fill(theme) };
    let edge = if on {
        theme.accent
    } else {
        theme.control_edge()
    };
    h_flex()
        .id("mark")
        .flex_none()
        .justify_center()
        .size(metrics.scaled(16.0))
        .rounded(metrics.scaled(3.0))
        .bg(fill)
        .border_1()
        .border_color(edge)
        .when_some(group, |mark, group| {
            mark.group_hover(group.clone(), |hover| {
                hover.border_color(edge.blend(theme.fg_alpha(0.35)))
            })
            .group_active(group, |active| active.bg(fill.blend(pressed(theme))))
        })
        .when(on, |mark| {
            mark.child(IconGlyph::new(
                if state == Toggled::Mixed {
                    Icon::Minus
                } else {
                    Icon::Check
                },
                metrics.icon_sm(),
                theme.accent_foreground,
            ))
        })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonKind {
    Primary,
    #[default]
    Secondary,
    Danger,
    RowDanger,
    Outlined,
    Ghost,
    Link,
    Recorder {
        recording: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Button<'a, Target = ()> {
    target: Target,
    kind: ButtonKind,
    size: ControlSize,
    label: &'a str,
    alternate_label: Option<&'a str>,
    name: Option<&'a str>,
    icon: Option<Icon>,
    enabled: bool,
}

impl<'a> Button<'a> {
    pub fn target(
        self,
        style: &'a Style,
        id: impl Into<ElementId>,
    ) -> Button<'a, ButtonTarget<'a>> {
        Button {
            label: self.label,
            alternate_label: self.alternate_label,
            name: self.name,
            icon: self.icon,
            kind: self.kind,
            size: self.size,
            enabled: self.enabled,
            target: Button::new(style, id, self.label).target,
        }
    }

    pub fn primary(label: &'a str) -> Self {
        Self::config(ButtonKind::Primary, label)
    }

    pub fn secondary(label: &'a str) -> Self {
        Self::config(ButtonKind::Secondary, label)
    }

    pub fn danger(label: &'a str) -> Self {
        Self::config(ButtonKind::Danger, label)
    }

    pub fn row_danger(label: &'a str) -> Self {
        Self::config(ButtonKind::RowDanger, label)
    }

    fn config(kind: ButtonKind, label: &'a str) -> Self {
        Self {
            target: (),
            kind,
            label,
            alternate_label: None,
            name: None,
            icon: None,
            size: ControlSize::Medium,
            enabled: true,
        }
    }
}

impl<'a, Target> Button<'a, Target> {
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub fn named(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[must_use]
pub struct ButtonTarget<'a> {
    style: &'a Style,
    id: ElementId,
    preserve_focus: bool,
    selector: Option<String>,
}

impl std::fmt::Debug for ButtonTarget<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ButtonTarget")
            .field("id", &self.id)
            .field("metrics", &self.style.metrics)
            .finish_non_exhaustive()
    }
}

impl<'a> Button<'a, ButtonTarget<'a>> {
    pub fn new(style: &'a Style, id: impl Into<ElementId>, label: &'a str) -> Self {
        Self {
            target: ButtonTarget {
                style,
                id: id.into(),
                preserve_focus: false,
                selector: None,
            },
            kind: ButtonKind::Secondary,
            label,
            alternate_label: None,
            name: None,
            icon: None,
            size: ControlSize::Medium,
            enabled: true,
        }
    }

    pub fn recorder(
        style: &'a Style,
        id: impl Into<ElementId>,
        idle: &'a str,
        active: &'a str,
        recording: bool,
    ) -> Self {
        let (label, alternate) = if recording {
            (active, idle)
        } else {
            (idle, active)
        };
        let mut button = Self::new(style, id, label).kind(ButtonKind::Recorder { recording });
        button.alternate_label = Some(alternate);
        button
    }

    #[must_use]
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    #[must_use]
    pub fn preserve_focus(mut self) -> Self {
        self.target.preserve_focus = true;
        self
    }

    #[must_use]
    pub fn test_selector(mut self, selector: impl FnOnce() -> String) -> Self {
        self.target.selector =
            cfg!(all(debug_assertions, any(test, feature = "test-support"))).then(selector);
        self
    }

    pub fn on_activate(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let enabled = self.enabled;
        self.surface()
            .when(enabled, |button| button.on_activate(handler))
    }

    pub(crate) fn surface(self) -> Stack<Identified> {
        let style = self.target.style;
        let element = button_surface(style, self.target.id.clone(), &self);
        Stack::from_element(style, element)
            .when_some(self.target.selector, |button, selector| {
                button.test_selector(|| selector)
            })
            .when(self.target.preserve_focus, |button| {
                button.on_press(MouseButton::Left, |_, window, _| window.prevent_default())
            })
    }
}

pub(crate) fn button(
    style: &Style,
    id: &str,
    button: Button,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    button_surface(style, format!("settings-button-{id}").into(), &button)
        .when(button.enabled, |element| {
            element.button_interaction(on_click)
        })
}

fn button_surface(
    style: &Style,
    id: ElementId,
    button: &Button<'_, impl Sized>,
) -> gpui::Stateful<gpui::Div> {
    let accessibility_id = id.to_string();
    let theme = &style.theme;
    let size = button.size;
    let colors = ButtonColors::new(theme, button.kind);
    let text = size.text().weight(FontWeight::MEDIUM).paint(colors.label);
    let square = button.label.is_empty() && button.icon.is_some();
    h_flex()
        .id(id)
        .justify_center()
        .role(Role::Button)
        .accessibility_id(accessibility_id)
        .aria_label(button.name.unwrap_or(button.label).to_owned())
        .aria_disabled(!button.enabled)
        .flex_none()
        .gap(style.space(size.gap()))
        .min_w(px(0.0))
        .h(style.length(size.height()))
        .map(|row| {
            if square {
                return row.w(style.length(size.height()));
            }
            let row = row.px(style.space(size.padding()));
            match button.kind {
                ButtonKind::Recorder { recording } => row
                    .aria_toggled(toggled(recording))
                    .when(size == ControlSize::Medium, |row| {
                        row.min_w(style.metrics.scaled(144.0))
                    }),
                ButtonKind::Link => row.underline().flex_row_reverse(),
                _ => row,
            }
        })
        .rounded(style.radius(size.radius()))
        .bg(colors.fill)
        .border(style.border_width(BorderWidth::Hairline))
        .border_color(colors.edge)
        .map(|element| style.apply_text(element, text))
        .when(!button.enabled, |element| element.opacity(DISABLED))
        .when(button.enabled, |element| {
            element
                .cursor_pointer()
                .when(colors.raised, |row| {
                    row.shadow(lift(theme.fg_alpha(0.06), px(0.0)))
                })
                .when(button.kind == ButtonKind::Outlined, |row| {
                    row.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                })
                .hover(|hover| {
                    let hover = hover.bg(colors.hover);
                    match button.kind {
                        ButtonKind::Outlined | ButtonKind::Ghost => hover.text_color(theme.fg),
                        ButtonKind::Recorder { recording: false } => {
                            hover.border_color(colors.edge.blend(theme.fg_alpha(0.18)))
                        }
                        _ => hover,
                    }
                })
                .active(|active| {
                    active
                        .bg(colors.pressed)
                        .border_color(colors.edge.blend(theme.fg_alpha(0.18)))
                })
                .focus_visible(|focus| {
                    if matches!(button.kind, ButtonKind::Recorder { .. }) {
                        focus.border_color(theme.focus())
                    } else if button.kind == ButtonKind::Primary {
                        focus.shadow(detached_focus_ring(style))
                    } else {
                        focus.shadow(focus_ring(style, colors.fill.a < 1.0))
                    }
                })
        })
        .when_some(button.icon, |element, icon| {
            element.child(IconGlyph::new(icon, style.length(size.icon()), colors.icon))
        })
        .when(!button.label.is_empty(), |element| {
            let label = div()
                .min_w(px(0.0))
                .truncate()
                .child(SharedString::from(button.label.to_owned()));
            if let Some(alternate) = button
                .alternate_label
                .filter(|_| size == ControlSize::Medium)
            {
                element.child(
                    crate::Layer::new(style)
                        .justify(crate::Justify::Center)
                        .align(crate::Align::Center)
                        .child(
                            div()
                                .invisible()
                                .whitespace_nowrap()
                                .child(alternate.to_owned()),
                        )
                        .child(label),
                )
            } else {
                element.child(label)
            }
        })
}

#[derive(Debug)]
#[must_use]
pub struct IconButton {
    button: Stack<Identified>,
    enabled: bool,
}

impl IntoElement for IconButton {
    type Element = Stack<Identified>;

    fn into_element(self) -> Self::Element {
        self.button
    }
}

#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct Glyph {
    icon: Icon,
    size: Length,
    color: Paint,
    hover: Paint,
    selected: Option<Paint>,
    enabled: bool,
}

impl Glyph {
    pub fn new(icon: Icon, size: impl Into<Length>) -> Self {
        Self {
            icon,
            size: size.into(),
            color: Paint::FgMuted,
            hover: Paint::Fg,
            selected: None,
            enabled: true,
        }
    }

    pub fn selected(mut self, fill: Option<impl Into<Paint>>) -> Self {
        self.selected = fill.map(Into::into);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn colors(mut self, normal: impl Into<Paint>, hover: impl Into<Paint>) -> Self {
        self.color = normal.into();
        self.hover = hover.into();
        self
    }
}

pub(crate) fn ghost_surface(
    style: &Style,
    button: gpui::Stateful<gpui::Div>,
    radius: Radius,
    selected: Option<Hsla>,
) -> gpui::Stateful<gpui::Div> {
    let theme = &style.theme;
    state_surface(style, button, radius, selected, theme.hover, pressed(theme))
}

pub(crate) fn state_surface(
    style: &Style,
    button: gpui::Stateful<gpui::Div>,
    radius: Radius,
    base: Option<Hsla>,
    hover: Hsla,
    pressed: Hsla,
) -> gpui::Stateful<gpui::Div> {
    let overlay = |color| base.map_or(color, |fill| layered(fill, color));
    interactive_surface(style, button, radius)
        .when_some(base, Styled::bg)
        .hover(|surface| surface.bg(overlay(hover)).text_color(style.theme.fg))
        .active(|active| active.bg(overlay(pressed)))
}

pub(crate) fn layered(base: Hsla, over: Hsla) -> Hsla {
    let (base, over) = (Rgba::from(base), Rgba::from(over));
    let kept = base.a * (1.0 - over.a);
    let alpha = over.a + kept;
    if alpha <= 0.0 {
        return over.into();
    }
    let mix = |base: f32, over_channel: f32| (over_channel * over.a + base * kept) / alpha;
    Rgba {
        r: mix(base.r, over.r),
        g: mix(base.g, over.g),
        b: mix(base.b, over.b),
        a: alpha,
    }
    .into()
}

pub(crate) fn choice_surface(
    style: &Style,
    button: gpui::Stateful<gpui::Div>,
    radius: Radius,
    selected: bool,
    hover: Hsla,
    current: Hsla,
) -> gpui::Stateful<gpui::Div> {
    interactive_surface(style, button, radius)
        .when(selected, |button| button.bg(current))
        .when(!selected, |button| {
            button
                .hover(|button| button.bg(hover))
                .active(|button| button.bg(current))
        })
}

pub(crate) fn interactive_surface(
    style: &Style,
    button: gpui::Stateful<gpui::Div>,
    radius: Radius,
) -> gpui::Stateful<gpui::Div> {
    button
        .rounded(style.radius(radius))
        .cursor_pointer()
        .focus_visible(|focus| focus.shadow(focus_ring(style, true)))
}

impl IconButton {
    pub fn toolbar(
        style: &Style,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        icon: Icon,
    ) -> Stack<Identified> {
        crate::bars::bar_button(
            style,
            id,
            name,
            crate::bars::BarState::Rest,
            |size, color| IconGlyph::new(icon, size, color),
        )
    }

    pub fn glyph(
        style: &Style,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        glyph: Glyph,
        size: impl Into<Length>,
        shortcut: Option<SharedString>,
    ) -> Self {
        let size = size.into();
        let radius = if size == ControlSize::Medium.height() || size == ControlSize::Large.height()
        {
            Radius::MD
        } else {
            Radius::SM
        };
        let button = crate::components::IconButton::new(
            id,
            name,
            glyph.icon,
            style.length(glyph.size),
            style.length(size),
            style.paint(glyph.color),
            style.paint(glyph.hover),
        )
        .tooltip(&style.theme)
        .shortcut(shortcut);
        let button = Stack::from_element(
            style,
            button.into_button(
                style,
                radius,
                glyph.enabled,
                glyph.selected.map(|paint| style.paint(paint)),
            ),
        );
        Self {
            button,
            enabled: glyph.enabled,
        }
    }

    pub fn compact(
        style: &Style,
        id: impl Into<ElementId>,
        tooltip: impl Into<SharedString>,
        icon: Icon,
        color: impl Into<Paint>,
    ) -> Stack<Identified> {
        Self::glyph(
            style,
            id,
            tooltip,
            Glyph::new(icon, ControlSize::ExtraSmall.icon()).colors(color, Paint::Fg),
            ControlSize::ExtraSmall.height(),
            None,
        )
        .into_element()
    }

    pub fn new(
        style: &Style,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        icon: Icon,
    ) -> Self {
        let button = crate::components::IconButton::new(
            id,
            name,
            icon,
            style.length(ControlSize::ExtraSmall.icon()),
            style.length(ControlSize::ExtraSmall.height()),
            style.theme.fg_muted,
            style.theme.fg,
        );
        Self {
            button: Stack::from_element(
                style,
                button.into_button(style, ControlSize::ExtraSmall.radius(), true, None),
            ),
            enabled: true,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.button = self.button.label(label);
        self
    }

    pub fn accessibility_id(mut self, id: impl Into<SharedString>) -> Self {
        self.button = self.button.accessibility_id(id);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.button = self.button.expanded(expanded);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.button = self.button.selected(selected);
        self
    }

    pub fn on_accessible_click(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        self.button
            .when(self.enabled, |button| button.on_accessible_click(handler))
    }

    pub fn on_activate(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        self.button
            .when(self.enabled, |button| button.on_activate(handler))
    }
}

#[derive(Debug)]
#[must_use]
pub struct PickerTrigger<'a> {
    style: &'a Style,
    id: &'a str,
    name: &'a str,
    label: &'a str,
    width: Option<Pixels>,
    size: ControlSize,
    open: bool,
    placeholder: bool,
}

impl<'a> PickerTrigger<'a> {
    pub fn new(style: &'a Style, id: &'a str, name: &'a str, label: &'a str) -> Self {
        Self {
            style,
            id,
            name,
            label,
            width: None,
            size: ControlSize::Medium,
            open: false,
            placeholder: false,
        }
    }

    pub fn width(mut self, width: Option<Pixels>) -> Self {
        self.width = width;
        self
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn placeholder(mut self, placeholder: bool) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn on_toggle(
        self,
        on_toggle: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let Self {
            style,
            id,
            name,
            label,
            width,
            size,
            open,
            placeholder,
        } = self;
        let Style { theme, metrics } = style;
        let highlight = theme.focus();
        let id = SharedString::from(format!("settings-picker-{id}"));
        let field = crate::accessibility::value(
            h_flex()
                .id(id.clone())
                .accessibility_id(id.to_string())
                .debug_selector(move || id.to_string())
                .role(Role::ComboBox)
                .aria_label(name.to_owned())
                .aria_expanded(open),
            label.to_owned(),
        );
        let hovered = field_fill(theme).blend(theme.hover);
        let field = field_surface(field, style, size, open, false, Some(hovered))
            .when(open, |field| field.bg(hovered))
            .justify_between()
            .gap(metrics.spacing3())
            .min_w(px(0.0))
            .map(|field| match width {
                Some(width) => field.flex_none().w(width),
                None => field.w_full(),
            })
            .h(style.length(size.height()))
            .cursor_pointer()
            .active(|active| active.bg(field_fill(theme).blend(pressed(theme))))
            .focus_visible(|focus| focus.border_color(highlight))
            .child(
                style
                    .apply_text(div(), size.text())
                    .flex_grow(1.)
                    .min_w(px(0.0))
                    .truncate()
                    .text_color(if placeholder {
                        theme.fg_muted
                    } else {
                        theme.fg
                    })
                    .child(SharedString::from(label.to_owned())),
            )
            .child(IconGlyph::new(
                Icon::ChevronsUpDown,
                style.length(size.icon()),
                if open { highlight } else { theme.fg_muted },
            ))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Stack::from_element(style, field).on_activate(on_toggle)
    }
}

pub fn segmented(
    style: &Style,
    size: ControlSize,
    id: &str,
    name: &str,
    choices: &[Choice],
    selected: &str,
    on_select: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    segments(style, size, id, name, choices, selected, false, on_select)
}

pub fn segmented_fill(
    style: &Style,
    size: ControlSize,
    id: &str,
    name: &str,
    choices: &[Choice],
    selected: &str,
    on_select: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    segments(style, size, id, name, choices, selected, true, on_select)
}

#[allow(clippy::too_many_arguments, reason = "Shared by both segmented widths")]
fn segments(
    style: &Style,
    size: ControlSize,
    id: &str,
    name: &str,
    choices: &[Choice],
    selected: &str,
    fill: bool,
    on_select: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    let Style { theme, metrics } = style;
    let handler = Rc::new(on_select);
    let compact = size == ControlSize::Small;
    let selected_fill = appearance::button_fill(theme);
    let edge = theme.border_solid().blend(theme.fg_alpha(0.08));
    let mut group = h_flex()
        .id(SharedString::from(format!("settings-segmented-{id}")))
        .role(Role::RadioGroup)
        .accessibility_id(format!("settings-segmented-{id}"))
        .aria_label(name.to_owned())
        .flex_row()
        .flex_none()
        .h(style.length(size.height()))
        .gap(metrics.spacing1())
        .p(metrics.spacing1())
        .rounded(metrics.radius_md())
        .bg(theme.sunken())
        .border_1()
        .border_color(theme.border);

    for choice in choices {
        let is_selected = choice.value == selected;
        let handler = handler.clone();
        let value = SharedString::from(choice.value.clone());
        group = group.child(
            h_flex()
                .id(SharedString::from(format!(
                    "settings-segment-{id}-{}",
                    choice.value
                )))
                .role(Role::RadioButton)
                .accessibility_id(format!("settings-segment-{id}-{}", choice.value))
                .aria_label(choice.label.clone())
                .aria_toggled(toggled(is_selected))
                .aria_disabled(!choice.enabled)
                .debug_selector({
                    let selector = format!("settings-segment-{id}-{}", choice.value);
                    move || selector.clone()
                })
                .flex_none()
                .when(fill, Styled::flex_1)
                .justify_center()
                .h_full()
                .px(if compact {
                    metrics.spacing3()
                } else {
                    metrics.spacing4()
                })
                .rounded(metrics.radius_sm())
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(if compact {
                    metrics.font_body()
                } else {
                    metrics.font_emphasis()
                })
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.fg_muted)
                .when(is_selected, |element| {
                    element
                        .text_color(theme.fg)
                        .bg(selected_fill)
                        .border_color(edge)
                        .shadow(lift(theme.fg_alpha(0.08), px(0.0)))
                })
                .when(!choice.enabled, |element| element.opacity(DISABLED))
                .when(choice.enabled, |element| {
                    element
                        .cursor_pointer()
                        .when(!is_selected, |element| {
                            element
                                .hover(|hover| hover.bg(theme.hover).text_color(theme.fg))
                                .active(|active| active.bg(selected_fill))
                        })
                        .focus_visible(|focus| {
                            focus
                                .border_color(theme.focus())
                                .shadow(focus_ring(style, true))
                        })
                        .button_interaction(move |_, window, cx| {
                            if !is_selected {
                                handler(&value, window, cx);
                            }
                        })
                })
                .child(SharedString::from(choice.label.clone())),
        );
    }

    Stack::from_element(style, group)
}

#[derive(Clone, Debug, Default)]
pub struct SliderDrag(pub(crate) Rc<crate::drag::GrabState<Bounds<Pixels>>>);

impl SliderDrag {
    pub fn start(&self, grab: &Grab) -> f32 {
        self.0.set(Some(grab.bounds));
        fraction_at(grab.bounds, grab.position)
    }

    pub fn cancel(&self) {
        self.0.set(None);
    }

    pub(crate) fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.read(|bounds| *bounds)
    }
}

#[derive(Debug)]
pub struct Grab {
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
}

pub fn fraction_at(bounds: Bounds<Pixels>, position: Point<Pixels>) -> f32 {
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    (f32::from(position.x - bounds.origin.x) / width).clamp(0.0, 1.0)
}

const SLIDER_STEP: f32 = 0.05;

pub fn slider(
    style: &Style,
    id: &str,
    name: &str,
    value: f32,
    range: (f32, f32),
    on_grab: impl Fn(&Grab, &mut Window, &mut App) + 'static,
    on_step: impl Fn(&f32, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    let Style { theme, metrics } = style;
    let span = (range.1 - range.0).max(f32::EPSILON);
    let fraction = ((value - range.0) / span).clamp(0.0, 1.0);
    let track: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let recorder = track.clone();
    let knob = metrics.icon_md();
    let rail = metrics.spacing2();
    let group = SharedString::from(format!("settings-slider-{id}"));
    let fill = emphasis(theme, theme.accent, theme.sunken());
    let on_step = Rc::new(on_step);
    let on_decrement = on_step.clone();
    let step = span * SLIDER_STEP;
    let (min, max) = range;

    let control = h_flex()
        .id(group.clone())
        .group(group.clone())
        .role(Role::Slider)
        .accessibility_id(format!("settings-slider-{id}"))
        .aria_label(name.to_owned())
        .aria_numeric_value(f64::from(value))
        .aria_min_numeric_value(f64::from(min))
        .aria_max_numeric_value(f64::from(max))
        .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
            on_step(&(value + step).min(max), window, cx);
        })
        .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
            on_decrement(&(value - step).max(min), window, cx);
        })
        .relative()
        .flex_none()
        .w(metrics.scaled(SLIDER_WIDTH))
        .h(style.length(ControlSize::Medium.height()))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .h(rail)
                .rounded_full()
                .bg(theme.bg.blend(theme.fg_alpha(0.20))),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w(relative(fraction))
                .h(rail)
                .rounded_full()
                .bg(fill),
        )
        .child(
            div()
                .id("thumb")
                .absolute()
                .left(relative(fraction))
                .ml(-knob * fraction)
                .size(knob)
                .rounded_full()
                .bg(if theme.bg.l >= 0.5 {
                    theme.bg
                } else {
                    theme.fg
                })
                .border_1()
                .border_color(fill)
                .shadow(lift(theme.backdrop, metrics.spacing1()))
                .group_hover(group.clone(), |hover| {
                    hover.shadow(slider_hover_ring(style, fill))
                })
                .group_active(group, |active| active.shadow(focus_ring(style, false))),
        )
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                let Some(bounds) = track.get() else {
                    return;
                };
                on_grab(
                    &Grab {
                        bounds,
                        position: event.position,
                    },
                    window,
                    cx,
                );
            },
        );
    Stack::<Identified>::from_element(style, control)
        .gesture(move |_, bounds, _| recorder.set(Some(bounds)))
}

#[derive(Debug)]
enum FieldKind {
    SingleLine,
    Search,
    Area(Option<Pixels>),
}

pub fn text_area(
    style: &Style,
    id: &str,
    input: &Entity<TextInput>,
    inner_height: Option<Pixels>,
) -> TextField {
    TextField {
        id: format!("settings-area-{id}").into(),
        kind: FieldKind::Area(inner_height),
        ..TextField::new(style, id, input)
    }
}

pub fn search(style: &Style, id: &'static str, input: &Entity<TextInput>) -> TextField {
    TextField {
        id: id.into(),
        kind: FieldKind::Search,
        ..TextField::new(style, id, input)
    }
}

pub fn text_field(
    style: &Style,
    id: &str,
    input: &Entity<TextInput>,
    width: Option<f32>,
) -> AnyElement {
    TextField::new(style, id, input)
        .width(width.map(|width| style.metrics.scaled(width)))
        .into_any_element()
}

#[derive(Debug, IntoElement)]
#[must_use]
pub struct TextField {
    style: Style,
    id: SharedString,
    input: Entity<TextInput>,
    kind: FieldKind,
    width: Option<Pixels>,
    size: ControlSize,
    invalid: bool,
}

impl TextField {
    pub fn new(style: &Style, id: &str, input: &Entity<TextInput>) -> Self {
        Self {
            style: style.clone(),
            id: format!("settings-field-{id}").into(),
            input: input.clone(),
            kind: FieldKind::SingleLine,
            width: None,
            size: ControlSize::Medium,
            invalid: false,
        }
    }

    pub fn width(mut self, width: impl Into<Option<Pixels>>) -> Self {
        self.width = width.into();
        self
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            style,
            id,
            input,
            kind,
            width,
            size,
            invalid,
        } = self;
        let input_style = size.input_style(&style);
        if input.read(cx).style() != input_style {
            input.update(cx, |input, cx| input.set_style(input_style, cx));
        }
        let focus = input.focus_handle(cx);
        let container = if matches!(kind, FieldKind::Area(_)) {
            v_flex()
        } else {
            h_flex()
        };
        let field = field_surface(
            container
                .id(id.clone())
                .debug_selector(move || id.to_string()),
            &style,
            size,
            focus.is_focused(window),
            invalid,
            None,
        );
        if let FieldKind::Area(height) = kind {
            return field
                .min_h(px(0.0))
                .py(style.space(Space::S3))
                .map(|field| match height {
                    Some(height) => field.flex_none().h(height + px(2.0)),
                    None => field.flex_grow(1.),
                })
                .child(input);
        }
        let height = style.length(size.height());
        field
            .h(height)
            .min_h(height)
            .max_h(height)
            .map(|element| match width {
                Some(width) => element.flex_none().w(width),
                None => element.flex_grow(1.).min_w(px(0.0)),
            })
            .when(matches!(kind, FieldKind::Search), |field| {
                field.gap(style.space(Space::S3)).child(IconGlyph::new(
                    Icon::Search,
                    style.metrics.icon_md(),
                    style.theme.fg_muted,
                ))
            })
            .when(matches!(kind, FieldKind::SingleLine), |field| {
                field.on_mouse_down_out(move |_, window, cx| {
                    let focus = focus.clone();
                    window.defer(cx, move |window, cx| {
                        if focus.is_focused(window) {
                            window.blur(cx);
                        }
                    });
                })
            })
            .child(crate::text_input::growing_input(&input))
            .when(!matches!(kind, FieldKind::Area(_)), |field| {
                field.child(reveal_frame(style.space(Space::S2)))
            })
    }
}

fn reveal_frame(margin: Pixels) -> impl IntoElement {
    gpui::canvas(
        move |frame, window, _| {
            if let Some(target) = window.take_autoscroll() {
                window.request_autoscroll(if frame.intersects(&target) {
                    frame.dilate(margin).union(&target)
                } else {
                    target
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts;
    use crate::text_input::InputStyle;
    use crate::theme::{ColorScheme, Metrics, Theme};
    use gpui::{AppContext as _, Context, Render, TestAppContext};
    use std::cell::RefCell;

    struct Buttons {
        theme: Rc<Theme>,
        enabled: bool,
        pressed: Rc<RefCell<Vec<ButtonKind>>>,
    }

    impl Render for Buttons {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let metrics = Metrics::new(1.0);
            let style = &Style::new(self.theme.clone(), metrics);
            let kinds = [
                Button::primary("Save"),
                Button::secondary("Cancel"),
                Button::danger("Delete"),
                Button::config(ButtonKind::Ghost, "Skip"),
                Button::config(ButtonKind::Link, "Details"),
                Button::config(ButtonKind::Recorder { recording: false }, "Shortcut"),
            ];
            let pressed = self.pressed.clone();
            let outlined = Button::new(style, "browse", "Browse")
                .kind(ButtonKind::Outlined)
                .enabled(self.enabled)
                .on_activate(move |_, _, _| pressed.borrow_mut().push(ButtonKind::Outlined));
            div()
                .children(kinds.into_iter().map(|kind| {
                    let pressed = self.pressed.clone();
                    let label = kind.label;
                    let kind = kind.enabled(self.enabled);
                    button(style, label, kind, move |_, _, _| {
                        pressed.borrow_mut().push(kind.kind);
                    })
                }))
                .child(outlined)
        }
    }

    struct LongForm {
        style: Style,
        input: Entity<TextInput>,
    }

    impl Render for LongForm {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            crate::Scroll::new(&self.style, "form")
                .width(px(200.0))
                .height(px(80.0))
                .test_selector(|| "form".into())
                .child(Stack::new(&self.style).height(px(300.0)).shrink(0.0))
                .child(TextField::new(&self.style, "below", &self.input))
        }
    }

    fn reveals_whole_frame(focused_when_shown: bool, cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|window, cx| {
            let theme = Theme::from_scheme(&ColorScheme::default());
            let metrics = Metrics::new(1.0);
            let input = cx.new(|cx| TextInput::new(InputStyle::field(&theme, &metrics), cx));
            if focused_when_shown {
                window.focus(&input.focus_handle(cx), cx);
            }
            LongForm {
                style: Style::new(Rc::new(theme), metrics),
                input,
            }
        });
        cx.run_until_parked();
        if !focused_when_shown {
            let focus = view.read_with(cx, |form, cx| form.input.focus_handle(cx));
            cx.update(|window, cx| window.focus(&focus, cx));
        }
        for _ in 0..2 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
        let region = cx.debug_bounds("form").expect("form");
        let field = cx.debug_bounds("settings-field-below").expect("field");
        assert!(
            field.top() >= region.top() && field.bottom() <= region.bottom(),
            "{field:?} is not inside {region:?}"
        );
    }

    #[gpui::test]
    fn focusing_a_field_below_the_fold_reveals_its_whole_frame(cx: &mut TestAppContext) {
        reveals_whole_frame(false, cx);
    }

    #[gpui::test]
    fn a_field_focused_when_shown_below_the_fold_reveals_its_whole_frame(cx: &mut TestAppContext) {
        reveals_whole_frame(true, cx);
    }

    fn press_each_from_the_keyboard(enabled: bool, cx: &mut TestAppContext) -> Vec<ButtonKind> {
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let buttons = pressed.clone();
        cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
        let (_, cx) = cx.add_window_view(move |_, _| Buttons {
            theme: Theme::from_scheme(&ColorScheme::default()).into(),
            enabled,
            pressed: buttons,
        });
        cx.run_until_parked();
        for _ in 0..7 {
            cx.update(Window::focus_next);
            cx.simulate_keystrokes("enter");
        }
        pressed.take()
    }

    fn node_of(element: &impl gpui::Element) -> (Option<Role>, gpui::accesskit::Node) {
        let mut node = gpui::accesskit::Node::new(Role::Unknown);
        element.write_a11y_info(&mut node);
        (element.a11y_role(), node)
    }

    #[gpui::test]
    fn button_identity_survives_disabling_while_accessible_activation_stops(
        cx: &mut TestAppContext,
    ) {
        cx.update(|_| {
            let style = Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            );
            let id = ElementId::from(("operation", 7usize));
            let author_id = id.to_string();
            for enabled in [true, false] {
                let button = Button::new(&style, id.clone(), "Run")
                    .enabled(enabled)
                    .on_activate(|_, _, _| {});
                let icon = || {
                    IconButton::glyph(
                        &style,
                        id.clone(),
                        "Run",
                        Glyph::new(Icon::Plus, ControlSize::Small.icon()).enabled(enabled),
                        ControlSize::Small.height(),
                        None,
                    )
                };
                for control in [
                    button,
                    icon().on_activate(|_, _, _| {}),
                    icon().on_accessible_click(|_, _, _| {}),
                ] {
                    let (_, node) = node_of(&control);
                    assert_eq!(node.author_id(), Some(author_id.as_str()));
                    assert_eq!(node.is_disabled(), !enabled);
                    assert_eq!(node.supports_action(AccessibleAction::Click), enabled);
                }
            }
        });
    }

    #[gpui::test]
    fn a_button_publishes_its_label_or_the_name_given_for_an_icon(cx: &mut TestAppContext) {
        cx.update(|_| {
            let theme = Theme::from_scheme(&ColorScheme::default());
            let metrics = Metrics::new(1.0);
            let style = &Style::new(Rc::new(theme), metrics);
            let labelled = button(style, "save", Button::primary("Save"), |_, _, _| {});
            let (role, node) = node_of(&labelled);
            assert_eq!(role, Some(Role::Button));
            assert_eq!(node.label(), Some("Save"));
            assert_eq!(node.author_id(), Some("settings-button-save"));
            assert!(!node.is_disabled());

            let icon = button(
                style,
                "add",
                Button::secondary("").named("Add").enabled(false),
                |_, _, _| {},
            );
            let (_, node) = node_of(&icon);
            assert_eq!(node.label(), Some("Add"));
            assert!(node.is_disabled());
        });
    }

    #[gpui::test]
    fn mixed_checkboxes_keep_their_state_when_activation_is_disabled(cx: &mut TestAppContext) {
        cx.update(|_| {
            let style = Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            );
            for enabled in [true, false] {
                let control = Checkbox::new(&style, "all", "Select all", false)
                    .mixed(true)
                    .enabled(enabled)
                    .on_activate(|_, _, _| {});
                let (role, node) = node_of(&control);
                assert_eq!(role, Some(Role::CheckBox));
                assert_eq!(node.toggled(), Some(Toggled::Mixed));
                assert_eq!(node.is_disabled(), !enabled);
                assert_eq!(node.supports_action(AccessibleAction::Click), enabled);
            }
        });
    }

    #[gpui::test]
    fn a_toggle_publishes_its_value_and_disabled_state(cx: &mut TestAppContext) {
        cx.update(|_| {
            let theme = Theme::from_scheme(&ColorScheme::default());
            let metrics = Metrics::new(1.0);
            let style = &Style::new(Rc::new(theme), metrics);
            for enabled in [false, true] {
                for checked in [false, true] {
                    let control =
                        Switch::new(style, "settings-toggle-choice", "Use worktree", checked)
                            .enabled(enabled)
                            .on_activate(|_, _, _| {});
                    let (role, node) = node_of(&control);
                    assert_eq!(role, Some(Role::Switch));
                    assert_eq!(node.label(), Some("Use worktree"));
                    assert_eq!(node.is_disabled(), !enabled);
                    assert_eq!(node.toggled(), Some(toggled(checked)));
                    assert_eq!(node.supports_action(AccessibleAction::Click), enabled);
                }
            }
        });
    }

    #[gpui::test]
    #[cfg(debug_assertions)]
    #[allow(clippy::expect_used)]
    fn segments_report_only_changes_from_the_pointer_or_keyboard(cx: &mut TestAppContext) {
        struct Options {
            style: Style,
            selected: SharedString,
            changes: Vec<SharedString>,
        }

        impl Render for Options {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                segmented(
                    &self.style,
                    ControlSize::Medium,
                    "mode",
                    "Mode",
                    &[Choice::new("one", "One"), Choice::new("two", "Two")],
                    &self.selected,
                    cx.listener(|view, value: &SharedString, _, cx| {
                        view.selected = value.clone();
                        view.changes.push(value.clone());
                        cx.notify();
                    }),
                )
            }
        }

        cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
        let (view, cx) = cx.add_window_view(|_, _| Options {
            style: Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            ),
            selected: "one".into(),
            changes: Vec::new(),
        });
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(Window::focus_next);
            cx.simulate_keystrokes("space");
            cx.run_until_parked();
        }
        for _ in 0..2 {
            let target = cx
                .debug_bounds("settings-segment-mode-one")
                .expect("segment");
            cx.simulate_click(target.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        }
        view.read_with(cx, |view, _| assert_eq!(view.changes, ["two", "one"]));
    }

    #[gpui::test]
    #[cfg(debug_assertions)]
    #[allow(clippy::expect_used)]
    fn switches_skip_disabled_controls_and_activate_once_per_gesture(cx: &mut TestAppContext) {
        struct Switches {
            style: Style,
            changes: Vec<bool>,
        }

        impl Render for Switches {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                h_flex().children([false, true].map(|enabled| {
                    let id = if enabled { "available" } else { "locked" };
                    Switch::new(&self.style, id, id, false)
                        .enabled(enabled)
                        .on_activate(cx.listener(move |view, _, _, _| view.changes.push(enabled)))
                }))
            }
        }

        cx.update(|cx| shortcuts::register(shortcuts::defaults(), cx));
        let (view, cx) = cx.add_window_view(|_, _| Switches {
            style: Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            ),
            changes: Vec::new(),
        });
        cx.run_until_parked();
        cx.update(Window::focus_next);
        cx.simulate_keystrokes("space");
        view.read_with(cx, |view, _| assert_eq!(view.changes, [true]));
        for id in ["locked", "available"] {
            let bounds = cx.debug_bounds(id).expect("switch");
            cx.simulate_click(bounds.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        }
        view.read_with(cx, |view, _| assert_eq!(view.changes, [true, true]));
    }

    #[gpui::test]
    #[cfg(all(debug_assertions, feature = "test-support"))]
    #[allow(clippy::expect_used)]
    fn a_second_click_cancels_recording_without_moving_the_pointer(cx: &mut TestAppContext) {
        struct Recorder {
            style: Style,
            recording: bool,
        }

        impl Render for Recorder {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                h_flex().child(
                    Button::recorder(
                        &self.style,
                        "recorder",
                        "Record a keyboard shortcut for this command",
                        "Cancel",
                        self.recording,
                    )
                    .test_selector(|| "recorder".into())
                    .on_activate(cx.listener(|view, _, _, cx| {
                        view.recording = !view.recording;
                        cx.notify();
                    })),
                )
            }
        }

        let (view, cx) = cx.add_window_view(|_, _| Recorder {
            style: Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            ),
            recording: false,
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("recorder").expect("recorder");
        let pointer = gpui::point(bounds.right() - px(12.0), bounds.center().y);
        for recording in [true, false] {
            cx.simulate_click(pointer, gpui::Modifiers::none());
            cx.run_until_parked();
            view.read_with(cx, |view, _| assert_eq!(view.recording, recording));
        }
    }

    #[test]
    fn toggled_follows_the_value() {
        assert_eq!(toggled(true), Toggled::True);
        assert_eq!(toggled(false), Toggled::False);
    }

    #[gpui::test]
    fn every_kind_of_button_is_pressed_from_the_keyboard(cx: &mut TestAppContext) {
        assert_eq!(
            press_each_from_the_keyboard(true, cx),
            [
                ButtonKind::Primary,
                ButtonKind::Secondary,
                ButtonKind::Danger,
                ButtonKind::Ghost,
                ButtonKind::Link,
                ButtonKind::Recorder { recording: false },
                ButtonKind::Outlined
            ]
        );
    }

    #[gpui::test]
    fn a_disabled_button_cannot_be_pressed(cx: &mut TestAppContext) {
        assert_eq!(press_each_from_the_keyboard(false, cx), []);
    }
}

#[derive(Debug)]
#[must_use]
pub struct WindowDragArea(Stack<Identified>);

impl WindowDragArea {
    pub fn new(style: &Style, id: impl Into<ElementId>) -> Self {
        let id = id.into();
        let area = Stack::block(style)
            .id(id.clone())
            .test_selector(|| id.to_string());
        #[cfg(target_os = "linux")]
        let area = area.on_press(MouseButton::Right, |event, window, cx| {
            cx.stop_propagation();
            if window.window_controls().window_menu {
                window.show_window_menu(event.position);
            }
        });
        Self(area)
    }

    pub fn on_drag(
        self,
        begin: impl Fn(&crate::PressInfo, &mut Window, &mut App) + 'static,
        zoom: impl gpui::Action + Clone,
    ) -> Stack<Identified> {
        self.0
            .on_press(MouseButton::Left, move |event, window, cx| {
                cx.stop_propagation();
                if event.click_count == 1 {
                    begin(event, window, cx);
                }
            })
            .on_click(move |event, window, cx| {
                if event.click_count == 2 {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(zoom.clone()), cx);
                }
            })
    }
}
