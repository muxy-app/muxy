mod list;
mod reveal;

use crate::theme::Theme;
use crate::{Identified, ScrollState, Stack, Style};
use gpui::{
    App, Bounds, ElementId, Hsla, MouseButton, PaintQuad, Pixels, Styled, Window, canvas, fill,
    point, px, size,
};

pub use list::ListScrollbar;
pub use reveal::ScrollReveal;

use std::time::Duration;

pub const REVEAL_DURATION: Duration = Duration::from_millis(1_250);
pub const TRACK_INSET: f32 = 8.0;
pub const WIDTH: f32 = 7.0;
pub const MINIMUM_THUMB_LENGTH: f64 = 24.0;
const THUMB_WIDTH: f32 = 4.0;
const DRAGGED_THUMB_WIDTH: f32 = 5.0;

pub(crate) fn thumb_width(dragged: bool) -> Pixels {
    px(if dragged {
        DRAGGED_THUMB_WIDTH
    } else {
        THUMB_WIDTH
    })
}

pub(crate) fn thumb_color(theme: &Theme, dragged: bool) -> Hsla {
    theme.fg_alpha(if dragged { 0.7 } else { 0.5 })
}

pub(crate) fn thumb_quad(
    slot: Bounds<Pixels>,
    scale: f32,
    dragged: bool,
    color: Hsla,
) -> PaintQuad {
    let width = thumb_width(dragged) * scale;
    let left = slot.center().x - width / 2.0;
    fill(
        Bounds::new(point(left, slot.top()), size(width, slot.size.height)),
        color,
    )
    .corner_radii(width / 2.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbGeometry {
    pub origin: f64,
    pub length: f64,
}

impl ThumbGeometry {
    pub fn from_lengths(
        total: f64,
        visible: f64,
        offset: f64,
        track_length: f64,
        minimum_thumb_length: f64,
    ) -> Option<Self> {
        if !total.is_finite()
            || !visible.is_finite()
            || !offset.is_finite()
            || total <= 0.0
            || visible <= 0.0
            || visible >= total
        {
            return None;
        }

        let maximum_offset = total - visible;
        Self::from_proportions(
            visible / total,
            offset.clamp(0.0, maximum_offset) / maximum_offset,
            track_length,
            minimum_thumb_length,
        )
    }

    fn from_proportions(
        visible_fraction: f64,
        offset_fraction: f64,
        track_length: f64,
        minimum_thumb_length: f64,
    ) -> Option<Self> {
        if !track_length.is_finite() || track_length <= 0.0 {
            return None;
        }
        let minimum = if minimum_thumb_length.is_finite() {
            minimum_thumb_length.clamp(0.0, track_length)
        } else {
            0.0
        };
        let length = (track_length * visible_fraction).clamp(minimum, track_length);
        let travel = (track_length - length).max(0.0);
        let origin = travel * offset_fraction;

        Some(Self {
            origin: origin.clamp(0.0, travel),
            length,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollGrab {
    pub pointer: Pixels,
    pub ratio: f32,
}

#[derive(Debug)]
#[must_use]
pub struct Scrollbar {
    style: Style,
    id: ElementId,
    state: ScrollState,
    reveal: Option<ScrollReveal>,
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "The track and its thumb fit in window pixels"
)]
fn thumb(state: &ScrollState, height: Pixels) -> Option<(f32, f32)> {
    let visible = f64::from(f32::from(state.bounds().size.height));
    let max = f64::from(f32::from(state.max_offset().y));
    let geometry = ThumbGeometry::from_lengths(
        visible + max,
        visible,
        f64::from(f32::from(-state.offset().y)),
        f64::from(f32::from(height)),
        MINIMUM_THUMB_LENGTH,
    )?;
    Some((geometry.origin as f32, geometry.length as f32))
}

impl Scrollbar {
    pub fn new(style: &Style, id: impl Into<ElementId>, state: &ScrollState) -> Self {
        Self {
            style: style.clone(),
            id: id.into(),
            state: state.clone(),
            reveal: None,
        }
    }

    pub fn while_scrolling(mut self, reveal: &ScrollReveal) -> Self {
        self.reveal = Some(reveal.clone());
        self
    }

    pub fn on_grab(
        self,
        start: impl Fn(&ScrollGrab, &mut Window, &mut App) + 'static,
    ) -> Stack<Identified> {
        let Self {
            style,
            id,
            state,
            reveal,
        } = self;
        let track = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let color = thumb_color(&style.theme, false);
        let scale = style.metrics.multiplier();
        let painted = track.clone();
        let (painted_state, painted_reveal) = (state.clone(), reveal.clone());
        let thumb_layer = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                painted.set(bounds);
                let shown = painted_reveal.as_ref().is_none_or(|reveal| {
                    reveal.paint((0, painted_state.offset().y), bounds, window, cx)
                });
                let Some((origin, length)) = thumb(&painted_state, bounds.size.height) else {
                    return;
                };
                if shown {
                    let slot = Bounds::new(
                        point(bounds.left(), bounds.top() + px(origin)),
                        size(bounds.size.width, px(length)),
                    );
                    window.paint_quad(thumb_quad(slot, scale, false, color));
                }
            },
        )
        .size_full();
        Stack::block(&style)
            .id(id)
            .width(style.metrics.scaled(WIDTH))
            .child(thumb_layer)
            .on_press(MouseButton::Left, move |event, window, cx| {
                if reveal.as_ref().is_some_and(|reveal| !reveal.shown(cx)) {
                    return;
                }
                let track = track.get();
                let Some((origin, length)) = thumb(&state, track.size.height) else {
                    return;
                };
                cx.stop_propagation();
                if let Some(reveal) = &reveal {
                    reveal.grab(window, cx);
                }
                let travel = (f32::from(track.size.height) - length).max(1.0);
                let max = f32::from(state.max_offset().y);
                let ratio = max / travel;
                let y = f32::from(event.position.y - track.top());
                if y < origin || y > origin + length {
                    let target = ((y - length / 2.0) * ratio).clamp(0.0, max);
                    state.set_offset(point(state.offset().x, -px(target)));
                }
                start(
                    &ScrollGrab {
                        pointer: event.position.y,
                        ratio,
                    },
                    window,
                    cx,
                );
            })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ScrollbarRevealState {
    revealed_until: Option<Duration>,
    dragging: bool,
}

impl ScrollbarRevealState {
    pub fn reveal(&mut self, now: Duration) {
        self.revealed_until = now.checked_add(REVEAL_DURATION).or(Some(Duration::MAX));
    }

    pub fn begin_drag(&mut self) {
        self.dragging = true;
    }

    pub fn end_drag(&mut self, now: Duration) {
        self.dragging = false;
        self.reveal(now);
    }

    pub fn allows_hit(self, now: Duration) -> bool {
        self.dragging || self.revealed_until.is_some_and(|until| now < until)
    }
}

pub fn remeasure_list(list: &gpui::ListState) {
    list.remeasure_items(0..list.item_count());
}
