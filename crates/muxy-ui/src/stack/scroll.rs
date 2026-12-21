use super::{Identified, Options, Scroll, Stack};
use crate::Style;
use gpui::{
    Bounds, ElementId, InteractiveElement, IntoElement, Pixels, Point, ScrollHandle,
    StatefulInteractiveElement, Styled, div,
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
        }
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
        if let Some(state) = self.state {
            element = element.track_scroll(state.track(self.axis));
        }
        Stack {
            style: self.style,
            element,
            options: self.options,
        }
    }
}
