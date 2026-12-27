use crate::components::{IconGlyph, h_flex};
use crate::controls::{ControlSize, DISABLED, focus_ring, layered, state_surface};
use crate::fills::Fills;
use crate::icon::Icon;
use crate::popover::PopoverAnchor;
use crate::theme::Theme;
use crate::{
    Align, BorderWidth, ClickInfo, Cursor, Identified, Justify, Length, Measure, Paint, PressInfo,
    Radius, Sides, Space, Stack, Style, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, AnyElement, App, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarState {
    Rest,
    Open,
    Current,
    Disabled,
}

pub fn bar_button<I: IntoElement>(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: BarState,
    icon: impl FnOnce(Pixels, Hsla) -> I,
) -> Stack<Identified> {
    let name = name.into();
    bar_surface(style, &style.theme, id, name.clone(), state, |theme| {
        icon(style.metrics.icon_md(), theme.fg)
    })
    .margin(Sides::RIGHT, Space::S2)
    .tooltip(name)
}

pub(crate) fn bar_surface<I: IntoElement>(
    style: &Style,
    theme: &Theme,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: BarState,
    icon: impl FnOnce(&Theme) -> I,
) -> Stack<Identified> {
    let group = id.into();
    let (id, group) = (group.clone(), SharedString::from(group.to_string()));
    let glyph = div()
        .flex_none()
        .opacity(match state {
            BarState::Rest | BarState::Disabled => theme.fg_muted.a,
            BarState::Open | BarState::Current => 1.0,
        })
        .when(state != BarState::Disabled, |glyph| {
            glyph.group_hover(group.clone(), |hover| hover.opacity(1.0))
        })
        .child(icon(theme));
    bar_face(style, theme, id, name, state)
        .group(group)
        .child(glyph)
}

pub(crate) fn bar_face(
    style: &Style,
    theme: &Theme,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: BarState,
) -> Stack<Identified> {
    let fills = Fills::new(theme);
    let size = ControlSize::Small;
    let fill = match state {
        BarState::Rest | BarState::Disabled => None,
        BarState::Open => Some(fills.hover),
        BarState::Current => Some(fills.current),
    };
    let face = h_flex().id(id);
    let face = if state == BarState::Disabled {
        face.opacity(DISABLED)
    } else {
        state_surface(style, face, size.radius(), fill, fills.hover, fills.pressed)
    };
    Stack::from_element(style, face)
        .role(Role::Button)
        .label(name)
        .when(state == BarState::Disabled, |button| button.disabled(true))
        .relative()
        .fixed()
        .justify(Justify::Center)
        .size(size.height())
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn slot(style: &Style) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .height(Length::FULL)
        .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
        .text_paint(Paint::FgMuted)
}

pub fn status_text(style: &Style) -> Stack {
    slot(style)
        .gap(Space::S2)
        .padding_on(Sides::HORIZONTAL, Space::S3)
}

type OnClick = Box<dyn Fn(&ClickInfo, &mut Window, &mut App)>;
type OnMenu = Box<dyn Fn(&PressInfo, &mut Window, &mut App)>;
type OnPress = Rc<dyn Fn(&(), &mut Window, &mut App)>;

enum Trigger {
    Activate(OnClick),
    Click(OnClick),
    Press(OnPress),
}

impl Trigger {
    fn connect(self, item: Stack<Identified>) -> Stack<Identified> {
        match self {
            Self::Activate(handler) => item.on_activate(handler),
            Self::Click(handler) => item.on_click(handler),
            Self::Press(handler) => {
                let press = handler.clone();
                item.on_press(MouseButton::Left, move |_, window, cx| {
                    press(&(), window, cx);
                })
                .on_accessible_action(
                    AccessibleAction::Click,
                    move |_, window, cx| {
                        handler(&(), window, cx);
                    },
                )
            }
        }
    }
}

enum Leading {
    Icon(Icon),
    Template(AnyElement),
    Mark(AnyElement),
}

impl Leading {
    fn paint(
        self,
        style: &Style,
        tone: Option<Hsla>,
        raised: bool,
        group: Option<SharedString>,
    ) -> AnyElement {
        let size = style.metrics.icon_xs();
        let icon = match (self, tone) {
            (Self::Mark(mark), _) => return mark,
            (Self::Icon(icon), Some(tone)) => {
                return IconGlyph::new(icon, size, tone).into_any_element();
            }
            (Self::Icon(icon), None) => {
                IconGlyph::new(icon, size, style.theme.fg).into_any_element()
            }
            (Self::Template(icon), _) => icon,
        };
        div()
            .flex_none()
            .opacity(if raised { 1.0 } else { style.theme.fg_muted.a })
            .when_some(group, |icon, group| {
                icon.group_hover(group, |icon| icon.opacity(1.0))
            })
            .child(icon)
            .into_any_element()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Whole,
    Primary,
    Menu,
}

#[derive(IntoElement)]
#[must_use]
pub struct StatusItem {
    style: Style,
    id: SharedString,
    accessibility_id: SharedString,
    selector: SharedString,
    name: SharedString,
    description: Option<SharedString>,
    tooltip: Option<SharedString>,
    anchor: Option<PopoverAnchor>,
    leading: Option<Leading>,
    label: Option<SharedString>,
    detail: Option<SharedString>,
    tone: Option<Paint>,
    gap: Space,
    shape: Shape,
    shrinks: bool,
    enabled: bool,
    passive: bool,
    open: Option<bool>,
    trigger: Option<Trigger>,
    menu: Option<OnMenu>,
}

impl std::fmt::Debug for StatusItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatusItem")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

impl StatusItem {
    pub fn new(style: &Style, id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        let id = id.into();
        Self {
            style: style.clone(),
            accessibility_id: id.clone(),
            selector: id.clone(),
            id,
            name: name.into(),
            description: None,
            tooltip: None,
            anchor: None,
            leading: None,
            label: None,
            detail: None,
            tone: None,
            gap: Space::S2,
            shape: Shape::Whole,
            shrinks: false,
            enabled: true,
            passive: false,
            open: None,
            trigger: None,
            menu: None,
        }
    }

    pub fn accessibility_id(mut self, id: impl Into<SharedString>) -> Self {
        self.accessibility_id = id.into();
        self
    }

    pub fn test_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.selector = selector.into();
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn anchor(mut self, anchor: PopoverAnchor) -> Self {
        self.anchor = Some(anchor);
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.leading = Some(Leading::Icon(icon));
        self
    }

    pub fn template(mut self, icon: impl IntoElement) -> Self {
        self.leading = Some(Leading::Template(icon.into_any_element()));
        self
    }

    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.leading = Some(Leading::Mark(mark.into_any_element()));
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn tone(mut self, tone: impl Into<Paint>) -> Self {
        self.tone = Some(tone.into());
        self
    }

    pub fn gap(mut self, gap: Space) -> Self {
        self.gap = gap;
        self
    }

    pub fn shrinks(mut self) -> Self {
        self.shrinks = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn passive(mut self, passive: bool) -> Self {
        self.passive = passive;
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn on_activate(
        mut self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.trigger = Some(Trigger::Activate(Box::new(handler)));
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.trigger = Some(Trigger::Click(Box::new(handler)));
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self.trigger = Some(Trigger::Press(Rc::new(handler)));
        self
    }

    pub fn on_menu(
        mut self,
        handler: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.menu = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for StatusItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            style,
            id,
            accessibility_id,
            selector,
            name,
            description,
            tooltip,
            anchor,
            leading,
            label,
            detail,
            tone,
            gap,
            shape,
            shrinks,
            enabled,
            passive,
            open,
            trigger,
            menu,
        } = self;
        let theme = &style.theme;
        let fills = Fills::new(theme);
        let interactive = enabled && !passive;
        let raised = open == Some(true);
        let trigger = trigger.filter(|_| interactive);
        let focus = matches!(trigger, Some(Trigger::Activate(_))).then(|| {
            window
                .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        });
        let focused = window.last_input_was_keyboard()
            && focus.as_ref().is_some_and(|focus| focus.is_focused(window));
        let tone = tone.map(|tone| theme.readable(style.paint(tone)));
        let lifts = interactive.then(|| id.clone());
        let icon = leading.map(|leading| leading.paint(&style, tone, raised, lifts.clone()));
        let compact = ControlSize::ExtraSmall;
        let fill = h_flex()
            .id("fill")
            .min_w(px(0.0))
            .h(style.length(compact.height()))
            .gap(style.space(gap))
            .rounded(style.radius(compact.radius()))
            .map(|fill| match shape {
                Shape::Whole => fill.px(style.space(Space::S3)),
                Shape::Primary => fill.pl(style.space(Space::S3)).pr(style.space(Space::S2)),
                Shape::Menu => fill.w(style.length(compact.height())).justify_center(),
            })
            .when(!enabled, |fill| fill.opacity(DISABLED))
            .when(raised, |fill| fill.bg(fills.hover))
            .when_some(lifts, |fill, group| {
                let (hover, pressed) = lifted_fills(&fills, raised);
                fill.group_hover(group.clone(), move |fill| fill.bg(hover))
                    .group_active(group, move |fill| fill.bg(pressed))
            })
            .when(focused, |fill| fill.shadow(focus_ring(&style, true)))
            .children(icon)
            .children(label.map(|label| div().min_w(px(0.0)).truncate().child(label)))
            .children(detail.map(|detail| {
                Stack::block(&style)
                    .text_style(TextStyle::CAPTION.weight(FontWeight::NORMAL))
                    .child(detail)
            }));
        slot(&style)
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(accessibility_id)
            .label(name)
            .disabled(!interactive)
            .test_selector(|| selector.to_string())
            .group(id)
            .relative()
            .when(shrinks, |item| {
                item.grow(0.0)
                    .shrink(1.0)
                    .basis(Length::auto())
                    .min_width(Length::scaled(24.0))
            })
            .when_some(description, Stack::description)
            .when_some(open, Stack::expanded)
            .when_some(tooltip, Stack::tooltip)
            .text_paint(match tone {
                _ if raised => Paint::Fg,
                Some(tone) => Paint::Color(tone),
                None => Paint::FgMuted,
            })
            .when(trigger.is_some(), |item| {
                item.cursor(Cursor::PointingHand)
                    .hover(|item| item.text_paint(Paint::Fg))
            })
            .when_some(focus, |item, focus| item.track_focus(&focus))
            .when_some(trigger, |item, trigger| trigger.connect(item))
            .when_some(menu, |item, menu| item.on_press(MouseButton::Right, menu))
            .children(anchor.map(|anchor| measure(&style, anchor)))
            .child(fill)
    }
}

fn lifted_fills(fills: &Fills, raised: bool) -> (Hsla, Hsla) {
    if raised {
        (
            layered(fills.hover, fills.hover),
            layered(fills.hover, fills.pressed),
        )
    } else {
        (fills.hover, fills.pressed)
    }
}

fn measure(style: &Style, anchor: PopoverAnchor) -> Measure {
    Measure::new(style, move |bounds| anchor.set(Some(bounds)))
}

pub fn split_status(
    style: &Style,
    anchor: PopoverAnchor,
    mut primary: StatusItem,
    menu: StatusItem,
) -> Stack {
    primary.shape = Shape::Primary;
    let mut menu = menu.icon(Icon::ChevronDown);
    menu.shape = Shape::Menu;
    slot(style)
        .relative()
        .child(measure(style, anchor))
        .child(primary)
        .child(menu)
}

pub fn split_button(
    style: &Style,
    anchor: PopoverAnchor,
    primary: Stack<Identified>,
    menu: Stack<Identified>,
) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .relative()
        .fixed()
        .height(ControlSize::Small.height())
        .radius(ControlSize::Small.radius())
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .child(measure(style, anchor))
        .child(half(primary, Sides::LEFT).padding_on(Sides::HORIZONTAL, Space::S4))
        .child(
            Stack::block(style)
                .fixed()
                .width(Length::px(1.0))
                .height(Length::FULL)
                .background(Paint::Border),
        )
        .child(half(menu, Sides::RIGHT).width(ControlSize::Small.height()))
}

fn half(action: Stack<Identified>, sides: Sides) -> Stack<Identified> {
    action
        .radius(Radius::px(0.0))
        .radius_on(sides, Radius::scaled(3.0))
}

pub fn split_action(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    open: bool,
) -> Stack<Identified> {
    let fills = Fills::new(&style.theme);
    let surface = state_surface(
        style,
        h_flex().id(id),
        ControlSize::Small.radius(),
        open.then_some(fills.hover),
        fills.hover,
        fills.pressed,
    );
    Stack::from_element(style, surface)
        .role(Role::Button)
        .accessibility_id(id)
        .label(name)
        .test_selector(|| id.into())
        .group(id)
        .justify(Justify::Center)
        .height(Length::FULL)
}

pub fn split_chevron(style: &Style, id: &'static str, open: bool) -> IconGlyph {
    let theme = &style.theme;
    IconGlyph::new(
        Icon::ChevronDown,
        style.metrics.icon_xs(),
        if open { theme.fg } else { theme.fg_muted },
    )
    .hover_in_group(id, theme.fg)
}

pub fn fact(
    style: &Style,
    label: impl IntoElement,
    value: impl IntoElement,
    tone: impl Into<Paint>,
) -> Stack {
    let tone = style.theme.readable(style.paint(tone));
    Stack::new(style)
        .align(Align::Baseline)
        .gap(Space::S3)
        .text_style(TextStyle::FOOTNOTE)
        .child(
            Stack::block(style)
                .fixed()
                .min_width(Length::scaled(52.0))
                .text_paint(Paint::FgMuted)
                .child(label),
        )
        .child(
            Stack::block(style)
                .min_width(Length::ZERO)
                .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                .text_paint(tone)
                .child(value),
        )
}

#[cfg(all(test, debug_assertions, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, Metrics, Theme};
    use gpui::{Context, Modifiers, Render, TestAppContext, point};

    struct Bar {
        style: Style,
        enabled: bool,
        activated: Vec<&'static str>,
    }

    impl Render for Bar {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let item = |id: &'static str| {
                StatusItem::new(&self.style, id, id)
                    .label(id)
                    .enabled(self.enabled)
                    .on_activate(cx.listener(move |bar, _, _, _| bar.activated.push(id)))
            };
            Stack::new(&self.style)
                .test_selector(|| "bar".into())
                .height(self.style.metrics.status_bar_height())
                .child(split_status(
                    &self.style,
                    PopoverAnchor::default(),
                    item("commit"),
                    item("provider"),
                ))
        }
    }

    #[gpui::test]
    #[allow(clippy::expect_used)]
    fn each_half_of_a_split_item_runs_only_its_own_action_once(cx: &mut TestAppContext) {
        cx.update(|cx| crate::shortcuts::register(crate::shortcuts::defaults(), cx));
        let (view, cx) = cx.add_window_view(|_, _| Bar {
            style: Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            ),
            enabled: true,
            activated: Vec::new(),
        });
        for enabled in [true, false] {
            view.update(cx, |bar, cx| {
                bar.enabled = enabled;
                cx.notify();
            });
            cx.run_until_parked();
            for id in ["commit", "provider"] {
                let bar = cx.debug_bounds("bar").expect("bar");
                let item = cx.debug_bounds(id).expect("item");
                let edge = point(item.center().x, bar.bottom() - px(1.0));
                cx.simulate_click(edge, Modifiers::none());
                cx.run_until_parked();
                let expected: &[&str] = if enabled { &[id] } else { &[] };
                view.update(cx, |bar, _| {
                    assert_eq!(std::mem::take(&mut bar.activated), expected);
                });
            }
        }
        view.update(cx, |bar, cx| {
            bar.enabled = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(Window::blur);
        for id in ["commit", "provider"] {
            cx.update(Window::focus_next);
            cx.run_until_parked();
            cx.simulate_keystrokes("enter");
            view.update(cx, |bar, _| {
                assert_eq!(std::mem::take(&mut bar.activated), [id]);
            });
        }
    }
}
