mod list;
pub(crate) mod surface;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement, MouseButton, ParentElement,
    Pixels, Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use crate::components::{IconGlyph, h_flex};
use crate::controls::{ControlSize, Style, emphasis};
use crate::icon::Icon;
use crate::{ClickInfo, Identified, Length, Paint, Radius, Stack, TextStyle};
pub use list::{RowColors, list_label, list_row, row_button, row_end, row_slot};
use surface::{Fill, interactive};

pub const ROW_HEIGHT: Length = Length::scaled(28.0);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent row states that can all apply at once"
)]
pub struct State {
    pub current: bool,
    pub child_current: bool,
    pub open: bool,
    pub highlighted: bool,
    pub disabled: bool,
}

impl State {
    pub fn current(current: bool) -> Self {
        Self {
            current,
            ..Self::default()
        }
    }

    pub fn open(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }
}

impl From<bool> for State {
    fn from(current: bool) -> Self {
        Self::current(current)
    }
}

pub fn item(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: impl Into<State>,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    Stack::from_element(style, item_surface(style, id, name, state.into())).on_activate(on_click)
}

fn item_surface(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: State,
) -> Stateful<Div> {
    let Style { theme, metrics } = style;
    let id = id.into();
    let element = h_flex()
        .id(id.clone())
        .role(Role::Tab)
        .accessibility_id(id.to_string())
        .aria_label(name)
        .aria_selected(state.current)
        .gap(metrics.spacing6())
        .px(metrics.spacing5())
        .h(metrics.control_large())
        .rounded(metrics.radius_md())
        .text_size(metrics.font_headline())
        .text_color(if state.current {
            theme.fg
        } else {
            theme.fg_muted
        });
    interactive(style, element, state, Fill::Selection)
}

pub fn subitem(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    Stack::from_element(style, subitem_surface(style, id, name, selected)).on_activate(on_click)
}

fn subitem_surface(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let metrics = &style.metrics;
    item_surface(style, id, name, State::current(selected))
        .h_auto()
        .pl(metrics.scaled(34.0))
        .py(metrics.scaled(7.0))
        .text_size(metrics.font_body())
}

pub fn disclosure(
    style: &Style,
    id: impl Into<ElementId>,
    expanded: bool,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    Stack::from_element(
        style,
        disclosure_surface(style, id, expanded, crate::stack::click_handler(on_click)),
    )
}

fn disclosure_surface(
    style: &Style,
    id: impl Into<ElementId>,
    expanded: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let Style { theme, metrics } = style;
    let id = id.into();
    let group = SharedString::from(format!("disclosure-{id}"));
    let target = metrics.control_small();
    let overhang = (target - metrics.icon_xs()) * 0.5;
    let fills = Fill::Clear.states(theme, State::default());
    h_flex()
        .id(id)
        .group(group.clone())
        .flex_none()
        .justify_center()
        .h_full()
        .w(target)
        .mx(-overhang)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            on_click(event, window, cx);
            cx.stop_propagation();
        })
        .child(
            h_flex()
                .id("mark")
                .justify_center()
                .size(target)
                .rounded(metrics.radius_sm())
                .group_hover(group.clone(), |mark| mark.bg(fills.hover))
                .group_active(group.clone(), |mark| mark.bg(fills.pressed))
                .child(
                    IconGlyph::new(
                        if expanded {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        metrics.icon_xs(),
                        theme.fg_muted,
                    )
                    .hover_in_group(group, theme.fg),
                ),
        )
}

pub fn tree_row(style: &Style, id: impl Into<ElementId>, state: State) -> Stack<Identified> {
    let element = row_surface(style, id)
        .role(Role::TreeItem)
        .aria_selected(state.current)
        .text_color(style.theme.fg);
    Stack::from_element(style, interactive(style, element, state, Fill::Selection))
}

pub fn tree_child_row(style: &Style, id: impl Into<ElementId>, state: State) -> Stack<Identified> {
    let theme = &style.theme;
    let element = row_surface(style, id)
        .role(Role::TreeItem)
        .aria_selected(state.current)
        .text_color(if state.current || state.open {
            theme.fg
        } else {
            theme.fg_muted
        });
    Stack::from_element(style, interactive(style, element, state, Fill::Bare))
}

pub fn tree_child_mark(style: &Style, current: bool) -> Stack {
    let Style { theme, metrics } = style;
    Stack::new(style)
        .align(crate::Align::Center)
        .justify(crate::Justify::Center)
        .fixed()
        .width(metrics.control_small())
        .when(current, |mark| {
            mark.child(IconGlyph::new(
                Icon::Check,
                metrics.icon_sm(),
                emphasis(theme, theme.accent, theme.bg),
            ))
        })
}

pub fn action_row(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: State,
) -> Stack<Identified> {
    filled_action_row(style, id, name, state, Fill::Clear)
}

pub fn action_child_row(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: State,
) -> Stack<Identified> {
    filled_action_row(style, id, name, state, Fill::Bare)
}

fn filled_action_row(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: State,
    fill: Fill,
) -> Stack<Identified> {
    let element = row_surface(style, id)
        .role(Role::Button)
        .aria_label(name)
        .text_color(if state.open {
            style.theme.fg
        } else {
            style.theme.fg_muted
        });
    Stack::from_element(style, interactive(style, element, state, fill))
}

fn row_surface(style: &Style, id: impl Into<ElementId>) -> Stateful<Div> {
    let metrics = &style.metrics;
    h_flex()
        .id(id)
        .relative()
        .flex_none()
        .gap(metrics.spacing3())
        .px(metrics.spacing2())
        .h(style.length(ROW_HEIGHT))
        .rounded(metrics.radius_md())
        .text_size(metrics.font_body())
}

