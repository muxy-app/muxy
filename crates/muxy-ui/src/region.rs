use crate::Color;
use gpui::{
    AnyElement, App, Bounds, FocusHandle, Keystroke, ListAlignment, ListState, Pixels, Subscription,
};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListOffset {
    pub item_ix: usize,
    pub offset_in_item: Pixels,
}

#[derive(Clone, Debug)]
pub struct VirtualListState(pub(crate) ListState);

impl VirtualListState {
    pub fn new(count: usize, overdraw: Pixels) -> Self {
        Self(ListState::new(count, ListAlignment::Top, overdraw))
    }

    pub fn reset(&self, count: usize) {
        self.0.reset(count);
    }

    pub fn remeasure(&self) {
        crate::scrollbar::remeasure_list(&self.0);
    }

    pub fn splice_focusable(
        &self,
        range: Range<usize>,
        handles: impl IntoIterator<Item = Option<FocusHandle>>,
    ) {
        self.0.splice_focusable(range, handles);
    }

    pub fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.viewport_bounds()
    }

    pub fn bounds_for_item(&self, index: usize) -> Option<Bounds<Pixels>> {
        self.0.bounds_for_item(index)
    }

    pub fn scroll_to_reveal_item(&self, index: usize) {
        self.0.scroll_to_reveal_item(index);
    }

    pub fn logical_scroll_top(&self) -> ListOffset {
        let gpui::ListOffset {
            item_ix,
            offset_in_item,
        } = self.0.logical_scroll_top();
        ListOffset {
            item_ix,
            offset_in_item,
        }
    }

    pub fn scroll_to(&self, offset: ListOffset) {
        self.0.scroll_to(gpui::ListOffset {
            item_ix: offset.item_ix,
            offset_in_item: offset.offset_in_item,
        });
    }

    pub fn scrollbar(
        &self,
        scrollbar: &crate::scrollbar::ListScrollbar,
        color: Color,
    ) -> AnyElement {
        scrollbar.element(&self.0, color)
    }
}

#[must_use]
pub struct KeystrokeRecorder {
    _subscription: Subscription,
}

impl std::fmt::Debug for KeystrokeRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeystrokeRecorder").finish_non_exhaustive()
    }
}

impl KeystrokeRecorder {
    pub fn new(
        focus: &FocusHandle,
        cx: &mut App,
        mut record: impl FnMut(&Keystroke, &mut App) + 'static,
    ) -> Self {
        let focus = focus.clone();
        let subscription = cx.intercept_keystrokes(move |event, window, cx| {
            if focus.is_focused(window) {
                record(&event.keystroke, cx);
            }
        });
        Self {
            _subscription: subscription,
        }
    }
}
