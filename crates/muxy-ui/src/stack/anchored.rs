use super::{Stack, StackState};
use crate::{Length, Space, Style};
use gpui::{App, Bounds, IntoElement, ParentElement, Pixels, Point, RenderOnce, Window, point};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Anchor {
    TopLeft,
    TopCenter,
    TopRight,
    LeftCenter,
    RightCenter,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Anchor {
    fn resolve(self) -> gpui::Anchor {
        match self {
            Self::TopLeft => gpui::Anchor::TopLeft,
            Self::TopCenter => gpui::Anchor::TopCenter,
            Self::TopRight => gpui::Anchor::TopRight,
            Self::LeftCenter => gpui::Anchor::LeftCenter,
            Self::RightCenter => gpui::Anchor::RightCenter,
            Self::BottomLeft => gpui::Anchor::BottomLeft,
            Self::BottomCenter => gpui::Anchor::BottomCenter,
            Self::BottomRight => gpui::Anchor::BottomRight,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnchorPosition {
    Point(Point<Pixels>),
    Bounds(Bounds<Pixels>, Anchor),
}

impl From<Point<Pixels>> for AnchorPosition {
    fn from(point: Point<Pixels>) -> Self {
        Self::Point(point)
    }
}

impl From<Bounds<Pixels>> for AnchorPosition {
    fn from(bounds: Bounds<Pixels>) -> Self {
        Self::Bounds(bounds, Anchor::BottomLeft)
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct Anchored {
    style: Style,
    element: gpui::Anchored,
    offset: Point<gpui::Length>,
}

impl fmt::Debug for Anchored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Anchored")
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}

impl Anchored {
    pub fn new(child: Stack<impl StackState>) -> Self {
        Self {
            style: child.style.clone(),
            element: gpui::anchored().child(child),
            offset: Point::default(),
        }
    }

    pub fn order(self, order: i32) -> gpui::AnyElement {
        gpui::deferred(self)
            .with_priority(super::deferred_priority(order))
            .into_any_element()
    }

    pub fn position(mut self, position: impl Into<AnchorPosition>) -> Self {
        self.element = match position.into() {
            AnchorPosition::Point(point) => self.element.position(point),
            AnchorPosition::Bounds(bounds, corner) => self.element.attach(bounds, corner.resolve()),
        };
        self
    }

    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.element = self.element.anchor(anchor.resolve());
        self
    }

    pub fn offset(mut self, x: impl Into<Length>, y: impl Into<Length>) -> Self {
        self.offset = point(self.style.length(x), self.style.length(y));
        self
    }

    pub fn snap_to_window(mut self, margin: Space) -> Self {
        self.element = self
            .element
            .snap_to_window_with_margin(self.style.space(margin));
        self
    }
}

impl RenderOnce for Anchored {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let viewport = window.viewport_size();
        let pixels = |length, axis: Pixels| match length {
            gpui::Length::Definite(value) => {
                value.to_pixels(axis.into(), self.style.metrics.rem_size())
            }
            gpui::Length::Auto => Pixels::ZERO,
        };
        self.element.offset(point(
            pixels(self.offset.x, viewport.width),
            pixels(self.offset.y, viewport.height),
        ))
    }
}