pub fn tree_tile(
    style: &Style,
    id: impl Into<ElementId>,
    size: Pixels,
    state: State,
) -> Stack<Identified> {
    let radius = Radius::scaled(9.0);
    let element = tile_surface(style, id, size, radius)
        .role(Role::TreeItem)
        .aria_selected(state.current);
    Stack::from_element(style, interactive(style, element, state, Fill::Selection)).when(
        state.current,
        |tile| {
            tile.child(
                Stack::block(style)
                    .absolute()
                    .left(Length::scaled(-4.0))
                    .top(Length::scaled(9.0))
                    .bottom(Length::scaled(9.0))
                    .width(Length::scaled(3.0))
                    .radius(Radius::FULL)
                    .background(Paint::Accent),
            )
        },
    )
}

pub fn tile(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    size: Pixels,
    state: State,
) -> Stack<Identified> {
    button_tile(style, id, name, size, state, Fill::Clear)
}

fn button_tile(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    size: Pixels,
    state: State,
    fill: Fill,
) -> Stack<Identified> {
    let id = id.into();
    let element = tile_surface(style, id.clone(), size, Radius::MD)
        .role(Role::Button)
        .accessibility_id(id.clone())
        .aria_label(name)
        .group(id.clone());
    Stack::from_element(style, interactive(style, element, state, fill))
        .test_selector(move || id.to_string())
}

fn tile_surface(
    style: &Style,
    id: impl Into<ElementId>,
    size: Pixels,
    radius: Radius,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .relative()
        .flex_none()
        .justify_center()
        .size(size)
        .rounded(style.radius(radius))
}

pub fn tile_glyph(
    style: &Style,
    group: impl Into<SharedString>,
    icon: Icon,
    size: impl Into<Length>,
    state: State,
) -> IconGlyph {
    let theme = &style.theme;
    let color = if state.current || state.open {
        theme.fg
    } else {
        theme.fg_muted
    };
    let glyph = IconGlyph::new(icon, style.length(size), color);
    if state.disabled {
        glyph
    } else {
        glyph.hover_in_group(group, theme.fg)
    }
}

pub fn icon_choice(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    icon: Icon,
    selected: bool,
) -> Stack<Identified> {
    let theme = &style.theme;
    let state = State::current(selected);
    let color = if selected {
        let fill = Fill::Selection.states(theme, state).rest;
        emphasis(theme, theme.accent, theme.raised().blend(fill))
    } else {
        theme.fg
    };
    button_tile(
        style,
        id,
        name,
        style.metrics.control_large(),
        state,
        Fill::Selection,
    )
    .selected(selected)
    .child(IconGlyph::new(
        icon,
        style.length(ControlSize::Large.icon()),
        color,
    ))
}

pub fn header_button(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    state: State,
) -> Stack<Identified> {
    let size = ControlSize::Small;
    let theme = &style.theme;
    let element = h_flex()
        .id(id)
        .group(id)
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(name)
        .flex_none()
        .justify_center()
        .h(style.length(size.height()))
        .min_w(style.length(size.height()))
        .rounded(style.radius(Radius::SM))
        .text_color(if state.open { theme.fg } else { theme.fg_muted });
    Stack::from_element(style, interactive(style, element, state, Fill::Surface))
        .test_selector(move || id.into())
        .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
}

pub fn row_action(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    icon: Icon,
    row: impl Into<SharedString>,
    open: bool,
) -> Stack<Identified> {
    let id = id.into();
    let size = ControlSize::ExtraSmall;
    let state = State::open(open);
    let element = h_flex()
        .id(id.clone())
        .group(id.clone())
        .role(Role::Button)
        .accessibility_id(id.clone())
        .aria_label(name)
        .relative()
        .flex_none()
        .justify_center()
        .size(style.length(size.height()))
        .rounded(style.radius(Radius::SM))
        .opacity(if open { 1.0 } else { 0.0 })
        .group_hover(row, |action| action.opacity(1.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let glyph = tile_glyph(style, id.clone(), icon, size.icon(), state);
    Stack::from_element(style, interactive(style, element, state, Fill::Clear))
        .test_selector(move || id.to_string())
        .child(glyph)
}

pub fn mark_radius(style: &Style, size: Pixels) -> Radius {
    let metrics = &style.metrics;
    Radius::px(f32::from(metrics.radius_md()) * (size / metrics.icon_xxl()))
}

pub fn mark(style: &Style, size: Pixels) -> Stack {
    Stack::new(style)
        .align(crate::Align::Center)
        .justify(crate::Justify::Center)
        .fixed()
        .size(size)
        .radius(mark_radius(style, size))
        .clip(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, Metrics, Theme};
    use gpui::Element;
    use gpui::accesskit::Node;

    #[test]
    fn a_subitem_publishes_its_own_selection_though_it_never_draws_as_an_item() {
        let theme = Theme::from_scheme(&ColorScheme::default());
        let metrics = Metrics::new(1.0);
        let style = &Style::new(theme.into(), metrics);
        let row = subitem(style, "settings-subcategory", "Fonts", true, |_, _, _| {});
        let mut node = Node::new(Role::Unknown);
        row.write_a11y_info(&mut node);
        assert_eq!(row.a11y_role(), Some(Role::Tab));
        assert_eq!(node.label(), Some("Fonts"));
        assert_eq!(node.author_id(), Some("settings-subcategory"));
        assert_eq!(node.is_selected(), Some(true));
    }
}
