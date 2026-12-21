use gpui::prelude::FluentBuilder;
use gpui::{
    App, ClickEvent, Div, ElementId, InteractiveElement, ParentElement, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window,
};

use crate::components::{IconGlyph, h_flex};
use crate::controls::Style;
use crate::icon::Icon;
use crate::{ClickInfo, Identified, Stack};

pub fn item(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    Stack::from_element(style, item_surface(style, id, name, selected)).on_activate(on_click)
}

fn item_surface(
    style: &Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let Style { theme, metrics } = style;
    let id = id.into();
    h_flex()
        .id(id.clone())
        .role(Role::Tab)
        .accessibility_id(id.to_string())
        .aria_label(name)
        .aria_selected(selected)
        .gap(metrics.spacing6())
        .px(metrics.spacing5())
        .h(metrics.control_large())
        .rounded(metrics.radius_sm())
        .cursor_pointer()
        .text_size(metrics.font_headline())
        .text_color(if selected { theme.fg } else { theme.fg_muted })
        .when(selected, |row| row.bg(theme.surface))
        .hover(|row| row.bg(theme.hover))
        .focus(|row| row.bg(theme.accent_soft))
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
    let Style { theme, metrics } = style;
    item_surface(style, id, name, false)
        .aria_selected(selected)
        .h_auto()
        .pl(metrics.scaled(34.0))
        .py(metrics.scaled(7.0))
        .rounded(metrics.radius_sm())
        .text_size(metrics.font_body())
        .when(selected, |row| {
            row.bg(theme.accent_soft).text_color(theme.accent)
        })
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
    h_flex()
        .id(id)
        .h_full()
        .child(IconGlyph::new(
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            metrics.icon_xs(),
            theme.fg_muted,
        ))
        .on_click(move |event, window, cx| {
            on_click(event, window, cx);
            cx.stop_propagation();
        })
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
