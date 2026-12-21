use crate::popover::PopoverAnchor;
use crate::{Identified, Stack};
use gpui::{AnyElement, App, FocusHandle, IntoElement, ParentElement, Styled, div, px};

#[derive(Clone, Debug)]
pub struct PickerAnchor {
    pub bounds: PopoverAnchor,
    pub focus: FocusHandle,
}

impl PickerAnchor {
    pub fn new(cx: &App) -> Self {
        Self {
            bounds: PopoverAnchor::default(),
            focus: cx.focus_handle(),
        }
    }
}

pub fn picker(trigger: Stack<Identified>, anchor: &PickerAnchor) -> AnyElement {
    let target = anchor.bounds.clone();
    div()
        .flex()
        .min_w(px(0.0))
        .child(trigger.track_focus(&anchor.focus))
        .on_children_prepainted(move |bounds, window, _| {
            target.set(
                bounds
                    .first()
                    .copied()
                    .filter(|bounds| window.content_mask().bounds.intersects(bounds)),
            );
        })
        .into_any_element()
}
