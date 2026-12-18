use crate::controls::{self, Style};
use crate::popover::PopoverAnchor;
use crate::text_input::TextInput;
use gpui::{
    AnyElement, App, ClickEvent, Entity, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, div, px,
};

pub fn text(
    style: Style,
    id: &'static str,
    input: &Entity<TextInput>,
    width: Option<f32>,
) -> AnyElement {
    div()
        .flex()
        .min_w(px(0.0))
        .debug_selector(move || format!("settings-field-{id}"))
        .child(controls::text_field(style, id, input, width))
        .into_any_element()
}

pub fn number(style: Style, id: &'static str, input: &Entity<TextInput>) -> AnyElement {
    div()
        .flex_none()
        .debug_selector(move || format!("settings-field-{id}"))
        .child(controls::text_field(style, id, input, Some(72.0)))
        .into_any_element()
}

pub fn picker(
    style: Style,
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
