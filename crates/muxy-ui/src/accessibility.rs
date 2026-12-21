use std::{cell::Cell, rc::Rc};

use gpui::accesskit::{Live, Node, Role};
use gpui::{
    AccessibleAction, AnyElement, App, ClickEvent, Div, Element, ElementId, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window, canvas, div, px,
};

pub trait OnPress: Sized {
    #[must_use]
    fn on_press(self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self;
}

impl OnPress for Stateful<Div> {
    fn on_press(self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let handler = Rc::new(handler);
        let press = handler.clone();
        self.on_click(move |event, window, cx| handler(event, window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                press(&ClickEvent::default(), window, cx);
            })
    }
}

pub fn press<T: 'static>(
    cx: &gpui::Context<T>,
    action: impl Fn(&mut T, &mut Window, &mut gpui::Context<T>) + 'static,
) -> impl FnMut(Option<&crate::runtime::ActionData>, &mut Window, &mut App) + 'static {
    let press = cx.listener(move |model, (): &(), window, cx| action(model, window, cx));
    move |_, window, cx| press(&(), window, cx)
}

pub fn action(
    style: &crate::Style,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on_press: impl Fn(&Point<Pixels>, &mut Window, &mut App) + 'static,
) -> crate::Stack<crate::Identified> {
    crate::Stack::from_element(
        style,
        action_surface(id.into(), name, move |point, window, cx| {
            on_press(&point, window, cx);
        }),
    )
}

pub fn hidden_button(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    on_press: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    action_surface(id.into().into(), name, on_press)
}

fn action_surface(
    id: ElementId,
    name: impl Into<SharedString>,
    on_press: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let position = Rc::new(Cell::new(None));
    let anchor = position.clone();
    let author_id = id.to_string();
    div()
        .id(id)
        .role(Role::Button)
        .accessibility_id(author_id)
        .aria_label(name)
        .absolute()
        .size(px(1.0))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            if let Some(position) = position.get() {
                on_press(position, window, cx);
            }
        })
        .child(
            canvas(
                move |bounds, _, _| anchor.set(Some(bounds.origin)),
                |_, (), _, _| {},
            )
            .size_full(),
        )
}

pub fn value(element: Stateful<Div>, value: impl Into<SharedString>) -> Stateful<Div> {
    let value = value.into();
    if cfg!(target_os = "linux") && !value.is_empty() {
        element.aria_description(value.clone()).aria_value(value)
    } else {
        element.aria_value(value)
    }
}

pub fn label(id: impl Into<ElementId>, text: impl Into<SharedString>) -> AnyElement {
    gpui::Text::new(id.into(), text.into()).into_any_element()
}

pub fn announced(
    element: Stateful<Div>,
    text: impl Into<SharedString>,
    is_problem: bool,
) -> Announcement {
    let role = if is_problem {
        Role::Alert
    } else {
        Role::Status
    };
    Announcement {
        element: element.role(role).aria_label(text),
        live: if is_problem {
            Live::Assertive
        } else {
            Live::Polite
        },
    }
}

pub struct Announcement {
    element: Stateful<Div>,
    live: Live,
}

impl std::fmt::Debug for Announcement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Announcement")
            .field("live", &self.live)
            .finish_non_exhaustive()
    }
}

impl Announcement {
    #[must_use]
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.element = self.element.child(child);
        self
    }
}

impl Element for Announcement {
    crate::element::forward_element!(Stateful<Div>);

    fn write_a11y_info(&self, node: &mut Node) {
        self.element.write_a11y_info(node);
        node.set_live(self.live);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_interrupts_and_anything_else_waits() {
        let problem = announced(div().id("problem"), "Failed", true);
        let mut node = Node::new(Role::Alert);
        problem.write_a11y_info(&mut node);
        assert_eq!(problem.a11y_role(), Some(Role::Alert));
        assert_eq!(node.live(), Some(Live::Assertive));
        assert_eq!(node.label(), Some("Failed"));

        let status = announced(div().id("status"), "Saved", false);
        let mut node = Node::new(Role::Status);
        status.write_a11y_info(&mut node);
        assert_eq!(status.a11y_role(), Some(Role::Status));
        assert_eq!(node.live(), Some(Live::Polite));
    }

    #[test]
    fn a_value_is_published_and_on_linux_also_described() {
        let control = value(div().id("control"), "main");
        let mut node = Node::new(Role::ComboBox);
        control.write_a11y_info(&mut node);
        assert_eq!(node.value(), Some("main"));
        let expected = cfg!(target_os = "linux").then_some("main");
        assert_eq!(node.description(), expected);
    }

    #[test]
    fn a_press_is_published_as_a_click() {
        let control = div().id("control").on_press(|_, _, _| {});
        let mut node = Node::new(Role::Button);
        control.write_a11y_info(&mut node);
        assert!(node.supports_action(AccessibleAction::Click));
    }

    #[test]
    fn a_hidden_button_can_only_be_pressed_by_a_client() {
        let button = hidden_button("row-actions", "Actions for gamma", |_, _, _| {});
        let mut node = Node::new(Role::Button);
        button.write_a11y_info(&mut node);
        assert_eq!(button.a11y_role(), Some(Role::Button));
        assert_eq!(node.label(), Some("Actions for gamma"));
        assert_eq!(node.author_id(), Some("row-actions"));
        assert!(node.supports_action(AccessibleAction::Click));
    }
}
