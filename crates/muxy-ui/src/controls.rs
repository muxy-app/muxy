use crate::components::{ButtonInteraction, IconGlyph, h_flex, v_flex};
use crate::icon::Icon;
use crate::text_input::TextInput;
use crate::theme::{Theme, contrast_ratio};
use crate::{BorderWidth, ClickInfo, Identified, Radius, Space, Stack, TextStyle};
use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, ClickEvent, ElementId, Entity, Focusable,
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Pixels, Point, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, canvas,
    div, px,
};
use std::cell::Cell;
use std::rc::Rc;

pub const CONTROL_WIDTH: f32 = 210.0;
pub const SLIDER_WIDTH: f32 = 220.0;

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

const FOCUS_CONTRAST: f32 = 3.0;

fn legible(preferred: Hsla, fallback: Hsla, fill: Hsla) -> Hsla {
    let contrast = contrast_ratio(preferred, fill);
    if contrast >= FOCUS_CONTRAST || contrast >= contrast_ratio(fallback, fill) {
        preferred
    } else {
        fallback
    }
}

fn choice_focus(
    theme: &Theme,
    selected: bool,
) -> impl FnOnce(gpui::StyleRefinement) -> gpui::StyleRefinement {
    move |focus| {
        let (fill, border) = if selected {
            (theme.accent, theme.accent_foreground)
        } else {
            (theme.raised(), theme.accent)
        };
        focus.bg(fill).border_color(legible(border, theme.fg, fill))
    }
}

pub fn toggle(
    style: &Style,
    id: &str,
    name: &str,
    value: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let Style { theme, metrics } = style;
    let knob = div()
        .size(metrics.scaled(12.0))
        .flex_none()
        .rounded_full()
        .bg(if value {
            theme.accent_foreground
        } else {
            theme.fg_muted
        });

    h_flex()
        .id(SharedString::from(format!("settings-toggle-{id}")))
        .role(Role::Switch)
        .accessibility_id(format!("settings-toggle-{id}"))
        .aria_label(name.to_owned())
        .aria_toggled(toggled(value))
        .debug_selector({
            let selector = format!("settings-toggle-{id}");
            move || selector.clone()
        })
        .flex_row()
        .flex_none()
        .w(metrics.scaled(28.0))
        .h(metrics.scaled(16.0))
        .px(metrics.spacing1())
        .rounded_full()
        .cursor_pointer()
        .bg(if value { theme.accent } else { theme.surface })
        .border_1()
        .border_color(if value { theme.accent } else { theme.border })
        .when(value, Styled::justify_end)
        .child(knob)
        .focus(choice_focus(theme, value))
        .button_interaction(on_click)
}

fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

pub fn checkbox(
    style: &Style,
    id: &str,
    name: &str,
    checked: bool,
    mixed: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let Style { theme, metrics } = style;
    let on = checked || mixed;
    h_flex()
        .id(SharedString::from(format!("checkbox-{id}")))
        .role(Role::CheckBox)
        .accessibility_id(format!("checkbox-{id}"))
        .aria_label(name.to_owned())
        .aria_toggled(if mixed && !checked {
            Toggled::Mixed
        } else {
            toggled(checked)
        })
        .debug_selector({
            let selector = format!("checkbox-{id}");
            move || selector.clone()
        })
        .flex_none()
        .justify_center()
        .size(metrics.scaled(16.0))
        .rounded(metrics.radius_sm())
        .cursor_pointer()
        .bg(if on { theme.accent } else { theme.surface })
        .border_1()
        .border_color(if on {
            theme.accent
        } else {
            theme.border_solid()
        })
        .when(checked, |checkbox| {
            checkbox.child(IconGlyph::new(
                Icon::Check,
                metrics.icon_sm(),
                theme.accent_foreground,
            ))
        })
        .when(mixed && !checked, |checkbox| {
            checkbox.child(
                div()
                    .w(metrics.scaled(8.0))
                    .h(metrics.scaled(2.0))
                    .rounded_full()
                    .bg(theme.accent_foreground),
            )
        })
        .focus(choice_focus(theme, on))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .button_interaction(on_click)
        .into_any_element()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonKind {
    Primary,
    #[default]
    Secondary,
    Danger,
}

#[derive(Clone, Copy, Debug)]
pub struct Button<'a, Target = ()> {
    target: Target,
    kind: ButtonKind,
    label: &'a str,
    name: Option<&'a str>,
    icon: Option<Icon>,
    enabled: bool,
}

