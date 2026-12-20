use gpui::{Div, InteractiveElement, ParentElement, Stateful, Styled, div};
use muxy_ui::form::{NextControl, PreviousControl, advance_focus_within};
use muxy_ui::runtime::{
    self, AppContext, Context, Entity, FontWeight, SharedString, Subscription, Window,
};
use muxy_ui::text_input::{InputEvent, InputStyle, TextInput};

use crate::model::AppModel;

pub(super) fn input(
    model: &AppModel,
    id: &str,
    label: &'static str,
    cx: &mut Context<AppModel>,
    configure: impl FnOnce(TextInput) -> TextInput,
) -> Entity<TextInput> {
    let style = InputStyle::field(&model.theme, &model.metrics);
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

pub(super) fn traversal<E: InteractiveElement>(
    element: E,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> E {
    track_focus(element, model, cx)
        .key_context(muxy_ui::form::KEY_CONTEXT)
        .on_key_down(cx.listener(|model, event: &runtime::KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
                model.dismiss_overlay(cx);
            }
        }))
}

pub(super) fn track_focus<E: InteractiveElement>(
    element: E,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> E {
    element
        .track_focus(&model.overlay_focus)
        .on_action(cx.listener(|model, _: &NextControl, window, cx| {
            advance_focus_within(&model.overlay_focus, false, window, cx);
        }))
        .on_action(cx.listener(|model, _: &PreviousControl, window, cx| {
            advance_focus_within(&model.overlay_focus, true, window, cx);
        }))
}

pub(super) fn modal(
    model: &AppModel,
    window: &Window,
    id: &'static str,
    title: SharedString,
) -> Stateful<Div> {
    muxy_ui::popover::modal_card(
        &model.theme,
        model.metrics,
        window.viewport_size(),
        id,
        title.clone(),
        model.metrics.scaled(460.0),
    )
    .debug_selector(|| id.into())
    .child(
        div()
            .text_size(model.metrics.font_headline())
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}
