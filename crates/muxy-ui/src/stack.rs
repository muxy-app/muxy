use crate::drag::{self, GrabState, Pointer, SliderPress};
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
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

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
    use gpui::{
        Div, Element, FocusHandle, InteractiveElement, ParentElement, ScrollHandle, Stateful,
        StatefulInteractiveElement, Styled,
    };

    pub trait Sealed: 'static {
        type Element: Element + Styled + InteractiveElement + ParentElement;

        fn attach(
            element: &mut Self::Element,
            focus: Option<&FocusHandle>,
            scroll: Option<&ScrollHandle>,
        );
    }

    impl Sealed for super::Plain {
        type Element = Div;

        fn attach(_: &mut Div, _: Option<&FocusHandle>, _: Option<&ScrollHandle>) {}
    }

    impl Sealed for super::Identified {
        type Element = Stateful<Div>;

        fn attach(
            element: &mut Stateful<Div>,
            focus: Option<&FocusHandle>,
            scroll: Option<&ScrollHandle>,
        ) {
            if focus.is_none() && scroll.is_none() {
                return;
            }
            let mut attached = std::mem::replace(element, gpui::div().id(0_usize));
            if let Some(focus) = focus {
                attached = attached.track_focus(focus);
            }
            if let Some(scroll) = scroll {
                attached = attached.track_scroll(scroll);
            }
            *element = attached;
        }
    }
}

pub trait StackState: sealed::Sealed {}

impl StackState for Plain {}
impl StackState for Identified {}

type WindowPress = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
type MeasureStrip = Rc<dyn Fn(&[Bounds<Pixels>], Bounds<Pixels>) -> bool>;

#[derive(Default)]
struct WindowGestures {
    presses: Vec<WindowPress>,
    drags: Vec<drag::Capture>,
}

#[derive(Default)]
enum MouseBlocking {
    #[default]
    None,
    All,
    ExceptScroll,
}

type Gesture = Box<dyn FnOnce(&gpui::GlobalElementId, Bounds<Pixels>, &mut Window)>;

#[derive(Default)]
struct Options {
    gesture: Option<Gesture>,
    window_gestures: Option<Box<WindowGestures>>,
    measure_strip: Option<MeasureStrip>,
    window_cursor: Option<Cursor>,
    mouse_blocking: MouseBlocking,
    has_role: bool,
    has_description: bool,
    order: Option<i32>,
    live: Option<Live>,
    focus: Option<FocusHandle>,
    tab_index: Option<isize>,
    tab_stop: Option<bool>,
    key_context: Option<Box<KeyContext>>,
    scroll_region: Option<ScrollRegion>,
    revealed: Option<Revealed>,
}

struct ScrollRegion {
    axis: ScrollAxis,
    handle: Option<gpui::ScrollHandle>,
    indicator: bool,
    indicator_edge: Option<Rc<std::cell::Cell<Pixels>>>,
}

struct Revealed {
    focus: Option<FocusHandle>,
    scroll: Option<gpui::ScrollHandle>,
}

#[derive(Default)]
struct RevealState {
    focus: Option<FocusHandle>,
    scroll: Option<gpui::ScrollHandle>,
    focused: bool,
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