impl<'a> Button<'a> {
    pub fn primary(label: &'a str) -> Self {
        Self::config(ButtonKind::Primary, label)
    }

    pub fn secondary(label: &'a str) -> Self {
        Self::config(ButtonKind::Secondary, label)
    }

    pub fn danger(label: &'a str) -> Self {
        Self::config(ButtonKind::Danger, label)
    }

    fn config(kind: ButtonKind, label: &'a str) -> Self {
        Self {
            target: (),
            kind,
            label,
            name: None,
            icon: None,
            enabled: true,
        }
    }
}

impl<'a, Target> Button<'a, Target> {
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
            name: None,
            icon: None,
            enabled: true,
        }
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
        self.target.selector = cfg!(all(debug_assertions, feature = "test-support")).then(selector);
        self
    }

    pub fn on_activate(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let style = self.target.style;
        let element = button_surface(style, self.target.id.clone(), &self);
        Stack::from_element(style, element)
            .when_some(self.target.selector, |button, selector| {
                button.test_selector(|| selector)
            })
            .when(self.enabled, |button| button.on_activate(handler))
            .when(self.target.preserve_focus, |button| {
                button.on_press(MouseButton::Left, |_, window, _| window.prevent_default())
            })
    }
}

pub fn button(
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
    let Style { theme, metrics } = style;
    let (background, border, foreground, focus) = match button.kind {
        ButtonKind::Primary => (
            theme.accent,
            theme.accent,
            theme.accent_foreground,
            legible(theme.accent_foreground, theme.fg, theme.accent),
        ),
        ButtonKind::Secondary => (theme.surface, theme.border, theme.fg, theme.accent),
        ButtonKind::Danger => (theme.surface, theme.border, theme.danger, theme.danger),
    };
    let text = TextStyle::FOOTNOTE
        .weight(FontWeight::MEDIUM)
        .paint(foreground);
    h_flex()
        .id(id)
        .role(Role::Button)
        .accessibility_id(accessibility_id)
        .aria_label(button.name.unwrap_or(button.label).to_owned())
        .aria_disabled(!button.enabled)
        .flex_none()
        .justify_center()
        .gap(style.space(Space::S3))
        .min_w(px(0.0))
        .h(metrics.control_medium())
        .px(style.space(Space::S5))
        .rounded(style.radius(Radius::SM))
        .bg(background)
        .border(style.border_width(BorderWidth::Hairline))
        .border_color(border)
        .map(|element| style.apply_text(element, text))
        .when(!button.enabled, |element| element.opacity(0.4))
        .when(button.enabled, |element| {
            element
                .cursor_pointer()
                .map(|element| match button.kind {
                    ButtonKind::Primary => element.hover(|hover| hover.opacity(0.85)),
                    ButtonKind::Secondary | ButtonKind::Danger => {
                        element.hover(|hover| hover.bg(theme.hover))
                    }
                })
                .focus(|style| style.border_color(focus))
        })
        .when_some(button.icon, |element, icon| {
            element.child(IconGlyph::new(icon, metrics.font_footnote(), foreground))
        })
        .when(!button.label.is_empty(), |element| {
            element.child(
                div()
                    .min_w(px(0.0))
                    .truncate()
                    .child(SharedString::from(button.label.to_owned())),
            )
        })
}

#[derive(Debug)]
#[must_use]
pub struct IconButton(Stack<Identified>);

impl IconButton {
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
            style.metrics.icon_sm(),
            style.metrics.control_small(),
            style.theme.fg_dim,
            style.theme.fg,
        );
        Self(Stack::from_element(style, button.into_button()))
    }

    pub fn on_activate(
        self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        self.0.on_activate(handler)
    }
}

