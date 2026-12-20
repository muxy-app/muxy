use crate::runtime::ActionData;
use crate::{BorderWidth, Cursor, Length, Paint, Radius, Sides, Style, TextStyle};
use gpui::{
    A11ySubtreeBuilder, AccessibleAction, App, AppContext, Bounds, ClickEvent, EdgesRefinement,
    Element, ElementId, Entity, GlobalElementId, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, Modifiers, MouseButton, ParentElement, Pixels, Point, Render, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressInfo {
    pub button: MouseButton,
    pub position: Point<Pixels>,
    pub modifiers: Modifiers,
    pub click_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickInfo {
    pub button: Option<MouseButton>,
    pub position: Point<Pixels>,
    pub modifiers: Modifiers,
    pub click_count: usize,
}

#[derive(Debug)]
pub enum Plain {}

#[derive(Debug)]
pub enum Identified {}

mod sealed {
    use gpui::{Div, Element, InteractiveElement, ParentElement, Stateful, Styled};

    pub trait Sealed: 'static {
        type Element: Element + Styled + InteractiveElement + ParentElement;
    }

    impl Sealed for super::Plain {
        type Element = Div;
    }

    impl Sealed for super::Identified {
        type Element = Stateful<Div>;
    }
}

pub trait StackState: sealed::Sealed {}

impl StackState for Plain {}
impl StackState for Identified {}

#[must_use]
pub struct Stack<S: StackState = Plain> {
    style: Style,
    element: S::Element,
    occlude: bool,
}

impl<S: StackState> fmt::Debug for Stack<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stack")
            .field("metrics", &self.style.metrics)
            .finish_non_exhaustive()
    }
}

impl<S: StackState> Element for Stack<S> {
    type RequestLayoutState = <S::Element as Element>::RequestLayoutState;
    type PrepaintState = <S::Element as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.element)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.element.source_location()
    }

    fn a11y_role(&self) -> Option<Role> {
        self.element.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.element.write_a11y_info(node);
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut A11ySubtreeBuilder,
    ) {
        self.element.a11y_synthetic_children(prepaint, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        if self.occlude {
            self.element.interactivity().occlude_mouse();
        }
        self.element.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.element
            .prepaint(id, inspector_id, bounds, state, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element
            .paint(id, inspector_id, bounds, state, prepaint, window, cx);
    }
}

impl Stack {
    #[track_caller]
    pub fn new(style: &Style) -> Self {
        Self {
            style: style.clone(),
            element: div().flex(),
            occlude: false,
        }
    }

    pub fn id(self, id: impl Into<ElementId>) -> Stack<Identified> {
        Stack {
            style: self.style,
            element: self.element.id(id),
            occlude: self.occlude,
        }
    }
}

fn set_edges<T: Copy + Default + fmt::Debug + PartialEq>(
    edges: &mut EdgesRefinement<T>,
    sides: Sides,
    value: T,
) {
    for (side, edge) in [
        (Sides::TOP, &mut edges.top),
        (Sides::RIGHT, &mut edges.right),
        (Sides::BOTTOM, &mut edges.bottom),
        (Sides::LEFT, &mut edges.left),
    ] {
        if sides.contains(side) {
            *edge = Some(value);
        }
    }
}

macro_rules! surface {
    () => {
        pub fn background(mut self, paint: impl Into<Paint>) -> Self {
            self.element = self.element.bg(self.style.paint(paint));
            self
        }

        pub fn border_paint(mut self, paint: impl Into<Paint>) -> Self {
            self.element = self.element.border_color(self.style.paint(paint));
            self
        }

        pub fn border_width(mut self, sides: Sides, width: BorderWidth) -> Self {
            set_edges(
                &mut self.element.style().border_widths,
                sides,
                self.style.border_width(width).into(),
            );
            self
        }

        pub fn radius(mut self, radius: Radius) -> Self {
            self.element = self.element.rounded(self.style.radius(radius));
            self
        }

        pub fn radius_on(mut self, sides: Sides, radius: Radius) -> Self {
            let radius = self.style.radius(radius);
            if sides.contains(Sides::TOP) {
                self.element = self.element.rounded_t(radius);
            }
            if sides.contains(Sides::RIGHT) {
                self.element = self.element.rounded_r(radius);
            }
            if sides.contains(Sides::BOTTOM) {
                self.element = self.element.rounded_b(radius);
            }
            if sides.contains(Sides::LEFT) {
                self.element = self.element.rounded_l(radius);
            }
            self
        }

        pub fn opacity(mut self, opacity: f32) -> Self {
            self.element = self.element.opacity(opacity);
            self
        }
    };
}

#[derive(Debug)]
#[must_use]
pub struct StateStyle<'a> {
    style: &'a Style,
    element: StyleRefinement,
}

impl StateStyle<'_> {
    surface!();
}

