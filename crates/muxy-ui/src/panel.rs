use crate::bars::{BarState, bar_face, bar_surface};
use crate::components::{IconGlyph, h_flex, v_flex};
use crate::controls::state_surface;
use crate::drag::{Pointer, capture_drag};
use crate::fills::{Fills, Strengths};
use crate::icon::Icon;
use crate::popover::edge_color;
use crate::theme::{Elevation, Metrics, Theme};
use crate::{Align, Identified, Length, Radius, Sides, Space, Stack, Style, TextStyle, tr};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, CursorStyle, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, RenderOnce, Role,
    SharedString, Styled, Window, div, px,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PanelId(String);

impl PanelId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for PanelId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for PanelId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[must_use]
pub enum PanelPosition {
    Right,
    Bottom,
}

impl PanelPosition {
    pub fn moved(self) -> Self {
        match self {
            Self::Right => Self::Bottom,
            Self::Bottom => Self::Right,
        }
    }

    pub fn resize_cursor(self) -> CursorStyle {
        match self {
            Self::Right => CursorStyle::ResizeLeftRight,
            Self::Bottom => CursorStyle::ResizeUpDown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[must_use]
pub enum PanelMode {
    Pinned,
    Floating,
}

impl PanelMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Pinned => Self::Floating,
            Self::Floating => Self::Pinned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelPlacement {
    pub id: PanelId,
    pub position: PanelPosition,
    pub mode: PanelMode,
}

impl PanelPlacement {
    pub fn new(id: impl Into<PanelId>, position: PanelPosition, mode: PanelMode) -> Self {
        Self {
            id: id.into(),
            position,
            mode,
        }
    }
}

#[derive(Debug, Default)]
pub struct PanelHost {
    placement: Option<PanelPlacement>,
}

impl PanelHost {
    pub fn place(&mut self, placement: PanelPlacement) -> Option<PanelId> {
        let previous = self.placement.replace(placement)?;
        self.placement(&previous.id)
            .is_none()
            .then_some(previous.id)
    }

    pub fn remove(&mut self, id: &PanelId) -> Option<PanelPlacement> {
        self.placement.take_if(|placement| &placement.id == id)
    }

    pub fn placement(&self, id: &PanelId) -> Option<&PanelPlacement> {
        self.placement
            .as_ref()
            .filter(|placement| &placement.id == id)
    }

    pub fn is_empty(&self) -> bool {
        self.placement.is_none()
    }

    pub fn len(&self) -> usize {
        usize::from(self.placement.is_some())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelSizeBounds {
    pub minimum: f32,
    pub maximum: f32,
}

impl PanelSizeBounds {
    pub fn new(minimum: f32, maximum: f32) -> Self {
        let minimum = finite_or_zero(minimum).max(0.0);
        let maximum = finite_or_zero(maximum).max(minimum);
        Self { minimum, maximum }
    }

    pub fn clamp(self, dimension: f32) -> f32 {
        if dimension.is_finite() {
            dimension.clamp(self.minimum, self.maximum)
        } else {
            self.minimum
        }
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLayout {
    pub position: PanelPosition,
    pub mode: PanelMode,
    dimension: f32,
}

impl PanelLayout {
    pub fn new(
        position: PanelPosition,
        mode: PanelMode,
        dimension: f32,
        bounds: PanelSizeBounds,
    ) -> Self {
        Self {
            position,
            mode,
            dimension: bounds.clamp(dimension),
        }
    }

    pub fn dimension(self) -> f32 {
        self.dimension
    }

    pub fn consumed_width(self) -> f32 {
        if self.mode == PanelMode::Pinned && self.position == PanelPosition::Right {
            self.dimension
        } else {
            0.0
        }
    }

    pub fn consumed_height(self) -> f32 {
        if self.mode == PanelMode::Pinned && self.position == PanelPosition::Bottom {
            self.dimension
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelResize {
    position: PanelPosition,
    start_dimension: f32,
    start_pointer: Point<f32>,
    bounds: PanelSizeBounds,
}

impl PanelResize {
    pub fn new(
        position: PanelPosition,
        start_dimension: f32,
        start_pointer: Point<f32>,
        bounds: PanelSizeBounds,
    ) -> Self {
        Self {
            position,
            start_dimension: bounds.clamp(start_dimension),
            start_pointer,
            bounds,
        }
    }

    pub fn dimension_at(self, pointer: Point<f32>) -> f32 {
        let delta = match self.position {
            PanelPosition::Right => self.start_pointer.x - pointer.x,
            PanelPosition::Bottom => self.start_pointer.y - pointer.y,
        };
        self.bounds.clamp(self.start_dimension + delta)
    }
}

#[derive(Debug, Clone, Default)]
pub struct PanelResizeState {
    active: Rc<RefCell<Option<PanelResize>>>,
}

impl PanelResizeState {
    pub fn begin(&self, resize: PanelResize) {
        self.active.borrow_mut().replace(resize);
    }

    pub fn dimension_at(&self, pointer: Point<f32>) -> Option<f32> {
        self.active
            .borrow()
            .as_ref()
            .map(|resize| resize.dimension_at(pointer))
    }

    pub fn end(&self) -> bool {
        self.active.borrow_mut().take().is_some()
    }

    pub fn is_active(&self) -> bool {
        self.active.borrow().is_some()
    }
}

#[derive(Debug, Clone)]
pub struct PanelSizing {
    layout: PanelLayout,
    bounds: PanelSizeBounds,
    resize_state: PanelResizeState,
}

impl PanelSizing {
    pub fn new(
        placement: &PanelPlacement,
        dimension: f32,
        bounds: PanelSizeBounds,
        resize_state: PanelResizeState,
    ) -> Self {
        Self {
            layout: PanelLayout::new(placement.position, placement.mode, dimension, bounds),
            bounds,
            resize_state,
        }
    }

    pub fn layout(&self) -> PanelLayout {
        self.layout
    }

    pub fn resize_state(&self) -> &PanelResizeState {
        &self.resize_state
    }
}

pub use crate::Style as PanelStyle;

type PanelActionHandler = Rc<dyn Fn(&mut Window, &mut App)>;

enum PanelActionContent {
    Icon(Icon),
    Glyph(AnyElement),
    Element(AnyElement),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelControl {
    Move(PanelPosition),
    Mode(PanelMode),
    Detach(bool),
    Close,
}

impl PanelControl {
    fn appearance(self) -> (SharedString, Icon) {
        match self {
            Self::Move(PanelPosition::Right) => (tr!("Move to Bottom"), Icon::PanelBottom),
            Self::Move(PanelPosition::Bottom) => (tr!("Move to Right"), Icon::PanelRight),
            Self::Mode(PanelMode::Pinned) => (tr!("Float Panel"), Icon::PinOff),
            Self::Mode(PanelMode::Floating) => (tr!("Dock Panel"), Icon::Pin),
            Self::Detach(false) => (tr!("Pop Out Panel"), Icon::Maximize),
            Self::Detach(true) => (tr!("Dock Panel"), Icon::PanelRight),
            Self::Close => (tr!("Close"), Icon::X),
        }
    }
}

#[must_use]
pub struct PanelAction {
    id: ElementId,
    label: SharedString,
    shortcut: Option<SharedString>,
    content: PanelActionContent,
    focus_handle: FocusHandle,
    handler: PanelActionHandler,
    selected: bool,
}

impl PanelAction {
    pub fn control(
        id: impl Into<ElementId>,
        control: PanelControl,
        focus_handle: FocusHandle,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let (label, icon) = control.appearance();
        Self::icon(id, label, icon, focus_handle, handler)
    }

    pub fn icon(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        icon: Icon,
        focus_handle: FocusHandle,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(
            id.into(),
            label.into(),
            PanelActionContent::Icon(icon),
            focus_handle,
            Rc::new(handler),
        )
    }

    pub fn glyph(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: impl IntoElement,
        focus_handle: FocusHandle,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(
            id.into(),
            label.into(),
            PanelActionContent::Glyph(glyph.into_any_element()),
            focus_handle,
            Rc::new(handler),
        )
    }

    pub fn element(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        element: impl IntoElement,
        focus_handle: FocusHandle,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(
            id.into(),
            label.into(),
            PanelActionContent::Element(element.into_any_element()),
            focus_handle,
            Rc::new(handler),
        )
    }

    fn new(
        id: ElementId,
        label: SharedString,
        content: PanelActionContent,
        focus_handle: FocusHandle,
        handler: PanelActionHandler,
    ) -> Self {
        Self {
            id,
            label,
            shortcut: None,
            content,
            focus_handle: focus_handle.tab_stop(true),
            handler,
            selected: false,
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn shortcut(mut self, key: Option<SharedString>) -> Self {
        self.shortcut = key;
        self
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct PanelChrome {
    title: SharedString,
    icon: Option<AnyElement>,
    focus_handle: FocusHandle,
    move_action: Option<PanelAction>,
    mode_action: Option<PanelAction>,
    detach_action: Option<PanelAction>,
    close_action: Option<PanelAction>,
    trailing_actions: Vec<PanelAction>,
    tooltip_cover: Option<crate::components::TooltipCover>,
    theme: Rc<Theme>,
    metrics: Metrics,
}

impl PanelChrome {
    #[allow(
        clippy::similar_names,
        reason = "Move and mode are distinct named panel actions."
    )]
    pub fn new(
        title: impl Into<SharedString>,
        icon: Option<AnyElement>,
        focus_handle: FocusHandle,
        move_action: PanelAction,
        mode_action: PanelAction,
        close_action: PanelAction,
        style: PanelStyle,
    ) -> Self {
        Self {
            title: title.into(),
            icon,
            focus_handle,
            move_action: Some(move_action),
            mode_action: Some(mode_action),
            detach_action: None,
            close_action: Some(close_action),
            trailing_actions: Vec::new(),
            tooltip_cover: None,
            theme: style.theme,
            metrics: style.metrics,
        }
    }

    pub fn with_trailing_action(mut self, action: PanelAction) -> Self {
        self.trailing_actions.push(action);
        self
    }

    pub fn cover_tooltips(mut self, cover: impl Fn(gpui::Bounds<Pixels>) + 'static) -> Self {
        self.tooltip_cover = Some(Rc::new(cover));
        self
    }

    pub fn with_detach_action(mut self, action: PanelAction) -> Self {
        self.detach_action = Some(action);
        self
    }

    pub fn without_move_action(mut self) -> Self {
        self.move_action = None;
        self
    }

    pub fn without_mode_action(mut self) -> Self {
        self.mode_action = None;
        self
    }

    pub fn without_close_action(mut self) -> Self {
        self.close_action = None;
        self
    }
}

impl RenderOnce for PanelChrome {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = Style::new(self.theme.clone(), self.metrics);
        let actions = self
            .trailing_actions
            .into_iter()
            .chain(self.move_action)
            .chain(self.mode_action)
            .chain(self.detach_action)
            .chain(self.close_action)
            .map(|action| panel_action(action, &style, self.tooltip_cover.as_ref()));
        let mut title = h_flex()
            .flex_row()
            .gap(self.metrics.spacing2())
            .min_w(px(0.0))
            .flex_grow(1.);
        if let Some(icon) = self.icon {
            title = title.child(div().flex_none().child(icon));
        }
        title = title.child(
            div()
                .min_w(px(0.0))
                .truncate()
                .text_size(self.metrics.font_body())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(self.theme.fg)
                .child(crate::accessibility::label("panel-title", self.title)),
        );

        h_flex()
            .flex_row()
            .flex_none()
            .h(self.metrics.scaled(33.0))
            .pl(self.metrics.spacing4())
            .pr(self.metrics.spacing2())
            .border_b_1()
            .border_color(self.theme.border)
            .track_focus(&self.focus_handle)
            .child(title)
            .children(actions)
    }
}

fn panel_action(
    action: PanelAction,
    style: &Style,
    cover: Option<&crate::components::TooltipCover>,
) -> AnyElement {
    let PanelAction {
        id,
        label,
        shortcut,
        content,
        focus_handle,
        handler,
        selected,
    } = action;
    let theme = &style.theme;
    let selector = SharedString::from(id.to_string());
    let tooltip = shortcut.map_or_else(
        || label.clone(),
        |key| crate::shortcuts::with_key(&label, &key),
    );
    let state = if selected {
        BarState::Current
    } else {
        BarState::Rest
    };
    let button = match content {
        PanelActionContent::Icon(icon) => bar_surface(style, theme, id, label, state, |theme| {
            IconGlyph::new(icon, style.metrics.font_emphasis(), theme.fg)
        }),
        PanelActionContent::Glyph(glyph) => bar_surface(style, theme, id, label, state, |_| glyph),
        PanelActionContent::Element(element) => {
            bar_face(style, theme, id, label, state).child(element)
        }
    };
    button
        .accessibility_id(selector.clone())
        .test_selector(move || selector.to_string())
        .when(selected, |button| button.selected(true))
        .track_focus(&focus_handle)
        .on_press(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_activate(move |_, window, cx| handler(window, cx))
        .map(|button| match cover {
            Some(cover) => button.tooltip_view(crate::components::covering_tooltip(
                tooltip,
                theme,
                cover.clone(),
            )),
            None => button.tooltip(tooltip),
        })
        .into_any_element()
}

#[derive(Clone, Copy, Debug)]
pub struct PaneHeader {
    pub background: Hsla,
    pub foreground: Hsla,
}

impl PaneHeader {
    fn theme(self, theme: &Theme) -> Theme {
        let mut header = Theme {
            bg: self.background,
            fg: self.foreground,
            ..theme.clone()
        };
        let hovered = header.bg.blend(Fills::new(&header).hover);
        header.fg_muted = header.muted_over(&[header.bg, hovered]);
        header
    }

    pub fn muted(self, theme: &Theme) -> Hsla {
        self.theme(theme).fg_muted
    }

    pub fn action(
        self,
        style: &Style,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        icon: Icon,
        selected: bool,
    ) -> Stack<Identified> {
        let state = if selected {
            BarState::Current
        } else {
            BarState::Rest
        };
        bar_surface(style, &self.theme(&style.theme), id, name, state, |theme| {
            IconGlyph::new(icon, style.metrics.icon_md(), theme.fg)
        })
    }

    pub fn handle(
        self,
        style: &Style,
        id: impl Into<ElementId>,
        movable: bool,
    ) -> Stack<Identified> {
        let hover = Fills::new(&self.theme(&style.theme)).hover;
        Stack::new(style)
            .align(Align::Center)
            .id(id)
            .height(Length::CONTROL_MEDIUM)
            .padding_on(Sides::HORIZONTAL, Space::S3)
            .radius(Radius::MD)
            .when(movable, |handle| {
                handle
                    .cursor(CursorStyle::OpenHand)
                    .hover(|handle| handle.background(hover))
            })
    }

    pub fn shortcut(
        self,
        style: &Style,
        id: impl Into<ElementId>,
        key: impl Into<SharedString>,
    ) -> Stack<Identified> {
        let theme = self.theme(&style.theme);
        let fills = Fills::new(&theme);
        let face = state_surface(
            style,
            h_flex().id(id).bg(fills.hover),
            Radius::SM,
            None,
            theme.fg_alpha(Strengths::of(&theme).current),
            fills.pressed,
        );
        Stack::from_element(style, face)
            .role(Role::Button)
            .fixed()
            .height(Length::CONTROL_SMALL)
            .padding_on(Sides::HORIZONTAL, Space::S4)
            .text_style(TextStyle::CAPTION.weight(FontWeight::MEDIUM))
            .text_paint(theme.fg_muted)
            .child(key.into())
    }
}

type PanelResizeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct PanelFrame {
    placement: PanelPlacement,
    sizing: PanelSizing,
    chrome: AnyElement,
    content: AnyElement,
    grip: Option<AnyElement>,
    on_resize: PanelResizeHandler,
    theme: Rc<Theme>,
    metrics: Metrics,
}

impl PanelFrame {
    pub fn new(
        placement: PanelPlacement,
        sizing: PanelSizing,
        chrome: impl IntoElement,
        content: impl IntoElement,
        on_resize: impl Fn(f32, &mut Window, &mut App) + 'static,
        style: PanelStyle,
    ) -> Self {
        Self {
            placement,
            sizing,
            chrome: chrome.into_any_element(),
            content: content.into_any_element(),
            grip: None,
            on_resize: Rc::new(on_resize),
            theme: style.theme,
            metrics: style.metrics,
        }
    }

    #[must_use]
    pub fn grip(mut self, child: impl IntoElement) -> Self {
        self.grip = Some(child.into_any_element());
        self
    }
}

fn track_resize(
    window: &mut Window,
    position: PanelPosition,
    resize_state: PanelResizeState,
    handler: PanelResizeHandler,
) {
    if resize_state.is_active() {
        window.set_window_cursor_style(position.resize_cursor());
    }
    capture_drag(window, move |pointer, window, cx| {
        let (Pointer::Moved(at) | Pointer::Released(at)) = pointer else {
            if resize_state.end() {
                window.refresh();
            }
            return false;
        };
        let Some(dimension) = resize_state.dimension_at(at.map(f32::from)) else {
            return false;
        };
        let released = matches!(pointer, Pointer::Released(_));
        if released {
            resize_state.end();
        }
        handler(dimension, window, cx);
        if released {
            window.refresh();
        }
        true
    });
}

impl RenderOnce for PanelFrame {
    #[allow(
        clippy::too_many_lines,
        reason = "Panel chrome and its overlaid resize grip share one layout"
    )]
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let position = self.placement.position;
        let dimension = self.sizing.layout().dimension();
        let bounds = self.sizing.bounds;
        let resize_state = self.sizing.resize_state.clone();
        let down_resize_state = resize_state.clone();
        let id = SharedString::from(format!("panel-resize-{}", self.placement.id.as_str()));
        let selector = id.clone();
        let floating = self.placement.mode == PanelMode::Floating;
        let edge = if floating {
            edge_color(&self.theme)
        } else {
            self.theme.border
        };
        let separator = div().absolute().bg(edge);
        let resize_handle = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .absolute()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    down_resize_state.begin(PanelResize::new(
                        position,
                        dimension,
                        Point::new(f32::from(event.position.x), f32::from(event.position.y)),
                        bounds,
                    ));
                    window.prevent_default();
                    window.refresh();
                    cx.stop_propagation();
                },
            );
        let resize_handle = match position {
            PanelPosition::Right => resize_handle
                .left(px(-1.0))
                .top_0()
                .w(self.metrics.resize_handle_hit_area())
                .h_full()
                .child(separator.left_0().top_0().bottom_0().w(px(1.0))),
            PanelPosition::Bottom => resize_handle
                .left_0()
                .top(px(-1.0))
                .w_full()
                .h(self.metrics.resize_handle_hit_area())
                .child(separator.left_0().top_0().right_0().h(px(1.0))),
        };
        let resize_handle = resize_handle
            .cursor(position.resize_cursor())
            .children(self.grip);
        let style = PanelStyle::new(self.theme.clone(), self.metrics);
        let resize_handle = Stack::<Identified>::from_element(&style, resize_handle).gesture(
            move |_, _, window| {
                track_resize(window, position, resize_state, self.on_resize);
            },
        );

        let frame = v_flex()
            .id(SharedString::from(format!(
                "panel-frame-{}",
                self.placement.id.as_str()
            )))
            .max_w_full()
            .max_h_full()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .occlude()
            .relative()
            .flex_none()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .bg(self.theme.bg)
            .border_color(edge)
            .when(floating, |frame| {
                frame.shadow(Elevation::Modal.shadow(self.theme.bg))
            })
            .child(self.chrome)
            .child(
                v_flex()
                    .flex_grow(1.)
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .child(self.content),
            )
            .child(resize_handle);

        match (self.placement.position, self.placement.mode) {
            (PanelPosition::Right, PanelMode::Pinned) => {
                frame.w(px(dimension + 1.0)).h_full().border_l_1()
            }
            (PanelPosition::Bottom, PanelMode::Pinned) => {
                frame.w_full().h(px(dimension + 1.0)).border_t_1()
            }
            (PanelPosition::Right, PanelMode::Floating) => frame
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(dimension + 1.0))
                .border_l_1(),
            (PanelPosition::Bottom, PanelMode::Floating) => frame
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(dimension + 1.0))
                .border_t_1(),
        }
    }
}

impl std::fmt::Debug for PanelAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PanelAction")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for PanelChrome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PanelChrome")
            .field("title", &self.title)
            .field("trailing_actions", &self.trailing_actions)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for PanelFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PanelFrame")
            .field("placement", &self.placement)
            .field("sizing", &self.sizing)
            .finish_non_exhaustive()
    }
}
