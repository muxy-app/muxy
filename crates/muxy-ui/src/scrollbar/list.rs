use std::{cell::Cell, cell::RefCell, rc::Rc};

use gpui::{
    AnyElement, Bounds, InteractiveElement, IntoElement, ListOffset, ListState, MouseButton,
    ParentElement, Pixels, Size, Styled, canvas, div, point, px, size,
};

use super::{MINIMUM_THUMB_LENGTH, ScrollReveal, ThumbGeometry, thumb_color, thumb_quad};
use crate::Style;
use crate::drag::GrabState;

#[derive(Clone, Debug, Default)]
pub struct ListScrollbar {
    state: Rc<RefCell<ScrollbarState>>,
    reveal: Option<ScrollReveal>,
}

#[derive(Debug, Default)]
struct ScrollbarState {
    heights: Vec<Option<Pixels>>,
    viewport: Size<Pixels>,
    drag: GrabState<Drag>,
}

#[derive(Debug)]
struct Drag {
    extent: Extent,
    grab: Pixels,
    offset: Pixels,
}

#[derive(Debug)]
struct Extent {
    heights: Vec<Pixels>,
    total: Pixels,
    visible: Pixels,
}

impl ListScrollbar {
    pub fn while_scrolling() -> Self {
        Self {
            reveal: Some(ScrollReveal::default()),
            ..Self::default()
        }
    }

    pub fn expect_scroll(&self) {
        if let Some(reveal) = &self.reveal {
            reveal.expect_scroll();
        }
    }

    pub fn expect_wheel(&self, scroll: &crate::ScrollInfo) {
        if let Some(reveal) = &self.reveal {
            reveal.expect_wheel(scroll);
        }
    }

    pub fn reset(&self) {
        let mut state = self.state.borrow_mut();
        state.drag.set(None);
        state.heights.clear();
        state.viewport = Size::default();
    }