fn state_style(
    style: &Style,
    build: impl FnOnce(StateStyle) -> StateStyle,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement {
    move |element| build(StateStyle { style, element }).element
}

impl<S: StackState> Stack<S> {
    surface!();

    pub fn test_selector(mut self, selector: impl FnOnce() -> String) -> Self {
        if cfg!(feature = "test-support") {
            self.element = self.element.debug_selector(selector);
        }
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.element = self.element.w(self.style.length(width));
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.element = self.element.h(self.style.length(height));
        self
    }

    pub fn min_width(mut self, width: impl Into<Length>) -> Self {
        self.element = self.element.min_w(self.style.length(width));
        self
    }

    pub fn max_width(mut self, width: impl Into<Length>) -> Self {
        self.element = self.element.max_w(self.style.length(width));
        self
    }

    pub fn min_height(mut self, height: impl Into<Length>) -> Self {
        self.element = self.element.min_h(self.style.length(height));
        self
    }

    pub fn max_height(mut self, height: impl Into<Length>) -> Self {
        self.element = self.element.max_h(self.style.length(height));
        self
    }

    pub fn shrink(mut self, factor: f32) -> Self {
        self.element = self.element.flex_shrink(factor);
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.element.style().align_items = Some(match align {
            Align::Start => gpui::AlignItems::Start,
            Align::Center => gpui::AlignItems::Center,
            Align::End => gpui::AlignItems::End,
            Align::Stretch => gpui::AlignItems::Stretch,
            Align::Baseline => gpui::AlignItems::Baseline,
        });
        self
    }

    pub fn justify(mut self, justify: Justify) -> Self {
        self.element.style().justify_content = Some(match justify {
            Justify::Start => gpui::JustifyContent::Start,
            Justify::Center => gpui::JustifyContent::Center,
            Justify::End => gpui::JustifyContent::End,
            Justify::SpaceBetween => gpui::JustifyContent::SpaceBetween,
            Justify::SpaceAround => gpui::JustifyContent::SpaceAround,
            Justify::SpaceEvenly => gpui::JustifyContent::SpaceEvenly,
        });
        self
    }

    pub fn margin(mut self, sides: Sides, margin: impl Into<Length>) -> Self {
        set_edges(
            &mut self.element.style().margin,
            sides,
            self.style.length(margin),
        );
        self
    }

    pub fn relative(mut self) -> Self {
        self.element = self.element.relative();
        self
    }

    pub fn absolute(mut self) -> Self {
        self.element = self.element.absolute();
        self
    }

    pub fn inset(mut self, sides: Sides, inset: impl Into<Length>) -> Self {
        set_edges(
            &mut self.element.style().inset,
            sides,
            self.style.length(inset),
        );
        self
    }

    pub fn top(self, offset: impl Into<Length>) -> Self {
        self.inset(Sides::TOP, offset)
    }

    pub fn right(self, offset: impl Into<Length>) -> Self {
        self.inset(Sides::RIGHT, offset)
    }

    pub fn bottom(self, offset: impl Into<Length>) -> Self {
        self.inset(Sides::BOTTOM, offset)
    }

    pub fn left(self, offset: impl Into<Length>) -> Self {
        self.inset(Sides::LEFT, offset)
    }

    pub fn clip(mut self, clip: bool) -> Self {
        let overflow = &mut self.element.style().overflow;
        overflow.x = clip.then_some(gpui::Overflow::Hidden);
        overflow.y = clip.then_some(gpui::Overflow::Hidden);
        self
    }

    pub fn occlude(mut self, occlude: bool) -> Self {
        self.occlude = occlude;
        self
    }

    pub fn cursor(mut self, cursor: Cursor) -> Self {
        self.element = self.element.cursor(cursor);
        self
    }

    pub fn text_style(mut self, text: TextStyle) -> Self {
        self.element = self.style.apply_text(self.element, text);
        self
    }

    pub fn text_paint(mut self, paint: impl Into<Paint>) -> Self {
        self.element = self.element.text_color(self.style.paint(paint));
        self
    }

    pub fn group(mut self, name: impl Into<SharedString>) -> Self {
        self.element = self.element.group(name);
        self
    }

    pub fn hover(mut self, build: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        self.element = self.element.hover(state_style(&self.style, build));
        self
    }

    pub fn group_hover(
        mut self,
        name: impl Into<SharedString>,
        build: impl FnOnce(StateStyle) -> StateStyle,
    ) -> Self {
        self.element = self
            .element
            .group_hover(name, state_style(&self.style, build));
        self
    }

    pub fn on_press(
        mut self,
        button: MouseButton,
        handler: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.element = self
            .element
            .on_mouse_down(button, move |event, window, cx| {
                let press = PressInfo {
                    button: event.button,
                    position: event.position,
                    modifiers: event.modifiers,
                    click_count: event.click_count,
                };
                handler(&press, window, cx);
            });
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.element = self.element.child(child);
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.element = self.element.children(children);
        self
    }
}

impl Stack<Identified> {
    pub fn role(mut self, role: Role) -> Self {
        self.element = self.element.role(role);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.element = self.element.aria_label(label);
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.element = self.element.aria_description(description);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.element = self.element.aria_selected(selected);
        self
    }

    pub fn on_accessible_action(
        mut self,
        action: AccessibleAction,
        handler: impl FnMut(Option<&ActionData>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.element = self.element.on_a11y_action(action, handler);
        self
    }

    pub fn active(mut self, build: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        self.element = self.element.active(state_style(&self.style, build));
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.element = self.element.on_click(move |event, window, cx| {
            let click = ClickInfo {
                button: match event {
                    ClickEvent::Mouse(mouse) => Some(mouse.up.button),
                    ClickEvent::Keyboard(_) | ClickEvent::Touch(_) => None,
                },
                position: event.position(),
                modifiers: event.modifiers(),
                click_count: event.click_count(),
            };
            handler(&click, window, cx);
        });
        self
    }

    pub fn draggable<T: 'static, V: Render>(
        mut self,
        payload: T,
        preview: impl Fn(&T, Point<Pixels>, &mut Window, &mut App) -> Entity<V> + 'static,
    ) -> Self {
        self.element = self.element.on_drag(payload, preview);
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        let tooltip = crate::components::Tooltip::styled(text, &self.style);
        self.element = self
            .element
            .tooltip(move |_, cx| cx.new(|_| tooltip.clone()).into());
        self
    }
}
