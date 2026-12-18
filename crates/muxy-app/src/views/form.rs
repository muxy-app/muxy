use gpui::{
    App, AppContext, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement,
    ParentElement, SharedString, Stateful, Styled, Subscription, Window, div,
};
use muxy_ui::form::{NextControl, PreviousControl, advance_focus};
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

pub(super) fn traversal<E: InteractiveElement>(
    element: E,
    fields: fn(&AppModel, &App) -> Vec<FocusHandle>,
    cx: &mut Context<AppModel>,
) -> E {
    element
        .key_context("Form")
        .on_action(cx.listener(move |model, _: &NextControl, window, cx| {
            advance_focus(&fields(model, cx), false, window, cx);
        }))
        .on_action(cx.listener(move |model, _: &PreviousControl, window, cx| {
            advance_focus(&fields(model, cx), true, window, cx);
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
