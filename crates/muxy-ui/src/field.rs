use crate::controls::{self, Style};
use crate::popover::PopoverAnchor;
use gpui::{
    AnyElement, App, ClickEvent, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    div, px,
};

pub fn picker(
    style: &Style,
    id: &'static str,
    name: &str,
    value: &str,
    width: Option<f32>,
    anchor: PopoverAnchor,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .flex()
        .min_w(px(0.0))
        .debug_selector(move || format!("settings-picker-{id}"))
        .child(controls::picker_trigger(
            style, id, name, value, width, false, on_open,
        ))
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
