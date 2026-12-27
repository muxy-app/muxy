use super::{Identified, Options, Scroll, ScrollRegion, Stack};
use crate::Style;
use crate::theme::Theme;
use gpui::{
    Bounds, ElementId, InteractiveElement, IntoElement, PaintQuad, Pixels, Point, ScrollHandle,
    StatefulInteractiveElement, Styled, div, point, px,
};
use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

#[cfg(target_os = "macos")]
mod native;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScrollAxis {
    Vertical,
    Horizontal,
    Both,
}

impl ScrollAxis {
    fn project(self, mut offset: Point<Pixels>) -> Point<Pixels> {
        match self {
            Self::Vertical => offset.x = Pixels::ZERO,
            Self::Horizontal => offset.y = Pixels::ZERO,
            Self::Both => {}
        }
        offset
    }
}

#[derive(Clone, Copy, Debug)]
enum Target {
    Reveal(usize),
    Top(usize),
}

#[derive(Debug, Default)]
struct State {
    handle: ScrollHandle,
    axis: Cell<Option<ScrollAxis>>,
    target: Cell<Option<Target>>,
}

#[derive(Clone, Debug, Default)]
pub struct ScrollState(Rc<State>);

impl ScrollState {
    pub fn new() -> Self {
        Self::default()
    }

    fn axis(&self) -> ScrollAxis {
        self.0.axis.get().unwrap_or(ScrollAxis::Both)
    }

    fn track(&self, axis: ScrollAxis) -> &ScrollHandle {
        let handle = &self.0.handle;
        if self.0.axis.replace(Some(axis)) != Some(axis) {
            handle.set_offset(axis.project(handle.offset()));
        }
        match self.0.target.take() {
            Some(Target::Top(index)) if axis != ScrollAxis::Horizontal => {
                handle.scroll_to_top_of_item(index);
            }
            Some(Target::Reveal(index) | Target::Top(index)) => handle.scroll_to_item(index),
            None => {}
        }
        handle
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.handle.bounds()
    }

    fn handle(&self) -> ScrollHandle {
        self.0.handle.clone()
    }

    pub fn offset(&self) -> Point<Pixels> {
        self.0.handle.offset()
    }

    pub fn max_offset(&self) -> Point<Pixels> {
        self.axis().project(self.0.handle.max_offset())
    }

    pub fn top_item(&self) -> usize {
        self.0.handle.top_item()
    }

    pub fn bottom_item(&self) -> usize {
        self.0.handle.bottom_item()
    }

    pub fn set_offset(&self, offset: Point<Pixels>) {
        self.0.target.set(None);
        self.set_offset_preserving_target(offset);
    }

    pub fn set_offset_preserving_target(&self, offset: Point<Pixels>) {
        self.0.handle.set_offset(self.axis().project(offset));
    }

    pub fn reveal_item(&self, index: usize) {
        self.0.target.set(None);
        self.0.handle.scroll_to_item(index);
    }

    pub fn scroll_to_item(&self, index: usize) {
        self.0.target.set(Some(Target::Reveal(index)));
    }

    pub fn scroll_to_top_of_item(&self, index: usize) {
        self.0.target.set(Some(Target::Top(index)));
    }
}

impl fmt::Debug for Scroll {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scroll")
            .field("metrics", &self.style.metrics)
            .field("axis", &self.axis)
            .finish_non_exhaustive()
    }
}

impl Scroll {
    #[track_caller]
    pub fn new(style: &Style, id: impl Into<ElementId>) -> Self {
        Self::region(style, id.into(), div(), None)
    }

    #[track_caller]
    pub fn with_state(style: &Style, id: impl Into<ElementId>, state: &ScrollState) -> Self {
        Self::region(style, id.into(), div(), Some(state.clone()))
    }

    #[track_caller]
    pub fn native(style: &Style, id: impl Into<ElementId>, state: &ScrollState) -> Self {
        let element = div();
        #[cfg(target_os = "macos")]
        let element = native::region(element, state, style.theme.bg.l < 0.5);
        Self::region(style, id.into(), element, Some(state.clone()))
    }

