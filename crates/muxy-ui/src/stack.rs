use crate::runtime::ActionData;
use crate::{
    BorderWidth, Cursor, Elevation, Length, Paint, Radius, Sides, Space, Style, TextStyle,
};
use gpui::accesskit::Live;
use gpui::{
    AccessibleAction, Action, AnyElement, AnyView, App, Bounds, ClickEvent, DragMoveEvent,
    EdgesRefinement, Element, ElementId, Entity, ExternalPaths, FocusHandle, InteractiveElement,
    IntoElement, KeyContext, KeyDownEvent, KeyUpEvent, Modifiers, ModifiersChangedEvent,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, Role, ScrollDelta,
    ScrollSource, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Toggled,
    TouchPhase, Window, WindowControlArea, div,
};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveRegion {
    Polite,
    Assertive,
}

impl LiveRegion {
    fn live(self) -> Live {
        match self {
            Self::Polite => Live::Polite,
            Self::Assertive => Live::Assertive,
        }
    }
}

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

pub(crate) fn click_handler(
    handler: impl Fn(&ClickInfo, &mut Window, &mut App),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |event, window, cx| {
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
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollInfo {
    pub position: Point<Pixels>,
    pub delta: ScrollDelta,
    pub modifiers: Modifiers,
    pub phase: TouchPhase,
    pub source: ScrollSource,
}

fn press_handler(
    handler: impl Fn(&PressInfo, &mut Window, &mut App),
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) {
    move |event, window, cx| {
        let press = PressInfo {
            button: event.button,
            position: event.position,
            modifiers: event.modifiers,
            click_count: event.click_count,
        };
        handler(&press, window, cx);
    }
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

#[derive(Default)]
struct Options {
    occlude: bool,
    has_role: bool,
    has_description: bool,
    order: Option<i32>,
    live: Option<Live>,
    focus: Option<FocusHandle>,
    tab_index: Option<isize>,
    tab_stop: Option<bool>,
    key_context: Option<Box<KeyContext>>,
}

impl<S: StackState> Stack<S> {
    pub(crate) fn from_element(style: &Style, element: S::Element) -> Self {
        let has_role = element.a11y_role().is_some();
        Self {
            style: style.clone(),
            element,
            options: Options {
                has_role,
                ..Options::default()
            },
        }
    }

    fn prepare(&mut self) {
        if self.options.occlude {
            self.element.interactivity().occlude_mouse();
        }
    }
}

struct StackElement<S: StackState> {
    element: Stack<S>,
}

impl<S: StackState> Element for StackElement<S> {
    crate::element::forward_element!(Stack<S>);

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.element.write_a11y_info(node);
    }
}

impl<S: StackState> Element for Stack<S> {
    crate::element::forward_element!(S::Element, prepare);

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.element.write_a11y_info(node);
        if let Some(live) = self.options.live {
            node.set_live(live);
        }
    }

    fn into_any(self) -> AnyElement {
        let order = self.options.order;
        let element = StackElement { element: self };
        if let Some(order) = order {
            let priority = (order ^ i32::MIN).cast_unsigned() as usize;
            gpui::deferred(element)
                .with_priority(priority)
                .into_any_element()
        } else {
            element.into_any_element()
        }
    }
}

impl Stack {
    #[track_caller]
    pub fn new(style: &Style) -> Self {
        Self::from_element(style, div().flex())
    }

    #[track_caller]
    pub fn block(style: &Style) -> Self {
        Self::from_element(style, div())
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

        pub fn shadow(mut self, elevation: Elevation) -> Self {
            self.element = self.element.shadow(elevation.shadow(self.style.theme.bg));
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

fn state_style(
    style: &Style,
    build: impl FnOnce(StateStyle) -> StateStyle,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement {
    move |element| build(StateStyle { style, element }).element
}

macro_rules! identity {
    () => {
        pub fn test_selector(mut self, selector: impl FnOnce() -> String) -> Self {
            if cfg!(feature = "test-support") {
                self.element = self.element.debug_selector(selector);
            }
            self
        }

        pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
            let mut handle = handle.clone();
            if let Some(index) = self.options.tab_index {
                handle = handle.tab_index(index);
            }
            if let Some(tab_stop) = self.options.tab_stop {
                handle = handle.tab_stop(tab_stop);
            }
            self.element = self.element.track_focus(&handle);
            self.options.focus = Some(handle);
            self
        }
    };
}

macro_rules! accessibility {
    () => {
        pub fn role(mut self, role: Role) -> Self {
            self.options.has_role = true;
            self.element = self.element.role(role);
            self
        }

        pub fn accessibility_id(mut self, id: impl Into<SharedString>) -> Self {
            self.element = self.element.accessibility_id(id);
            self
        }

        pub fn label(mut self, label: impl Into<SharedString>) -> Self {
            self.element = self.element.aria_label(label);
            self
        }

        pub fn description(mut self, description: impl Into<SharedString>) -> Self {
            self.options.has_description = true;
            self.element = self.element.aria_description(description);
            self
        }

        pub fn value(mut self, value: impl Into<SharedString>) -> Self {
            let value = value.into();
            if cfg!(target_os = "linux") && !self.options.has_description {
                self.element = self.element.aria_description(value.clone());
            }
            self.element = self.element.aria_value(value);
            self
        }

        pub fn toggled(mut self, toggled: Toggled) -> Self {
            self.element = self.element.aria_toggled(toggled);
            self
        }

        pub fn expanded(mut self, expanded: bool) -> Self {
            self.element = self.element.aria_expanded(expanded);
            self
        }

        pub fn disabled(mut self, disabled: bool) -> Self {
            self.element = self.element.aria_disabled(disabled);
            self
        }

        pub fn read_only(mut self, read_only: bool) -> Self {
            self.element = self.element.aria_read_only(read_only);
            self
        }

        pub fn level(mut self, level: usize) -> Self {
            self.element = self.element.aria_level(level);
            self
        }

        pub fn tab_stop(mut self, tab_stop: bool) -> Self {
            self.options.tab_stop = Some(tab_stop);
            if let Some(handle) = self.options.focus.take() {
                self.track_focus(&handle)
            } else {
                self.element = match self.options.tab_index {
                    Some(index) => self.element.tab_index(index),
                    None => self.element.focusable(),
                }
                .tab_stop(tab_stop);
                self
            }
        }

        pub fn live_region(mut self, region: LiveRegion) -> Self {
            self.options.live = Some(region.live());
            if !self.options.has_role {
                self.element = self.element.role(match region {
                    LiveRegion::Polite => Role::Status,
                    LiveRegion::Assertive => Role::Alert,
                });
            }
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
    };
}

macro_rules! dimensions {
    () => {
        pub fn fill(self) -> Self {
            self.width(Length::FULL).height(Length::FULL)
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
    };
}

macro_rules! typography {
    () => {
        pub fn text_style(mut self, text: TextStyle) -> Self {
            self.element = self.style.apply_text(self.element, text);
            self
        }

        pub fn text_paint(mut self, paint: impl Into<Paint>) -> Self {
            self.element = self.element.text_color(self.style.paint(paint));
            self
        }
    };
}

impl StateStyle<'_> {
    surface!();
    typography!();
}

macro_rules! primitive {
    ($name:ident $(, $field:ident: $type:ty)*) => {
        #[must_use]
        pub struct $name<S: StackState = Plain> {
            style: Style,
            element: S::Element,
            options: Options,
            $($field: $type,)*
        }

        impl<S: StackState> fmt::Debug for $name<S> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name))
                    .field("metrics", &self.style.metrics)
                    .finish_non_exhaustive()
            }
        }

        impl $name {
            pub fn id(self, id: impl Into<ElementId>) -> $name<Identified> {
                $name {
                    style: self.style,
                    element: self.element.id(id),
                    options: self.options,
                    $($field: self.$field,)*
                }
            }
        }

        impl<S: StackState> $name<S> {
            identity!();
        }

        impl $name<Identified> {
            accessibility!();
        }
    };
}

#[macro_use]
mod container;
mod anchored;
mod image;
mod layer;
mod scroll;
mod text;

pub use anchored::{Anchor, AnchorPosition, Anchored};
pub use image::{Bitmap, ImageFit};
pub use scroll::{ScrollAxis, ScrollState};
pub use text::Span;

primitive!(Stack);
primitive!(Layer, children: Vec<(i32, AnyElement)>);
primitive!(Spacer);
primitive!(Measure);
primitive!(Image, source: image::Source, fit: ImageFit, radius: Pixels);
primitive!(Text, content: text::Content);

macro_rules! container {
    () => {
        dimensions!();
        typography!();
        surface!();
        layout!();
        interactions!();
    };
}

impl<S: StackState> Stack<S> {
    container!();
    composition!();
}

impl Stack<Identified> {
    identified_interactions!();
}

impl<S: StackState> Layer<S> {
    container!();
}

impl Layer<Identified> {
    identified_interactions!();
}

#[must_use]
pub struct Scroll {
    style: Style,
    element: gpui::Stateful<gpui::Div>,
    options: Options,
    axis: ScrollAxis,
    state: Option<ScrollState>,
}

impl Scroll {
    identity!();
    accessibility!();
    container!();
    composition!();
    identified_interactions!();
}

impl<S: StackState> Image<S> {
    dimensions!();
}

impl<S: StackState> Text<S> {
    dimensions!();
    typography!();
}

impl Spacer {
    #[track_caller]
    pub fn new(style: &Style) -> Self {
        Self {
            style: style.clone(),
            element: div().flex_1(),
            options: Options::default(),
        }
    }
}

impl Measure {
    #[track_caller]
    pub fn new(style: &Style, report: impl FnOnce(Bounds<Pixels>) + 'static) -> Self {
        Self {
            style: style.clone(),
            element: div().absolute().inset_0().child(
                gpui::canvas(move |bounds, _, _| report(bounds), |_, (), _, _| ()).size_full(),
            ),
            options: Options::default(),
        }
    }
}

macro_rules! leaf {
    ($name:ident) => {
        impl<S: StackState> IntoElement for $name<S> {
            type Element = Stack<S>;

            fn into_element(self) -> Self::Element {
                Stack {
                    style: self.style,
                    element: self.element,
                    options: self.options,
                }
            }
        }
    };
}

leaf!(Spacer);
leaf!(Measure);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, Metrics, Theme};
    use gpui::accesskit::Node;
    use std::rc::Rc;

    fn node_for(stack: Stack<Identified>) -> Node {
        let mut erased = stack.into_any_element();
        let element = erased
            .downcast_mut::<StackElement<Identified>>()
            .expect("stack element");
        let mut node = Node::new(element.a11y_role().expect("role"));
        element.write_a11y_info(&mut node);
        node
    }

    #[test]
    fn accessibility_states_and_live_updates_survive_type_erasure() {
        let style = Style::new(
            Rc::new(Theme::from_scheme(&ColorScheme::default())),
            Metrics::new(1.0),
        );
        let control = Stack::new(&style)
            .id("row")
            .role(Role::TreeItem)
            .accessibility_id("branch")
            .level(2)
            .expanded(false)
            .toggled(Toggled::Mixed)
            .disabled(true)
            .read_only(true)
            .value("partial")
            .live_region(LiveRegion::Polite);
        let node = node_for(control);
        assert_eq!(node.role(), Role::TreeItem);
        assert_eq!(node.author_id(), Some("branch"));
        assert_eq!(node.level(), Some(2));
        assert_eq!(node.is_expanded(), Some(false));
        assert_eq!(node.toggled(), Some(Toggled::Mixed));
        assert!(node.is_disabled() && node.is_read_only());
        assert_eq!(node.value(), Some("partial"));
        assert_eq!(
            node.description(),
            cfg!(target_os = "linux").then_some("partial")
        );
        assert_eq!(node.live(), Some(Live::Polite));

        let alert = Stack::new(&style)
            .id("error")
            .description("Failed to sync")
            .value("5")
            .live_region(LiveRegion::Polite)
            .live_region(LiveRegion::Assertive);
        let node = node_for(alert);
        assert_eq!(node.role(), Role::Alert);
        assert_eq!(node.description(), Some("Failed to sync"));
        assert_eq!(node.live(), Some(Live::Assertive));

        let cleared = Stack::new(&style)
            .id("field")
            .role(Role::TextInput)
            .value("private")
            .value("");
        let node = node_for(cleared);
        assert_eq!(node.value(), Some(""));
        assert_eq!(node.description().unwrap_or_default(), "");
    }
}
