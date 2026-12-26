use crate::components::{h_flex, v_flex};
use crate::controls::state_surface;
use crate::fills::Fills;
use crate::popover::{edge_color, surface_color};
use crate::theme::{Elevation, Metrics, Theme};
use crate::{BorderWidth, Identified, Radius, Sides, Stack, Style};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, CursorStyle, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Point, RenderOnce, Role, Size, Styled, Window, div, px,
};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatingFrame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl FloatingFrame {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_array([x, y, width, height]: [f32; 4]) -> Self {
        Self::new(x, y, width, height)
    }

    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.width, self.height]
    }

    pub fn is_finite(self) -> bool {
        self.to_array().iter().all(|value| value.is_finite())
    }

    #[must_use]
    pub fn clamped(self, area: Size<f32>, limits: SizeLimits) -> Self {
        let fit = |origin: f32, extent: f32, area: f32, minimum: f32, maximum: f32| {
            let ceiling = maximum.min(area).max(minimum);
            let extent = if extent.is_finite() { extent } else { minimum };
            let extent = extent.clamp(minimum, ceiling);
            let origin = if origin.is_finite() { origin } else { 0.0 };
            (origin.clamp(0.0, (area - extent).max(0.0)), extent)
        };
        let (x, width) = fit(
            self.x,
            self.width,
            area.width,
            limits.min.width,
            limits.max.width,
        );
        let (y, height) = fit(
            self.y,
            self.height,
            area.height,
            limits.min.height,
            limits.max.height,
        );
        Self::new(x, y, width, height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeLimits {
    pub min: Size<f32>,
    pub max: Size<f32>,
}

impl SizeLimits {
    pub fn new(min: Size<f32>, max: Size<f32>) -> Self {
        let sane = |value: f32, fallback: f32| {
            if value.is_nan() {
                fallback
            } else {
                value.max(0.0)
            }
        };
        let min = Size {
            width: sane(min.width, 0.0).min(16384.0),
            height: sane(min.height, 0.0).min(16384.0),
        };
        let max = Size {
            width: sane(max.width, f32::INFINITY).max(min.width),
            height: sane(max.height, f32::INFINITY).max(min.height),
        };
        Self { min, max }
    }

    pub fn at_least(width: f32, height: f32) -> Self {
        Self::new(
            Size { width, height },
            Size {
                width: f32::INFINITY,
                height: f32::INFINITY,
            },
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Edges {
    pub horizontal: Option<Side>,
    pub vertical: Option<Side>,
}

impl Edges {
    pub const LEFT: Self = Self::of(Some(Side::Start), None);
    pub const TOP: Self = Self::of(None, Some(Side::Start));
    pub const RIGHT: Self = Self::of(Some(Side::End), None);
    pub const BOTTOM: Self = Self::of(None, Some(Side::End));
    pub const TOP_LEFT: Self = Self::of(Some(Side::Start), Some(Side::Start));
    pub const TOP_RIGHT: Self = Self::of(Some(Side::End), Some(Side::Start));
    pub const BOTTOM_LEFT: Self = Self::of(Some(Side::Start), Some(Side::End));
    pub const BOTTOM_RIGHT: Self = Self::of(Some(Side::End), Some(Side::End));
    pub const ALL: [Self; 8] = [
        Self::LEFT,
        Self::TOP,
        Self::RIGHT,
        Self::BOTTOM,
        Self::TOP_LEFT,
        Self::TOP_RIGHT,
        Self::BOTTOM_LEFT,
        Self::BOTTOM_RIGHT,
    ];

    const fn of(horizontal: Option<Side>, vertical: Option<Side>) -> Self {
        Self {
            horizontal,
            vertical,
        }
    }

    pub fn cursor(self) -> CursorStyle {
        match (self.horizontal, self.vertical) {
            (Some(_), None) => CursorStyle::ResizeLeftRight,
            (None, Some(_)) => CursorStyle::ResizeUpDown,
            (Some(horizontal), Some(vertical)) if horizontal == vertical => {
                CursorStyle::ResizeUpLeftDownRight
            }
            _ => CursorStyle::ResizeUpRightDownLeft,
        }
    }

    fn name(self) -> &'static str {
        match (self.horizontal, self.vertical) {
            (Some(Side::Start), None) => "left",
            (Some(Side::End), None) => "right",
            (None, Some(Side::Start)) => "top",
            (None, Some(Side::End)) => "bottom",
            (Some(Side::Start), Some(Side::Start)) => "top-left",
            (Some(Side::End), Some(Side::Start)) => "top-right",
            (Some(Side::Start), Some(Side::End)) => "bottom-left",
            _ => "bottom-right",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatingDrag {
    pointer: Point<f32>,
    start: FloatingFrame,
    edges: Option<Edges>,
}

impl FloatingDrag {
    pub fn moving(pointer: Point<Pixels>, start: FloatingFrame) -> Self {
        Self {
            pointer: point_of(pointer),
            start,
            edges: None,
        }
    }

    pub fn resizing(pointer: Point<Pixels>, start: FloatingFrame, edges: Edges) -> Self {
        Self {
            pointer: point_of(pointer),
            start,
            edges: Some(edges),
        }
    }

    pub fn is_resize(&self) -> bool {
        self.edges.is_some()
    }

    pub fn frame_at(
        &self,
        pointer: Point<Pixels>,
        scale: f32,
        area: Size<f32>,
        limits: SizeLimits,
    ) -> FloatingFrame {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let pointer = point_of(pointer);
        let dx = (pointer.x - self.pointer.x) / scale;
        let dy = (pointer.y - self.pointer.y) / scale;
        let start = self.start;
        let Some(edges) = self.edges else {
            return FloatingFrame::new(start.x + dx, start.y + dy, start.width, start.height)
                .clamped(area, limits);
        };
        let axis = |(origin, extent): (f32, f32),
                    delta: f32,
                    side: Option<Side>,
                    area: f32,
                    (minimum, maximum): (f32, f32)| match side {
            Some(Side::End) => {
                let ceiling = maximum.min(area - origin).max(minimum);
                (origin, (extent + delta).clamp(minimum, ceiling))
            }
            Some(Side::Start) => {
                let end = origin + extent;
                let ceiling = maximum.min(end).max(minimum);
                let extent = (extent - delta).clamp(minimum, ceiling);
                (end - extent, extent)
            }
            None => (origin, extent),
        };
        let (x, width) = axis(
            (start.x, start.width),
            dx,
            edges.horizontal,
            area.width,
            (limits.min.width, limits.max.width),
        );
        let (y, height) = axis(
            (start.y, start.height),
            dy,
            edges.vertical,
            area.height,
            (limits.min.height, limits.max.height),
        );
        FloatingFrame::new(x, y, width, height).clamped(area, limits)
    }
}

fn point_of(pointer: Point<Pixels>) -> Point<f32> {
    Point::new(f32::from(pointer.x), f32::from(pointer.y))
}

#[derive(Debug, Clone)]
pub struct FloatingStack<K> {
    order: Vec<K>,
}

impl<K> Default for FloatingStack<K> {
    fn default() -> Self {
        Self { order: Vec::new() }
    }
}

impl<K: PartialEq + Clone> FloatingStack<K> {
    pub fn raise(&mut self, key: &K) -> bool {
        if self.order.last() == Some(key) {
            return false;
        }
        self.order.retain(|entry| entry != key);
        self.order.push(key.clone());
        true
    }

    pub fn remove(&mut self, key: &K) {
        self.order.retain(|entry| entry != key);
    }

    pub fn retain(&mut self, keep: impl FnMut(&K) -> bool) {
        self.order.retain(keep);
    }

    pub fn rank(&self, key: &K) -> Option<usize> {
        self.order.iter().position(|entry| entry == key)
    }

    pub fn frontmost(&self) -> Option<&K> {
        self.order.last()
    }

    pub fn iter(&self) -> impl Iterator<Item = &K> {
        self.order.iter()
    }

    pub fn sort<T>(&self, items: &mut [T], key: impl Fn(&T) -> &K) {
        items.sort_by_key(|item| self.rank(key(item)).unwrap_or(usize::MAX));
    }
}

pub(crate) fn frame<E: Styled>(card: E, theme: &Theme, metrics: Metrics) -> E {
    card.rounded(metrics.radius_xl())
        .border_1()
        .border_color(edge_color(theme))
        .bg(surface_color(theme))
        .shadow(Elevation::Modal.shadow(theme.bg))
}

pub fn minimized(style: &Style, id: impl Into<ElementId>) -> Stack<Identified> {
    let theme = &style.theme;
    let fills = Fills::new(theme);
    let button = state_surface(
        style,
        h_flex().id(id),
        Radius::MD,
        Some(theme.bg),
        fills.hover,
        fills.pressed,
    );
    Stack::from_element(style, button)
        .role(Role::Button)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(edge_color(theme))
}

type DragHandler = Rc<dyn Fn(Option<Edges>, Point<Pixels>, &mut Window, &mut App)>;
type PressHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type GripFactory = Rc<dyn Fn(CursorStyle) -> AnyElement>;

const RESIZE_EDGE: f32 = 6.0;
const RESIZE_CORNER: f32 = 12.0;

#[derive(IntoElement)]
#[must_use]
pub struct FloatingCard {
    id: ElementId,
    frame: FloatingFrame,
    unit: f32,
    framed: bool,
    resizable: bool,
    interactive: bool,
    children: Vec<AnyElement>,
    on_drag: Option<DragHandler>,
    on_press: Option<PressHandler>,
    grip: Option<GripFactory>,
    theme: Rc<Theme>,
    metrics: Metrics,
}

impl FloatingCard {
    pub fn child(self, child: impl IntoElement) -> Self {
        ParentElement::child(self, child)
    }

    pub fn children(self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        ParentElement::children(self, children)
    }

    pub fn new(
        id: impl Into<ElementId>,
        frame: FloatingFrame,
        theme: Rc<Theme>,
        metrics: Metrics,
    ) -> Self {
        Self {
            id: id.into(),
            unit: metrics.multiplier(),
            frame,
            framed: true,
            resizable: true,
            interactive: true,
            children: Vec::new(),
            on_drag: None,
            on_press: None,
            grip: None,
            theme,
            metrics,
        }
    }

    pub fn unit(mut self, unit: f32) -> Self {
        self.unit = unit;
        self
    }

    pub fn framed(mut self, framed: bool) -> Self {
        self.framed = framed;
        self
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    pub fn on_resize(
        mut self,
        handler: impl Fn(Option<Edges>, Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_drag = Some(Rc::new(handler));
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    pub fn grip(mut self, grip: impl Fn(CursorStyle) -> AnyElement + 'static) -> Self {
        self.grip = Some(Rc::new(grip));
        self
    }
}

impl ParentElement for FloatingCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FloatingCard {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let m = self.metrics;
        let FloatingFrame {
            x,
            y,
            width,
            height,
        } = self.frame;
        let handles = self
            .on_drag
            .filter(|_| self.resizable)
            .map_or_default(|handler| {
                Edges::ALL
                    .into_iter()
                    .map(|edges| resize_handle(&self.id, edges, &handler, self.grip.as_ref(), m))
                    .collect::<Vec<_>>()
            });
        let selector = self.id.to_string();
        v_flex()
            .id(self.id)
            .debug_selector(move || selector.clone())
            .absolute()
            .left(px(x * self.unit))
            .top(px(y * self.unit))
            .w(px(width * self.unit))
            .h(px(height * self.unit))
            .when(self.framed, |card| frame(card, &self.theme, m))
            .when(self.interactive, |card| {
                card.occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .when_some(
                self.on_press.filter(|_| self.interactive),
                |card, handler| {
                    card.capture_any_mouse_down(move |_, window, cx| handler(window, cx))
                },
            )
            .children(self.children)
            .children(handles)
    }
}

fn resize_handle(
    card: &ElementId,
    edges: Edges,
    handler: &DragHandler,
    grip: Option<&GripFactory>,
    m: Metrics,
) -> AnyElement {
    let edge = m.scaled(RESIZE_EDGE);
    let corner = m.scaled(RESIZE_CORNER);
    let handler = handler.clone();
    let cursor = edges.cursor();
    let corner_handle = edges.horizontal.is_some() && edges.vertical.is_some();
    let name = format!("{card}-resize-{}", edges.name());
    let selector = name.clone();
    div()
        .id(ElementId::Name(name.into()))
        .debug_selector(move || selector.clone())
        .absolute()
        .occlude()
        .cursor(cursor)
        .map(|handle| {
            if corner_handle {
                handle.size(corner)
            } else if edges.horizontal.is_some() {
                handle.top(corner).bottom(corner).w(edge)
            } else {
                handle.left(corner).right(corner).h(edge)
            }
        })
        .map(|handle| match edges.horizontal {
            Some(Side::Start) => handle.left(px(0.0)),
            Some(Side::End) => handle.right(px(0.0)),
            None => handle,
        })
        .map(|handle| match edges.vertical {
            Some(Side::Start) => handle.top(px(0.0)),
            Some(Side::End) => handle.bottom(px(0.0)),
            None => handle,
        })
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                handler(Some(edges), event.position, window, cx);
                window.prevent_default();
                cx.stop_propagation();
            },
        )
        .children(grip.map(|grip| grip(cursor)))
        .into_any_element()
}

impl std::fmt::Debug for FloatingCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloatingCard")
            .field("id", &self.id)
            .field("frame", &self.frame)
            .field("framed", &self.framed)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: f32, height: f32) -> Size<f32> {
        Size { width, height }
    }

    fn at(x: f32, y: f32) -> Point<Pixels> {
        Point::new(px(x), px(y))
    }

    #[test]
    fn a_frame_moves_back_inside_before_it_shrinks() {
        let limits = SizeLimits::at_least(100.0, 50.0);
        let frame =
            FloatingFrame::new(900.0, -20.0, 300.0, 200.0).clamped(area(1000.0, 800.0), limits);
        assert_eq!(frame, FloatingFrame::new(700.0, 0.0, 300.0, 200.0));
        let frame =
            FloatingFrame::new(10.0, 10.0, 3000.0, 20.0).clamped(area(1000.0, 800.0), limits);
        assert_eq!(frame, FloatingFrame::new(0.0, 10.0, 1000.0, 50.0));
    }

    #[test]
    fn a_window_smaller_than_the_minimum_keeps_the_minimum() {
        let frame = FloatingFrame::new(30.0, 30.0, 300.0, 300.0)
            .clamped(area(100.0, 100.0), SizeLimits::at_least(200.0, 150.0));
        assert_eq!(frame, FloatingFrame::new(0.0, 0.0, 200.0, 150.0));
    }

    #[test]
    fn broken_numbers_fall_back_to_the_limits() {
        let frame = FloatingFrame::new(f32::NAN, 5.0, f32::INFINITY, f32::NAN)
            .clamped(area(1000.0, 800.0), SizeLimits::at_least(80.0, 60.0));
        assert_eq!(frame, FloatingFrame::new(0.0, 5.0, 80.0, 60.0));
        let limits = SizeLimits::new(
            Size {
                width: -4.0,
                height: f32::NAN,
            },
            Size {
                width: 10.0,
                height: -1.0,
            },
        );
        assert_eq!(limits.min, area(0.0, 0.0));
        assert_eq!(limits.max, area(10.0, 0.0));
    }

    #[test]
    fn moving_follows_the_pointer_at_the_window_scale() {
        let drag = FloatingDrag::moving(
            at(100.0, 100.0),
            FloatingFrame::new(50.0, 50.0, 200.0, 100.0),
        );
        let frame = drag.frame_at(
            at(140.0, 80.0),
            2.0,
            area(1000.0, 800.0),
            SizeLimits::at_least(10.0, 10.0),
        );
        assert_eq!(frame, FloatingFrame::new(70.0, 40.0, 200.0, 100.0));
        let frame = drag.frame_at(
            at(-5000.0, 5000.0),
            1.0,
            area(1000.0, 800.0),
            SizeLimits::at_least(10.0, 10.0),
        );
        assert_eq!(frame, FloatingFrame::new(0.0, 700.0, 200.0, 100.0));
    }

    #[test]
    fn resizing_by_the_far_edges_stops_at_the_window() {
        let drag = FloatingDrag::resizing(
            at(0.0, 0.0),
            FloatingFrame::new(700.0, 100.0, 200.0, 100.0),
            Edges::BOTTOM_RIGHT,
        );
        let frame = drag.frame_at(
            at(500.0, 40.0),
            1.0,
            area(1000.0, 800.0),
            SizeLimits::at_least(50.0, 50.0),
        );
        assert_eq!(frame, FloatingFrame::new(700.0, 100.0, 300.0, 140.0));
    }

    #[test]
    fn resizing_by_the_near_edges_keeps_the_far_edges() {
        let drag = FloatingDrag::resizing(
            at(0.0, 0.0),
            FloatingFrame::new(100.0, 100.0, 200.0, 200.0),
            Edges::TOP_LEFT,
        );
        let limits = SizeLimits::at_least(50.0, 50.0);
        let frame = drag.frame_at(at(-40.0, 30.0), 1.0, area(1000.0, 800.0), limits);
        assert_eq!(frame, FloatingFrame::new(60.0, 130.0, 240.0, 170.0));
        let frame = drag.frame_at(at(400.0, -400.0), 1.0, area(1000.0, 800.0), limits);
        assert_eq!(frame, FloatingFrame::new(250.0, 0.0, 50.0, 300.0));
    }

    #[test]
    fn resizing_respects_the_largest_size() {
        let drag = FloatingDrag::resizing(
            at(0.0, 0.0),
            FloatingFrame::new(0.0, 0.0, 100.0, 100.0),
            Edges::RIGHT,
        );
        let limits = SizeLimits::new(area(50.0, 50.0), area(150.0, 150.0));
        let frame = drag.frame_at(at(400.0, 400.0), 1.0, area(1000.0, 800.0), limits);
        assert_eq!(frame, FloatingFrame::new(0.0, 0.0, 150.0, 100.0));
    }

    #[test]
    fn the_stack_raises_and_orders_bottom_first() {
        let mut stack = FloatingStack::default();
        assert!(stack.raise(&"a"));
        assert!(stack.raise(&"b"));
        assert!(!stack.raise(&"b"));
        assert!(stack.raise(&"a"));
        assert_eq!(stack.frontmost(), Some(&"a"));
        let mut items = vec!["new", "a", "b"];
        stack.sort(&mut items, |item| item);
        assert_eq!(items, ["b", "a", "new"]);
        stack.remove(&"a");
        assert_eq!(stack.iter().collect::<Vec<_>>(), [&"b"]);
    }

    #[test]
    fn each_edge_has_its_cursor() {
        assert_eq!(Edges::LEFT.cursor(), CursorStyle::ResizeLeftRight);
        assert_eq!(Edges::BOTTOM.cursor(), CursorStyle::ResizeUpDown);
        assert_eq!(Edges::TOP_LEFT.cursor(), CursorStyle::ResizeUpLeftDownRight);
        assert_eq!(
            Edges::BOTTOM_LEFT.cursor(),
            CursorStyle::ResizeUpRightDownLeft
        );
    }
}
