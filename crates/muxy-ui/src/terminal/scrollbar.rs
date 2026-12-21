use std::time::Instant;

use crate::runtime::{self, Bounds, Context, Pixels, Task, point, px, size};
use crate::scrollbar::{
    MINIMUM_THUMB_LENGTH, REVEAL_DURATION, ScrollbarRevealState, ThumbGeometry, WIDTH,
};
use crate::task::after;

use super::{TerminalEvent, TerminalHost};

const EDGE_GAP: f32 = 2.0;

#[derive(Debug)]
pub struct TerminalScrollbar {
    reveal: ScrollbarRevealState,
    epoch: Instant,
    hide: Option<Task<()>>,
    grab: Option<f32>,
    track: Option<Bounds<Pixels>>,
}

struct Geometry {
    track: Bounds<Pixels>,
    thumb: ThumbGeometry,
    scrollable: f64,
}

impl Geometry {
    fn thumb_bounds(&self) -> Bounds<Pixels> {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "Thumb geometry is bounded by the track's f32 pixels"
        )]
        let (origin, length) = (self.thumb.origin as f32, self.thumb.length as f32);
        Bounds::new(
            point(
                self.track.right() - px(WIDTH + EDGE_GAP),
                self.track.top() + px(origin),
            ),
            size(px(WIDTH), px(length)),
        )
    }

    fn rows_from_bottom(&self, origin: f32) -> f64 {
        let travel = f64::from(f32::from(self.track.size.height)) - self.thumb.length;
        if travel <= 0.0 {
            return 0.0;
        }
        self.scrollable * (1.0 - (f64::from(origin) / travel).clamp(0.0, 1.0))
    }
}

impl TerminalScrollbar {
    pub fn new(now: Instant) -> Self {
        Self {
            reveal: ScrollbarRevealState::default(),
            epoch: now,
            hide: None,
            grab: None,
            track: None,
        }
    }

    pub fn place(&mut self, track: Bounds<Pixels>) {
        self.track = Some(track);
    }

    fn shown(&self, now: Instant) -> bool {
        self.reveal.allows_hit(now.duration_since(self.epoch))
    }
}

fn geometry<H: TerminalHost>(host: &H) -> Option<Geometry> {
    #[cfg(target_os = "macos")]
    if host.terminal_state().0.native.borrow().is_some() {
        return None;
    }
    let metrics = host.scroll_metrics(0);
    if !metrics.enabled {
        return None;
    }
    let track = host.scrollbar().track?;
    let rows = metrics.rows;
    let scrollable = metrics.scrollable_rows;
    let thumb = ThumbGeometry::from_lengths(
        scrollable + f64::from(rows),
        f64::from(rows),
        scrollable - metrics.requested_rows,
        f64::from(f32::from(track.size.height)),
        MINIMUM_THUMB_LENGTH,
    )?;
    Some(Geometry {
        track,
        thumb,
        scrollable,
    })
}

pub(super) fn thumb<H: TerminalHost>(host: &H, now: Instant) -> Option<Bounds<Pixels>> {
    host.scrollbar()
        .shown(now)
        .then(|| geometry(host))
        .flatten()
        .map(|g| g.thumb_bounds())
}

pub trait ScrollbarHost: TerminalHost {
    #[cfg(feature = "test-support")]
    fn scrollbar_thumb(&self, now: Instant) -> Option<Bounds<Pixels>> {
        thumb(self, now)
    }
    fn scrollbar_dragging(&self) -> bool {
        self.scrollbar().grab.is_some()
    }

    fn reveal_scrollbar(&mut self, cx: &mut Context<Self>) {
        if geometry(self).is_none() {
            return;
        }
        let now = cx.background_executor().now();
        let shown = self.scrollbar().shown(now);
        let epoch = self.scrollbar().epoch;
        self.scrollbar_mut()
            .reveal
            .reveal(now.duration_since(epoch));
        self.scrollbar_mut().hide = Some(after(cx, REVEAL_DURATION, move |pane, cx| {
            pane.scrollbar_mut().hide = None;
            cx.notify();
        }));
        if !shown {
            cx.notify();
        }
    }

    fn hover_scrollbar(&mut self, position: runtime::Point<Pixels>, cx: &mut Context<Self>) {
        if self
            .scrollbar()
            .track
            .is_some_and(|track| near_thumb(track, position))
        {
            self.reveal_scrollbar(cx);
        }
    }

    fn press_scrollbar(
        &mut self,
        position: runtime::Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.scrollbar().shown(cx.background_executor().now()) {
            return false;
        }
        let Some(geometry) = geometry(self) else {
            return false;
        };
        if !near_thumb(geometry.track, position) {
            return false;
        }
        let thumb = geometry.thumb_bounds();
        let grab = if thumb.top() <= position.y && position.y <= thumb.bottom() {
            position.y - thumb.top()
        } else {
            thumb.size.height / 2.0
        };
        self.scrollbar_mut().grab = Some(f32::from(grab));
        self.scrollbar_mut().reveal.begin_drag();
        self.event(TerminalEvent::ScrollbarStart, cx);
        self.drag_scrollbar(position, cx);
        true
    }

    fn drag_scrollbar(&mut self, position: runtime::Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(grab), Some(geometry)) = (self.scrollbar().grab, geometry(self)) else {
            return;
        };
        let origin = f32::from(position.y - geometry.track.top()) - grab;
        self.event(
            TerminalEvent::ScrollTo(geometry.rows_from_bottom(origin)),
            cx,
        );
    }

    fn release_scrollbar(&mut self, cx: &mut Context<Self>) -> bool {
        if self.scrollbar_mut().grab.take().is_none() {
            return false;
        }
        let now = cx.background_executor().now();
        let epoch = self.scrollbar().epoch;
        self.scrollbar_mut()
            .reveal
            .end_drag(now.duration_since(epoch));
        self.reveal_scrollbar(cx);
        self.event(TerminalEvent::ScrollbarEnd, cx);
        cx.notify();
        true
    }
}

fn near_thumb(track: Bounds<Pixels>, position: runtime::Point<Pixels>) -> bool {
    track.contains(&position) && position.x >= track.right() - px(WIDTH * 2.0)
}

impl<H: TerminalHost> ScrollbarHost for H {}
