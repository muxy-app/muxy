use crate::components::{h_flex, v_flex};
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, PromptButton, Render, Role, StatefulInteractiveElement, Styled,
    Subscription, Toggled, Window, div, px,
};

use super::{Answer, Request};
use crate::{
    controls::{self, Style},
    form, popover,
    text_input::{InputEvent, TextInput},
    theme::Metrics,
};

pub(super) struct Dialog {
    title: String,
    message: String,
    buttons: Vec<PromptButton>,
    request: Request,
    input: Option<Entity<TextInput>>,
    focus: FocusHandle,
    dismissed: bool,
    _input_subscription: Option<Subscription>,
}

impl Dialog {
    #[cfg(test)]
    pub(super) fn look(&self) -> (gpui::Hsla, gpui::Pixels) {
        (
            self.request.style.theme.bg,
            self.request.style.metrics.scaled(1.0),
        )
    }

    #[cfg(test)]
    pub(super) fn danger(&self) -> Option<usize> {
        self.request.danger
    }

    #[cfg(test)]
    pub(super) fn tick(&mut self, index: usize) {
        if let Some(checkbox) = self.request.choices.checkboxes.get_mut(index) {
            checkbox.checked = true;
        }
    }

    pub(super) fn new(
        title: &str,
        message: Option<&str>,
        buttons: &[PromptButton],
        mut request: Request,
        cx: &mut Context<Self>,
    ) -> Self {
        if request.cancel.is_none() {
            request.cancel = buttons
                .iter()
                .position(|button| matches!(button, PromptButton::Cancel(_)));
        }
        request.default = request
            .default
            .or_else(|| (!buttons.is_empty()).then_some(0));
        let input = request.input.as_ref().map(|(value, placeholder)| {
            cx.new(|cx| {
                let mut field = TextInput::new(
                    controls::ControlSize::Medium.input_style(&request.style),
                    cx,
                );
                field.set_text(value.clone(), cx);
                field.set_accessible_name(title.to_owned());
                field.set_placeholder(placeholder.clone());
                field
            })
        });
        let subscription = input.as_ref().map(|input| {
            cx.subscribe(input, |view: &mut Self, input, event, cx| match event {
                InputEvent::Submitted => view.finish(view.request.default, cx),
                InputEvent::Cancelled => view.finish(view.request.cancel, cx),
                InputEvent::Changed => {
                    let text = input.read(cx).text();
                    if let Some(limit) = view.request.input_limit
                        && let Some((boundary, _)) = text.char_indices().nth(limit)
                    {
                        let text = text[..boundary].to_owned();
                        input.update(cx, |input, cx| input.set_text(text, cx));
                    }
                }
            })
        });
        Self {
            title: title.into(),
            message: message.unwrap_or_default().into(),
            buttons: buttons.to_vec(),
            request,
            input,
            focus: cx.focus_handle(),
            dismissed: false,
            _input_subscription: subscription,
        }
    }

    pub(super) fn pending(&self) -> bool {
        !self.dismissed
    }

    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.finish(None, cx);
    }

    pub(super) fn finish(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.dismissed {
            return;
        }
        self.dismissed = true;
        let answer = Answer {
            index,
            prompt: self
                .input
                .as_ref()
                .map_or_default(|input| input.read(cx).text().to_owned()),
            picked: self.request.choices.picker.as_ref().and_then(|picker| {
                (picker.selected < picker.items.len()).then_some(picker.selected)
            }),
            checked: self
                .request
                .choices
                .checkboxes
                .iter()
                .map(|checkbox| checkbox.checked)
                .collect(),
        };
        self.request.completion.complete(answer);
        cx.emit(gpui::PromptResponse(index.unwrap_or(usize::MAX)));
        cx.notify();
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        self.request.completion.complete(Answer::default());
    }
}

impl Focusable for Dialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input
            .as_ref()
            .map_or_else(|| self.focus.clone(), |input| input.focus_handle(cx))
    }
}

impl EventEmitter<gpui::PromptResponse> for Dialog {}