    pub fn element(&self, list: &ListState, style: &Style) -> AnyElement {
        let [rest, dragged] = [false, true].map(|dragged| thumb_color(&style.theme, dragged));
        let scale = style.metrics.multiplier();
        let list = list.clone();
        let press_list = list.clone();
        let state = self.state.clone();
        let press_state = state.clone();
        let track = Rc::new(Cell::new(None));
        let press_track = track.clone();
        let reveal = self.reveal.clone();
        let press_reveal = reveal.clone();
        div()
            .w(px(10.0))
            .h_full()
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if press_reveal
                    .as_ref()
                    .is_some_and(|reveal| !reveal.shown(cx))
                {
                    return;
                }
                let Some(bounds) = press_track.get() else {
                    return;
                };
                let mut state = press_state.borrow_mut();
                state.refresh(&press_list);
                let extent = state.extent();
                let offset = extent.offset(&press_list);
                let Some(thumb) = extent.thumb_bounds(bounds, offset) else {
                    return;
                };
                if let Some(reveal) = &press_reveal {
                    reveal.grab(window, cx);
                }
                let grab = if thumb.contains(&event.position) {
                    event.position.y - thumb.top()
                } else {
                    thumb.size.height / 2.0
                };
                let mut drag = Drag {
                    extent,
                    grab,
                    offset,
                };
                drag.scroll_to_pointer(&press_list, bounds, event.position.y);
                state.drag.set(Some(drag));
                window.refresh();
                cx.stop_propagation();
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        track.set(Some(bounds));
                        bounds
                    },
                    move |_, bounds, window, cx| {
                        let mut scrollbar = state.borrow_mut();
                        let id = gpui::ElementId::named_usize(
                            "list-scrollbar",
                            Rc::as_ptr(&state).addr(),
                        );
                        let scrolling = list.clone();
                        window.with_global_id(id, |id, window| {
                            scrollbar.drag.track(
                                id,
                                window,
                                move |drag, at, window, _| {
                                    drag.scroll_to_pointer(&scrolling, bounds, at.y);
                                    window.refresh();
                                    true
                                },
                                |window, _| window.refresh(),
                            );
                        });
                        scrollbar.refresh(&list);
                        let shown = reveal.as_ref().is_none_or(|reveal| {
                            let top = list.logical_scroll_top();
                            reveal.paint((top.item_ix, top.offset_in_item), bounds, window, cx)
                        });
                        if shown && let Some(thumb) = scrollbar.thumb_bounds(&list, bounds) {
                            let dragging = scrollbar.drag.read(|_| ()).is_some();
                            let color = if dragging { dragged } else { rest };
                            window.paint_quad(thumb_quad(thumb, scale, dragging, color));
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

impl ScrollbarState {
    fn refresh(&mut self, list: &ListState) {
        let viewport = list.viewport_bounds().size;
        if self.viewport != viewport || self.heights.len() != list.item_count() {
            self.heights = vec![None; list.item_count()];
            self.viewport = viewport;
            self.drag.set(None);
        }
        for (index, height) in self
            .heights
            .iter_mut()
            .enumerate()
            .skip(list.logical_scroll_top().item_ix)
        {
            let Some(bounds) = list.bounds_for_item(index) else {
                break;
            };
            *height = Some(bounds.size.height);
        }
    }

    fn extent(&self) -> Extent {
        let (measured, count) = self
            .heights
            .iter()
            .flatten()
            .fold((px(0.0), 0.0_f32), |(total, count), height| {
                (total + *height, count + 1.0)
            });
        let estimate = if count > 0.0 {
            (measured / count).max(px(1.0))
        } else {
            self.viewport.height.max(px(1.0))
        };
        let heights: Vec<_> = self
            .heights
            .iter()
            .map(|height| height.unwrap_or(estimate))
            .collect();
        let total = heights
            .iter()
            .fold(px(0.0), |total, height| total + *height);
        Extent {
            heights,
            total,
            visible: self.viewport.height,
        }
    }

    fn thumb_bounds(&self, list: &ListState, track: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        self.drag
            .read(|drag| drag.extent.thumb_bounds(track, drag.offset))
            .unwrap_or_else(|| {
                let extent = self.extent();
                extent.thumb_bounds(track, extent.offset(list))
            })
    }
}

impl Extent {
    fn maximum_offset(&self) -> Pixels {
        (self.total - self.visible).max(px(0.0))
    }

    fn offset(&self, list: &ListState) -> Pixels {
        let top = list.logical_scroll_top();
        self.heights
            .iter()
            .take(top.item_ix)
            .fold(top.offset_in_item, |offset, height| offset + *height)
    }

    fn logical_offset(&self, mut offset: Pixels) -> ListOffset {
        if offset < self.maximum_offset() {
            for (item_ix, height) in self.heights.iter().enumerate() {
                if offset < *height {
                    return ListOffset {
                        item_ix,
                        offset_in_item: offset,
                    };
                }
                offset -= *height;
            }
        }
        ListOffset {
            item_ix: self.heights.len(),
            offset_in_item: px(0.0),
        }
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Scrollbar geometry is bounded by GPUI f32 pixels."
    )]
    fn thumb_bounds(&self, track: Bounds<Pixels>, offset: Pixels) -> Option<Bounds<Pixels>> {
        ThumbGeometry::from_lengths(
            f64::from(f32::from(self.total)),
            f64::from(f32::from(self.visible)),
            f64::from(f32::from(offset)),
            f64::from(f32::from(track.size.height)),
            MINIMUM_THUMB_LENGTH,
        )
        .map(|thumb| {
            Bounds::new(
                point(
                    track.left() + px(2.0),
                    track.top() + px(thumb.origin as f32),
                ),
                size(px(6.0), px(thumb.length as f32)),
            )
        })
    }
}

impl Drag {
    fn scroll_to_pointer(&mut self, list: &ListState, track: Bounds<Pixels>, pointer: Pixels) {
        let Some(thumb) = self.extent.thumb_bounds(track, self.offset) else {
            return;
        };
        let travel = track.size.height - thumb.size.height;
        if travel > px(0.0) {
            let fraction =
                (f32::from(pointer - track.top() - self.grab) / f32::from(travel)).clamp(0.0, 1.0);
            self.offset = self.extent.maximum_offset() * fraction;
            list.scroll_to(self.extent.logical_offset(self.offset));
        }
    }
}