    pub(crate) fn region(
        style: &Style,
        id: ElementId,
        element: gpui::Div,
        state: Option<ScrollState>,
    ) -> Self {
        Self {
            style: style.clone(),
            element: element.flex().id(id),
            options: Options::default(),
            axis: ScrollAxis::Vertical,
            state,
            indicator: false,
            indicator_edge: None,
        }
    }

    pub fn indicator(mut self) -> Self {
        self.indicator = true;
        self
    }

    pub(crate) fn indicator_at(mut self, edge: Rc<Cell<Pixels>>) -> Self {
        self.indicator_edge = Some(edge);
        self.indicator()
    }

    pub fn block(mut self) -> Self {
        self.element.style().display = None;
        self
    }

    pub fn axis(mut self, axis: ScrollAxis) -> Self {
        self.axis = axis;
        self
    }
}

impl IntoElement for Scroll {
    type Element = Stack<Identified>;

    fn into_element(mut self) -> Self::Element {
        if self.axis != ScrollAxis::Horizontal && self.element.style().flex_direction.is_none() {
            self.element = self.element.flex_col();
        }
        let mut element = match self.axis {
            ScrollAxis::Vertical => self.element.overflow_y_scroll(),
            ScrollAxis::Horizontal => self.element.overflow_x_scroll(),
            ScrollAxis::Both => self.element.overflow_scroll(),
        };
        if let Some(state) = &self.state {
            element = element.track_scroll(state.track(self.axis));
        }
        let mut options = self.options;
        options.scroll_region = Some(ScrollRegion {
            axis: self.axis,
            handle: self.state.as_ref().map(ScrollState::handle),
            indicator: self.indicator,
            indicator_edge: self.indicator_edge,
        });
        Stack {
            style: self.style,
            element,
            options,
        }
    }
}

fn shift(
    offset: Pixels,
    max: Pixels,
    start: Pixels,
    end: Pixels,
    low: Pixels,
    high: Pixels,
) -> Pixels {
    let delta = if start < low || end - start > high - low {
        low - start
    } else if end > high {
        high - end
    } else {
        Pixels::ZERO
    };
    (offset + delta).clamp(-max.max(Pixels::ZERO), Pixels::ZERO)
}

pub(super) fn reveal(
    handle: &ScrollHandle,
    axis: ScrollAxis,
    viewport: Bounds<Pixels>,
    target: Bounds<Pixels>,
) -> Bounds<Pixels> {
    let offset = handle.offset();
    let max = handle.max_offset();
    let mut next = offset;
    if axis != ScrollAxis::Horizontal {
        next.y = shift(
            offset.y,
            max.y,
            target.top(),
            target.bottom(),
            viewport.top(),
            viewport.bottom(),
        );
    }
    if axis != ScrollAxis::Vertical {
        next.x = shift(
            offset.x,
            max.x,
            target.left(),
            target.right(),
            viewport.left(),
            viewport.right(),
        );
    }
    if next == offset {
        return target;
    }
    handle.set_offset(next);
    Bounds::new(target.origin + (next - offset), target.size)
}

pub(super) fn indicator(
    handle: &ScrollHandle,
    bounds: Bounds<Pixels>,
    theme: &Theme,
) -> Option<PaintQuad> {
    let max = handle.max_offset().y;
    if max <= Pixels::ZERO {
        return None;
    }
    let inset = px(crate::scrollbar::TRACK_INSET / 2.0);
    let visible = f64::from(f32::from(bounds.size.height));
    let track = (bounds.size.height - inset * 2.0).max(Pixels::ZERO);
    let thumb = crate::scrollbar::ThumbGeometry::from_lengths(
        visible + f64::from(f32::from(max)),
        visible,
        f64::from(f32::from(-handle.offset().y)),
        f64::from(f32::from(track)),
        crate::scrollbar::MINIMUM_THUMB_LENGTH,
    )?;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Thumb geometry stays within the scroll region's pixel bounds"
    )]
    let (origin, length) = (px(thumb.origin as f32), px(thumb.length as f32));
    let width = px(crate::scrollbar::WIDTH);
    let slot = Bounds::new(
        point(
            bounds.right() - width - inset / 2.0,
            bounds.top() + inset + origin,
        ),
        gpui::size(width, length),
    );
    Some(crate::scrollbar::thumb_quad(
        slot,
        1.0,
        false,
        crate::scrollbar::thumb_color(theme, false),
    ))
}