    fn paint_gesture(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        if let Some(cursor) = self.options.window_cursor {
            window.set_window_cursor_style(cursor);
        }
        if let Some(gestures) = &mut self.options.window_gestures {
            for drag in &gestures.drags {
                drag.cancel(window, true);
            }
            for press in gestures.presses.drain(..) {
                window.on_mouse_event(move |event, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        press(event, window, cx);
                    }
                });
            }
        }
        if let (Some(gesture), Some(id)) = (self.options.gesture.take(), id) {
            gesture(id, bounds, window);
        }
    }

    fn after_paint(&mut self, window: &mut Window) {
        if let Some(gestures) = self.options.window_gestures.take() {
            for drag in gestures.drags {
                drag.consume(window);
            }
        }
    }

    fn prepare(&mut self) {
        match self.options.mouse_blocking {
            MouseBlocking::None => {}
            MouseBlocking::All => self.element.interactivity().occlude_mouse(),
            MouseBlocking::ExceptScroll => self.element.interactivity().block_mouse_except_scroll(),
        }
    }

    fn owns_focus(&self) -> bool {
        self.options.focus.is_none()
            && (self.options.tab_index.is_some() || self.options.tab_stop.is_some())
    }

    fn reveals(&self) -> bool {
        self.options.focus.is_some() || self.owns_focus() || self.options.scroll_region.is_some()
    }

    fn attach_reveal(&mut self, id: &gpui::GlobalElementId, window: &mut Window, cx: &mut App) {
        let reveals = self.reveals();
        let owns_focus = self.owns_focus();
        let owns_scroll = self
            .options
            .scroll_region
            .as_ref()
            .is_some_and(|region| region.handle.is_none());
        let (focus, scroll) = window.with_element_state::<RevealState, _>(id, |state, _| {
            let mut state = state.unwrap_or_default();
            state.focused &= reveals;
            if owns_focus && state.focus.is_none() {
                state.focus = Some(cx.focus_handle());
            }
            if owns_scroll && state.scroll.is_none() {
                state.scroll = Some(gpui::ScrollHandle::new());
            }
            let focus = state.focus.clone().filter(|_| owns_focus);
            let scroll = state.scroll.clone().filter(|_| owns_scroll);
            ((focus, scroll), state)
        });
        if !reveals {
            return;
        }
        let focus = focus.map(|mut focus| {
            if let Some(index) = self.options.tab_index {
                focus = focus.tab_index(index);
            }
            if let Some(tab_stop) = self.options.tab_stop {
                focus = focus.tab_stop(tab_stop);
            }
            focus
        });
        S::attach(&mut self.element, focus.as_ref(), scroll.as_ref());
        self.options.revealed = Some(Revealed {
            focus: focus.or_else(|| self.options.focus.clone()),
            scroll: scroll.or_else(|| {
                self.options
                    .scroll_region
                    .as_ref()
                    .and_then(|region| region.handle.clone())
            }),
        });
    }

    fn reveal(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        bounds: Bounds<Pixels>,
        earlier: Option<Bounds<Pixels>>,
        window: &mut Window,
    ) {
        let (Some(id), Some(revealed)) = (id, &self.options.revealed) else {
            return;
        };
        if let (Some(handle), Some(region)) = (&revealed.scroll, &self.options.scroll_region) {
            if let Some(target) = window.take_autoscroll() {
                let moved = scroll::reveal(handle, region.axis, bounds, target);
                if moved != target {
                    window.on_next_frame(|window, _| window.refresh());
                }
                window.request_autoscroll(moved.intersect(&bounds));
            } else if let Some(earlier) = earlier {
                window.request_autoscroll(earlier);
            }
        }
        if let Some(focus) = &revealed.focus {
            let focused = focus.is_focused(window);
            let gained = window.with_element_state::<RevealState, _>(id, |state, _| {
                let mut state = state.unwrap_or_default();
                let gained = focused && !state.focused;
                state.focused = focused;
                (gained, state)
            });
            if gained {
                window.request_autoscroll(bounds);
            }
        }
    }

    fn paint_indicator(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let (Some(revealed), Some(region)) = (&self.options.revealed, &self.options.scroll_region)
        else {
            return;
        };
        let Some(handle) = revealed.scroll.as_ref().filter(|_| region.indicator) else {
            return;
        };
        let right = region
            .indicator_edge
            .as_ref()
            .map_or(bounds.right(), |edge| edge.get());
        let bounds = Bounds::from_corners(bounds.origin, gpui::point(right, bounds.bottom()));
        if let Some(thumb) = scroll::indicator(handle, bounds, &self.style.theme) {
            window.paint_quad(thumb);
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

fn deferred_priority(order: i32) -> usize {
    (order ^ i32::MIN).cast_unsigned() as usize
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

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui::A11ySubtreeBuilder,
    ) {
        Element::a11y_synthetic_children(&mut self.element, prepaint, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        self.prepare();
        if let Some(id) = id {
            self.attach_reveal(id, window, cx);
        }
        self.element.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let earlier = self
            .options
            .revealed
            .as_ref()
            .is_some_and(|revealed| revealed.scroll.is_some())
            .then(|| window.take_autoscroll())
            .flatten();
        let prepaint = self
            .element
            .prepaint(id, inspector_id, bounds, state, window, cx);
        self.reveal(id, bounds, earlier, window);
        prepaint
    }

    fn paint(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_gesture(id, bounds, window);
        self.element
            .paint(id, inspector_id, bounds, state, prepaint, window, cx);
        self.paint_indicator(bounds, window);
        self.after_paint(window);
    }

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
            gpui::deferred(element)
                .with_priority(deferred_priority(order))
                .into_any_element()
        } else {
            element.into_any_element()
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PanStart {
    origin: Point<Pixels>,
    offset: Point<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct PanState(Rc<GrabState<PanStart>>);

impl PanState {
    fn offset(&self, position: Point<Pixels>, side: Pixels) -> Option<Point<f32>> {
        let start = self.0.read(|start| *start)?;
        let side = f32::from(side);
        if side <= 0.0 {
            return None;
        }
        Some(gpui::point(
            start.offset.x + f32::from(position.x - start.origin.x) / side,
            start.offset.y + f32::from(position.y - start.origin.y) / side,
        ))
    }
}

impl Stack<Identified> {
    pub(crate) fn gesture(
        mut self,
        paint: impl FnOnce(&gpui::GlobalElementId, Bounds<Pixels>, &mut Window) + 'static,
    ) -> Self {
        self.options.gesture = Some(Box::new(paint));
        self
    }

    pub fn draggable_without_preview<T: 'static>(self, payload: T) -> Self {
        use gpui::AppContext;
        self.draggable(payload, |_, _, _, cx| cx.new(|_| gpui::Empty))
    }

    pub fn track_drag(
        self,
        active: impl Fn(&App) -> bool + 'static,
        update: impl Fn(&Point<Pixels>, &mut Window, &mut App) + 'static,
        finish: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.gesture(move |_, _, window| {
            drag::capture_drag(window, move |pointer, window, cx| {
                if !active(cx) {
                    return false;
                }
                if let Pointer::Moved(at) | Pointer::Released(at) = pointer {
                    update(&at, window, cx);
                }
                if !matches!(pointer, Pointer::Moved(_)) {
                    finish(&(), window, cx);
                }
                true
            });
        })
    }

    pub fn pan(
        mut self,
        state: &PanState,
        offset: impl Fn(&App) -> Option<Point<f32>> + 'static,
        side: Pixels,
        update: impl Fn(&Point<f32>, &mut Window, &mut App) + 'static,
    ) -> Self {
        let start = state.clone();
        let tracking = state.clone();
        self.element = self
            .element
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                if cx.has_global::<SliderPress>() {
                    return;
                }
                start.0.set(offset(cx).map(|offset| PanStart {
                    origin: event.position,
                    offset,
                }));
                cx.stop_propagation();
            })
            .on_mouse_move(move |event, window, cx| {
                if event.pressed_button == Some(MouseButton::Left)
                    && let Some(offset) = tracking.offset(event.position, side)
                {
                    update(&offset, window, cx);
                }
            });
        let grab = state.0.clone();
        self.gesture(move |id, _, window| {
            grab.track(id, window, |_, _, _, _| false, |_, _| {});
        })
    }

    pub fn slider_drag(
        mut self,
        drag: &crate::controls::SliderDrag,
        update: impl Fn(&f32, &mut Window, &mut App) + 'static,
        finish: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Self {
        let tracking = drag.clone();
        self.element = self.element.on_mouse_move(move |event, window, cx| {
            if event.pressed_button == Some(MouseButton::Left)
                && let Some(bounds) = tracking.bounds()
            {
                update(
                    &crate::controls::fraction_at(bounds, event.position),
                    window,
                    cx,
                );
            }
        });
        let drag = drag.clone();
        self.gesture(move |id, _, window| {
            SliderPress::track(id, window, drag.clone());
            drag.0.track(
                id,
                window,
                |_, _, _, _| false,
                move |window, cx| finish(&(), window, cx),
            );
        })
    }
}

impl Stack {
    pub fn measure_strip(
        mut self,
        report: impl Fn(&[Bounds<Pixels>], Bounds<Pixels>) -> bool + 'static,
    ) -> Self {
        let previous = self.options.measure_strip.take();
        let report: MeasureStrip = Rc::new(move |bounds, clip| {
            let refresh = previous
                .as_ref()
                .is_some_and(|observer| observer(bounds, clip));
            report(bounds, clip) || refresh
        });
        self.options.measure_strip = Some(report.clone());
        self.element = self
            .element
            .on_children_prepainted(move |bounds, window, _| {
                if report(&bounds, window.content_mask().bounds) {
                    window.request_animation_frame();
                }
            });
        self
    }

    pub fn measure_children(self, report: impl Fn(&[Bounds<Pixels>]) + 'static) -> Self {
        self.measure_strip(move |bounds, _| {
            report(bounds);
            false
        })
    }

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

        pub fn corner(mut self, corner: Corner, radius: Radius) -> Self {
            let radius = self.style.radius(radius);
            self.element = match corner {
                Corner::TopLeft => self.element.rounded_tl(radius),
                Corner::TopRight => self.element.rounded_tr(radius),
                Corner::BottomLeft => self.element.rounded_bl(radius),
                Corner::BottomRight => self.element.rounded_br(radius),
            };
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
            if cfg!(any(test, feature = "test-support")) {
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
            self.value_only(value)
        }

        pub fn value_only(mut self, value: impl Into<SharedString>) -> Self {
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
            self.element = self.element.text_color(self.style.ink(paint));
            self
        }
    };
}

impl StateStyle<'_> {
    pub(crate) fn ring(mut self, shadows: Vec<gpui::BoxShadow>) -> Self {
        self.element = self.element.shadow(shadows);
        self
    }

    pub fn focus_ring(self, inset: bool) -> Self {
        let shadows = crate::controls::focus_ring(self.style, inset);
        self.ring(shadows)
    }

    pub fn padding_on(mut self, sides: Sides, padding: Space) -> Self {
        set_edges(
            &mut self.element.style().padding,
            sides,
            self.style.space(padding).into(),
        );
        self
    }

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
mod cutout;
mod image;
mod layer;
mod scroll;
mod text;

pub use anchored::{Anchor, AnchorPosition, Anchored};
pub use cutout::Cutout;
pub use image::{Bitmap, ImageFit};
pub use scroll::{ScrollAxis, ScrollState};
pub use text::Span;

primitive!(Stack);
primitive!(Drawing);
primitive!(Grid);
primitive!(VirtualList);
primitive!(CachedRegion);
primitive!(Responsive);
primitive!(Layer, children: Vec<(i32, AnyElement)>);
primitive!(Spacer);
primitive!(Measure);
primitive!(Image, source: image::Source, fit: ImageFit, radius: gpui::Corners<Pixels>);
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
    pub fn on_window_press(
        mut self,
        handler: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.options
            .window_gestures
            .get_or_insert_default()
            .presses
            .push(Box::new(press_handler(handler)));
        self
    }

    pub fn move_drag(
        mut self,
        active: impl Fn(gpui::WindowId, &App) -> bool + 'static,
        handler: impl Fn(Pointer, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.options
            .window_gestures
            .get_or_insert_default()
            .drags
            .push(drag::Capture::move_drag(active, handler));
        self
    }

    pub fn window_cursor(mut self, cursor: Cursor) -> Self {
        self.options.window_cursor = Some(cursor);
        self
    }

    pub fn block_mouse_except_scroll(mut self) -> Self {
        self.options.mouse_blocking = MouseBlocking::ExceptScroll;
        self
    }

    pub fn over_scroll_bars(self) -> Self {
        #[cfg(target_os = "macos")]
        let this = self.child(crate::press_area::over_scroll_bars());
        #[cfg(not(target_os = "macos"))]
        let this = self;
        this
    }

    pub fn flex_layout(mut self, direction: Direction) -> Self {
        self.element = self.element.flex();
        self.direction(direction)
    }

    pub fn shadows(mut self, layers: impl IntoIterator<Item = crate::Shadow>) -> Self {
        self.element = self.element.shadow(
            layers
                .into_iter()
                .map(|layer| gpui::BoxShadow {
                    inset: false,
                    color: layer.color,
                    offset: layer.offset,
                    blur_radius: layer.blur,
                    spread_radius: layer.spread,
                })
                .collect::<Vec<_>>(),
        );
        self
    }

    pub fn floating_card(mut self) -> Self {
        self.element = crate::floating::frame(self.element, &self.style.theme, self.style.metrics);
        self
    }

    pub fn large_shadow(mut self) -> Self {
        self.element = self.element.shadow_lg();
        self
    }

    container!();
    composition!();
}

impl Drawing {
    pub fn new(
        style: &Style,
        draw: impl FnOnce(Bounds<Pixels>, &mut crate::DrawingContext<'_>) + 'static,
    ) -> Self {
        Self::measured(style, |_| (), draw)
    }

    pub fn measured(
        style: &Style,
        measure: impl FnOnce(Bounds<Pixels>) + 'static,
        draw: impl FnOnce(Bounds<Pixels>, &mut crate::DrawingContext<'_>) + 'static,
    ) -> Self {
        let palette = style.clone();
        let content = gpui::canvas(
            move |bounds, _, _| measure(bounds),
            move |bounds, (), window, _| {
                draw(
                    bounds,
                    &mut crate::DrawingContext {
                        style: &palette,
                        window,
                    },
                );
            },
        );
        Self {
            style: style.clone(),
            element: div().child(content.size_full()),
            options: Options::default(),
        }
    }
}

impl<S: StackState> Drawing<S> {
    dimensions!();
    layout!();
}

impl Grid {
    pub fn new(style: &Style, columns: u16) -> Self {
        Self {
            style: style.clone(),
            element: div().grid().grid_cols(columns.max(1)),
            options: Options::default(),
        }
    }
}

impl<S: StackState> Grid<S> {
    container!();
    composition!();
}

impl Grid<Identified> {
    identified_interactions!();
}

impl CachedRegion {
    pub fn full_size(view: impl Into<AnyView>) -> AnyElement {
        view.into()
            .cached(StyleRefinement::default().size_full().min_w_0().min_h_0())
            .into_any_element()
    }

    pub fn new(style: &Style, view: impl Into<AnyView>) -> Self {
        let view = view.into().cached(StyleRefinement::default().size_full());
        Self {
            style: style.clone(),
            element: div().child(view),
            options: Options::default(),
        }
    }
}

impl<S: StackState> CachedRegion<S> {
    dimensions!();

    pub fn fixed(mut self) -> Self {
        self.element = self.element.flex_none();
        self
    }

    pub fn flexible(mut self) -> Self {
        self.element = self.element.flex_1().min_w_0().min_h_0();
        self
    }
}

impl Responsive {
    pub fn new(
        style: &Style,
        build: impl FnOnce(gpui::Size<Pixels>, &mut App) -> AnyElement + 'static,
        after_layout: impl FnOnce() + 'static,
    ) -> Self {
        Self::measuring(style, |size, _, cx| build(size, cx), after_layout)
    }

    pub fn measuring(
        style: &Style,
        build: impl FnOnce(gpui::Size<Pixels>, &mut Window, &mut App) -> AnyElement + 'static,
        after_layout: impl FnOnce() + 'static,
    ) -> Self {
        let content = gpui::canvas(
            move |bounds, window, cx| {
                let mut content = build(bounds.size, window, cx);
                content.layout_as_root(bounds.size.into(), window, cx);
                content.prepaint_at(bounds.origin, window, cx);
                after_layout();
                content
            },
            |_, mut content, window, cx| content.paint(window, cx),
        );
        Self {
            style: style.clone(),
            element: div().size_full().child(content.size_full()),
            options: Options::default(),
        }
    }
}

impl VirtualList {
    pub fn new(
        style: &Style,
        state: &crate::VirtualListState,
        render: impl FnMut(usize, &dyn Fn(&FocusHandle) -> bool, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self::inset(style, state, Space::ZERO, render)
    }

    pub fn inset(
        style: &Style,
        state: &crate::VirtualListState,
        sides: Space,
        mut render: impl FnMut(usize, &dyn Fn(&FocusHandle) -> bool, &mut App) -> AnyElement + 'static,
    ) -> Self {
        let list = gpui::list(state.0.clone(), move |index, window, cx| {
            render(index, &|handle| handle.is_focused(window), cx)
        });
        Self {
            style: style.clone(),
            element: div().child(list.size_full().px(style.space(sides))),
            options: Options::default(),
        }
    }
}

impl<S: StackState> VirtualList<S> {
    dimensions!();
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
    indicator: bool,
    indicator_edge: Option<Rc<std::cell::Cell<Pixels>>>,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabPlacement<T> {
    pub window: gpui::WindowId,
    pub tab: T,
    pub bounds: Bounds<Pixels>,
    pub scale: f32,
}

mod sidebar_edge;
pub use sidebar_edge::{EdgeEvent, SidebarEdge};

impl Measure {
    pub fn tab<T: 'static>(
        style: &Style,
        tab: T,
        report: impl FnOnce(TabPlacement<T>) + 'static,
    ) -> Self {
        Self::during_layout(style, move |bounds, window, _| {
            report(TabPlacement {
                window: window.window_handle().window_id(),
                tab,
                bounds,
                scale: window.scale_factor(),
            });
        })
    }

    pub fn drop_zone(
        style: &Style,
        report: impl FnOnce(gpui::WindowId, Bounds<Pixels>) + 'static,
    ) -> Self {
        Self::during_layout(style, move |bounds, window, _| {
            report(
                window.window_handle().window_id(),
                bounds.intersect(&window.content_mask().bounds),
            );
        })
    }

    pub fn width_changes(
        style: &Style,
        width: Rc<std::cell::Cell<Pixels>>,
        tolerance: Pixels,
        owner: gpui::EntityId,
    ) -> Self {
        Self::during_layout(style, move |bounds, _, cx| {
            if (width.get() - bounds.size.width).abs() > tolerance {
                width.set(bounds.size.width);
                cx.defer(move |cx| cx.notify(owner));
            }
        })
    }

    #[track_caller]
    pub fn autoscroll(style: &Style, margin: Pixels) -> Self {
        Self::during_layout(style, move |bounds, window, _| {
            window.request_autoscroll(bounds.dilate(margin));
        })
    }

    pub fn bounds_changes(
        style: &Style,
        known: Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
        owner: gpui::EntityId,
    ) -> Self {
        Self::during_layout(style, move |bounds, _, cx| {
            if known.replace(Some(bounds)) != Some(bounds) {
                cx.defer(move |cx| cx.notify(owner));
            }
        })
    }

    pub fn reveal(
        style: &Style,
        focus: FocusHandle,
        pending: Rc<std::cell::Cell<bool>>,
        requested: bool,
    ) -> Self {
        Self::during_layout(style, move |bounds, window, cx| {
            if pending.get() && focus.contains_focused(window, cx) {
                pending.set(false);
                window.request_autoscroll(bounds);
            } else if requested {
                window.request_autoscroll(bounds);
            }
        })
    }

    pub(crate) fn during_layout(
        style: &Style,
        report: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            style: style.clone(),
            element: div()
                .absolute()
                .inset_0()
                .child(gpui::canvas(report, |_, (), _, _| ()).size_full()),
            options: Options::default(),
        }
    }

    #[track_caller]
    pub fn height_changes(
        style: &Style,
        known: Option<Pixels>,
        report: impl FnOnce(Pixels, &mut App) + 'static,
    ) -> Self {
        Self::during_layout(style, move |bounds, _, cx| {
            let height = bounds.size.height;
            if known.is_none_or(|known| (known - height).abs() > gpui::px(0.5)) {
                cx.defer(move |cx| report(height, cx));
            }
        })
    }

    #[track_caller]
    pub fn new(style: &Style, report: impl FnOnce(Bounds<Pixels>) + 'static) -> Self {
        Self::during_layout(style, move |bounds, _, _| report(bounds))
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

leaf!(Grid);
leaf!(Drawing);
leaf!(VirtualList);
leaf!(CachedRegion);
leaf!(Responsive);
leaf!(Spacer);
leaf!(Measure);

impl Stack<Identified> {
    pub fn stop_mouse_buttons(mut self) -> Self {
        for button in MouseButton::all() {
            self.element = self
                .element
                .on_mouse_down(button, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(button, |_, _, cx| cx.stop_propagation());
        }
        self
    }

    pub(crate) fn release_inside_or_outside(
        mut self,
        button: MouseButton,
        handler: impl Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static + Clone,
    ) -> Self {
        self.element = self
            .element
            .on_mouse_up(button, handler.clone())
            .on_mouse_up_out(button, handler);
        self
    }
}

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