pub fn picker_trigger(
    style: &Style,
    id: &str,
    name: &str,
    label: &str,
    width: Option<f32>,
    open: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let Style { theme, metrics } = style;
    crate::accessibility::value(
        div()
            .id(SharedString::from(format!("settings-picker-{id}")))
            .role(Role::ComboBox)
            .accessibility_id(format!("settings-picker-{id}"))
            .aria_label(name.to_owned())
            .aria_expanded(open),
        label.to_owned(),
    )
    .flex()
    .flex_row()
    .items_center()
    .justify_between()
    .gap(metrics.spacing3())
    .map(|field| {
        if let Some(width) = width {
            field.w(metrics.scaled(width))
        } else {
            field.w_full()
        }
    })
    .h(metrics.control_medium())
    .px(metrics.spacing4())
    .rounded(metrics.radius_sm())
    .cursor_pointer()
    .bg(theme.surface)
    .border_1()
    .border_color(if open { theme.accent } else { theme.border })
    .hover(|hover| hover.bg(theme.hover))
    .child(
        div()
            .flex_grow(1.)
            .min_w(px(0.0))
            .truncate()
            .text_size(metrics.font_footnote())
            .text_color(theme.fg)
            .child(SharedString::from(label.to_owned())),
    )
    .child(IconGlyph::new(
        Icon::ChevronsUpDown,
        metrics.icon_xs(),
        theme.fg_muted,
    ))
    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .focus(|focus| focus.border_color(theme.accent))
    .button_interaction(on_toggle)
    .into_any_element()
}

pub fn segmented(
    style: &Style,
    id: &str,
    name: &str,
    choices: &[Choice],
    selected: &str,
    on_select: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let Style { theme, metrics } = style;
    let handler = Rc::new(on_select);
    let mut group = h_flex()
        .id(SharedString::from(format!("settings-segmented-{id}")))
        .role(Role::RadioGroup)
        .accessibility_id(format!("settings-segmented-{id}"))
        .aria_label(name.to_owned())
        .flex_row()
        .flex_none()
        .gap(px(1.0))
        .p(px(1.0))
        .rounded(metrics.radius_sm())
        .bg(theme.surface)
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
                .justify_center()
                .h(metrics.control_medium() - px(4.0))
                .px(metrics.spacing4())
                .rounded(metrics.radius_sm())
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(metrics.font_footnote())
                .font_weight(if is_selected {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if is_selected {
                    theme.accent_foreground
                } else {
                    theme.fg
                })
                .when(is_selected, |element| element.bg(theme.accent))
                .when(!choice.enabled, |element| element.opacity(0.4))
                .when(choice.enabled && !is_selected, |element| {
                    element
                        .cursor_pointer()
                        .hover(|hover| hover.bg(theme.hover))
                })
                .when(choice.enabled, |element| {
                    element
                        .focus(choice_focus(theme, is_selected))
                        .button_interaction(move |_, window, cx| handler(&value, window, cx))
                })
                .child(SharedString::from(choice.label.clone())),
        );
    }

    group.into_any_element()
}

#[derive(Debug)]
pub struct Grab {
    pub bounds: Bounds<Pixels>,
    pub position: Point<Pixels>,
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
) -> AnyElement {
    let Style { theme, metrics } = style;
    let span = (range.1 - range.0).max(f32::EPSILON);
    let fraction = ((value - range.0) / span).clamp(0.0, 1.0);
    let track: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let recorder = track.clone();
    let width = metrics.scaled(SLIDER_WIDTH);
    let knob = metrics.scaled(12.0);
    let rail = metrics.scaled(4.0);
    let on_step = Rc::new(on_step);
    let on_decrement = on_step.clone();
    let step = span * SLIDER_STEP;
    let (min, max) = range;

    h_flex()
        .id(SharedString::from(format!("settings-slider-{id}")))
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
        .w(width)
        .h(metrics.control_medium())
        .cursor_pointer()
        .child(
            canvas(
                move |bounds, _, _| recorder.set(Some(bounds)),
                |_, (): (), _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .h(rail)
                .rounded_full()
                .bg(theme.border),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w(width * fraction)
                .h(rail)
                .rounded_full()
                .bg(theme.accent),
        )
        .child(
            div()
                .absolute()
                .left((width - knob) * fraction)
                .size(knob)
                .rounded_full()
                .bg(theme.accent_foreground)
                .border_1()
                .border_color(theme.border),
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
        )
        .into_any_element()
}

fn input_focus(style: &Style, input: &Entity<TextInput>) -> impl IntoElement {
    let input = input.clone();
    let color = style.theme.accent;
    let radius = style.metrics.radius_sm();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            if input.focus_handle(cx).is_focused(window) {
                window.paint_quad(
                    gpui::outline(bounds.dilate(px(1.0)), color, gpui::BorderStyle::Solid)
                        .corner_radii(radius),
                );
            }
        },
    )
    .absolute()
    .inset_0()
}

