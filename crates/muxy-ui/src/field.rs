use crate::popover::PopoverAnchor;
use crate::{Identified, Stack};
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px};

pub fn picker(trigger: Stack<Identified>, anchor: PopoverAnchor) -> AnyElement {
    div()
        .flex()
        .min_w(px(0.0))
        .child(trigger)
        .on_children_prepainted(move |bounds, window, _| {
            anchor.set(
                bounds
                    .first()
                    .copied()
                    .filter(|bounds| window.content_mask().bounds.intersects(bounds)),
            );
        })
        .into_any_element()
}
