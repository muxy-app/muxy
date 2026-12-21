use muxy_ui::controls::ControlSize;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AppContext, Context, Entity, FontWeight, SharedString, Subscription, Window,
};
use muxy_ui::text_input::{InputEvent, TextInput};
use muxy_ui::{Length, Scroll, Text, TextStyle};

use crate::model::AppModel;

pub(super) fn input(
    model: &AppModel,
    id: &str,
    label: &'static str,
    cx: &mut Context<AppModel>,
    configure: impl FnOnce(TextInput) -> TextInput,
) -> Entity<TextInput> {
    sized_input(model, id, label, ControlSize::Medium, cx, configure)
}

pub(super) fn small_input(
    model: &AppModel,
    id: &str,
    label: &'static str,
    cx: &mut Context<AppModel>,
    configure: impl FnOnce(TextInput) -> TextInput,
) -> Entity<TextInput> {
    sized_input(model, id, label, ControlSize::Small, cx, configure)
}

fn sized_input(
    model: &AppModel,
    id: &str,
    label: &'static str,
    size: ControlSize,
    cx: &mut Context<AppModel>,
    configure: impl FnOnce(TextInput) -> TextInput,
) -> Entity<TextInput> {
    let style = size.input_style(&model.style());
    cx.new(|cx| {
        configure(TextInput::new(style, cx))
            .with_accessible_label(label)
            .with_accessibility_id(format!("settings-field-{id}"))
    })
}

pub(super) fn bind(
    input: &Entity<TextInput>,
    submit: fn(&mut AppModel, &mut Context<AppModel>),
    changed: fn(&mut AppModel, &Entity<TextInput>, &mut Context<AppModel>),
    cx: &mut Context<AppModel>,
) -> Subscription {
    cx.subscribe(input, move |model, input, event, cx| match event {
        InputEvent::Submitted => submit(model, cx),
        InputEvent::Cancelled => model.dismiss_overlay(cx),
        InputEvent::Changed => changed(model, &input, cx),
    })
}

pub(super) fn menu_context() -> runtime::KeyContext {
    let mut context = runtime::KeyContext::default();
    context.add(muxy_ui::menu::KEY_CONTEXT);
    context.add(muxy_ui::form::KEY_CONTEXT);
    context
}

pub(super) fn traversal(element: Scroll, model: &AppModel, cx: &mut Context<AppModel>) -> Scroll {
    element
        .contain_focus(&model.overlay_focus)
        .on_key_down(cx.listener(|model, event: &runtime::KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
                model.dismiss_overlay(cx);
            }
        }))
}

pub(super) fn modal(
    model: &AppModel,
    window: &Window,
    id: &'static str,
    title: SharedString,
) -> Scroll {
    let style = &model.style();
    Popover::new(style)
        .modal(
            window.viewport_size(),
            id,
            title.clone(),
            Length::scaled(460.0),
        )
        .test_selector(|| id.into())
        .child(Text::new(style, title).text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD)))
}