impl Render for Dialog {
    #[allow(
        clippy::too_many_lines,
        reason = "Declarative dialog controls and event wiring"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.dismissed && !self.focus.contains_focused(window, cx) {
            let focus = self.focus_handle(cx);
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let style = &self.request.style;
        let Style { theme, metrics } = style;
        let window_metrics = Metrics::of_window(window);
        let mut body = v_flex()
            .id("dialog-body")
            .gap(metrics.spacing5())
            .px(metrics.spacing8())
            .pt(metrics.scaled(14.0))
            .pb(metrics.spacing7())
            .max_h(window_metrics.scaled(480.0))
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(popover::dialog_title(style, self.title.clone().into()))
            .child(
                div()
                    .text_color(theme.fg_muted)
                    .text_size(metrics.font_headline())
                    .line_height(metrics.spacing8())
                    .child(self.message.clone()),
            );
        if let Some(input) = &self.input {
            body = body.child(controls::text_field(style, "dialog-input", input, None));
        }
        if let Some(picker) = &self.request.choices.picker {
            let mut choices = v_flex()
                .id("dialog-choices")
                .role(Role::RadioGroup)
                .aria_label(picker.label.clone())
                .gap(metrics.spacing5())
                .child(div().child(picker.label.clone()));
            for (index, label) in picker.items.iter().enumerate() {
                let selected = picker.selected == index;
                let weak = cx.entity().downgrade();
                choices = choices.child(
                    controls::button(
                        style,
                        &format!("dialog-choice-{index}"),
                        controls::Button::secondary(&format!(
                            "{} {label}",
                            if selected { "●" } else { "○" }
                        ))
                        .named(label),
                        move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                if let Some(picker) = &mut view.request.choices.picker {
                                    picker.selected = index;
                                }
                                cx.notify();
                            });
                        },
                    )
                    .role(Role::RadioButton)
                    .aria_toggled(if selected {
                        Toggled::True
                    } else {
                        Toggled::False
                    }),
                );
            }
            body = body.child(choices);
        }
        for (index, checkbox) in self.request.choices.checkboxes.iter().enumerate() {
            let weak = cx.entity().downgrade();
            let checked = checkbox.checked;
            let enabled = checkbox.enabled;
            body = body.child(
                h_flex()
                    .gap(metrics.spacing4())
                    .child(
                        controls::Switch::new(
                            style,
                            gpui::SharedString::from(format!(
                                "settings-toggle-dialog-checkbox-{index}"
                            )),
                            &checkbox.label,
                            checked,
                        )
                        .enabled(enabled)
                        .on_activate(move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                if let Some(checkbox) =
                                    view.request.choices.checkboxes.get_mut(index)
                                {
                                    checkbox.checked = !checkbox.checked;
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        div()
                            .when(!enabled, |label| label.opacity(controls::DISABLED))
                            .child(checkbox.label.clone()),
                    ),
            );
        }
        let mut buttons = popover::dialog_footer(style)
            .debug_selector(|| "dialog-buttons".into())
            .when(self.buttons.len() > 3, |buttons| {
                buttons.flex_col().items_stretch()
            });
        for (index, button) in self.buttons.iter().enumerate() {
            let weak = cx.entity().downgrade();
            buttons = buttons.child(controls::button(
                style,
                &format!("dialog-answer-{index}"),
                if self.request.danger == Some(index) {
                    controls::Button::danger(button.label())
                } else if self.request.default == Some(index) {
                    controls::Button::primary(button.label())
                } else if self.request.cancel == Some(index) {
                    controls::Button::ghost(button.label())
                } else {
                    controls::Button::secondary(button.label())
                },
                move |_, _, cx| {
                    let _ = weak.update(cx, |view, cx| view.finish(Some(index), cx));
                },
            ));
        }
        h_flex()
            .size_full()
            .justify_center()
            .bg(popover::modal_backdrop(theme))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                form::traversal(popover::dialog_frame(theme, *metrics), &self.focus)
                    .id("dialog-card")
                    .key_context(form::KEY_CONTEXT)
                    .role(Role::Dialog)
                    .aria_label(self.title.clone())
                    .aria_description(self.message.clone())
                    .track_focus(&self.focus)
                    .w(window_metrics.scaled(520.0))
                    .max_w_full()
                    .max_h((window.viewport_size().height - px(16.0)).max(px(0.0)))
                    .overflow_hidden()
                    .text_size(metrics.font_emphasis())
                    .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => view.finish(view.request.cancel, cx),
                            "enter" if view.input.is_none() => {
                                view.finish(view.request.default, cx);
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }))
                    .child(body)
                    .child(buttons),
            )
    }
}