pub fn text_area(
    style: &Style,
    id: &str,
    input: &Entity<TextInput>,
    content_height: Option<f32>,
) -> AnyElement {
    let Style { theme, metrics } = style;
    v_flex()
        .id(SharedString::from(format!("settings-area-{id}")))
        .min_h(px(0.0))
        .p(metrics.spacing4())
        .rounded(metrics.radius_sm())
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .map(|element| match content_height {
            Some(height) => element
                .flex_none()
                .h(metrics.scaled(height) + metrics.spacing4() * 2.0 + px(2.0)),
            None => element.flex_grow(1.),
        })
        .child(input.clone())
        .child(input_focus(style, input))
        .into_any_element()
}

pub fn text_field(
    style: &Style,
    id: &str,
    input: &Entity<TextInput>,
    width: Option<f32>,
) -> AnyElement {
    let Style { theme, metrics } = style;
    h_flex()
        .id(SharedString::from(format!("settings-field-{id}")))
        .debug_selector({
            let selector = format!("settings-field-{id}");
            move || selector.clone()
        })
        .flex_row()
        .h(metrics.control_medium())
        .min_h(metrics.control_medium())
        .max_h(metrics.control_medium())
        .px(metrics.spacing4())
        .rounded(metrics.radius_sm())
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .map(|element| match width {
            Some(width) => element.flex_none().w(metrics.scaled(width)),
            None => element.flex_grow(1.).min_w(px(0.0)),
        })
        .on_mouse_down_out({
            let input = input.clone();
            move |_, window, cx| {
                let focus = input.focus_handle(cx);
                window.defer(cx, move |window, cx| {
                    if focus.is_focused(window) {
                        window.blur(cx);
                    }
                });
            }
        })
        .child(crate::text_input::growing_input(input))
        .child(input_focus(style, input))
        .into_any_element()
}

pub fn search_field(
    style: &Style,
    id: impl Into<ElementId>,
    input: &Entity<TextInput>,
) -> gpui::Stateful<gpui::Div> {
    let Style { theme, metrics } = style;
    h_flex()
        .id(id)
        .flex_none()
        .gap(metrics.spacing4())
        .h(metrics.control_large())
        .px(metrics.spacing4())
        .bg(theme.bg)
        .border_1()
        .border_color(theme.border_solid())
        .rounded(metrics.radius_sm())
        .child(IconGlyph::new(
            Icon::Search,
            metrics.icon_md(),
            theme.fg_muted,
        ))
        .child(crate::text_input::growing_input(input))
        .child(input_focus(style, input))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::ActivateButton;
    use crate::theme::{ColorScheme, Metrics};
    use gpui::{Context, Render, TestAppContext};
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
            ];
            div().children(kinds.into_iter().map(|kind| {
                let pressed = self.pressed.clone();
                let label = kind.label;
                let kind = kind.enabled(self.enabled);
                button(style, label, kind, move |_, _, _| {
                    pressed.borrow_mut().push(kind.kind);
                })
            }))
        }
    }

    fn press_each_from_the_keyboard(enabled: bool, cx: &mut TestAppContext) -> Vec<ButtonKind> {
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let buttons = pressed.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Buttons {
            theme: Theme::from_scheme(&ColorScheme::default()).into(),
            enabled,
            pressed: buttons,
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(Window::focus_next);
            cx.dispatch_action(ActivateButton);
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
                let (_, node) = node_of(&button);
                assert_eq!(node.author_id(), Some(author_id.as_str()));
                assert_eq!(node.is_disabled(), !enabled);
                assert_eq!(node.supports_action(AccessibleAction::Click), enabled);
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
    fn a_toggle_publishes_its_value_and_disabled_state(cx: &mut TestAppContext) {
        cx.update(|_| {
            let theme = Theme::from_scheme(&ColorScheme::default());
            let metrics = Metrics::new(1.0);
            let style = &Style::new(Rc::new(theme), metrics);
            for enabled in [false, true] {
                for checked in [false, true] {
                    let control = toggle(style, "choice", "Use worktree", checked, |_, _, _| {})
                        .aria_disabled(!enabled);
                    let (role, node) = node_of(&control);
                    assert_eq!(role, Some(Role::Switch));
                    assert_eq!(node.label(), Some("Use worktree"));
                    assert_eq!(node.is_disabled(), !enabled);
                    assert_eq!(node.toggled(), Some(toggled(checked)));
                }
            }
        });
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
                ButtonKind::Danger
            ]
        );
    }

    #[gpui::test]
    fn a_disabled_button_cannot_be_pressed(cx: &mut TestAppContext) {
        assert_eq!(press_each_from_the_keyboard(false, cx), []);
    }
}
