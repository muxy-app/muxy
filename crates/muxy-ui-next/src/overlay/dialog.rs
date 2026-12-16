use std::fmt;

use rune::{El, TextEdit, Transition, Tx, col, row, text};

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "The borrowed AppKit view connects Rune to the parent NSWindow."
)]
mod macos;

use super::OverlayStack;
use crate::{
    Button, ButtonKind, State, Text, TextInput, checkbox,
    motion::{DIALOG_SCALE, Token},
    theme::Metrics,
};

#[derive(Debug, Clone)]
pub struct DialogButton {
    pub label: String,
    pub kind: ButtonKind,
    pub enabled: bool,
}

impl DialogButton {
    pub fn new(kind: ButtonKind, label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            kind,
            enabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogStyle {
    Informational,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct Dialog {
    pub style: DialogStyle,
    pub title: String,
    pub message: String,
    pub buttons: Vec<DialogButton>,
    pub default: usize,
    pub cancel: Option<usize>,
    pub checkbox: Option<String>,
    pub input: Option<(String, String)>,
}

impl Dialog {
    pub fn alert(
        title: impl Into<String>,
        message: impl Into<String>,
        ok: impl Into<String>,
    ) -> Self {
        Self {
            style: DialogStyle::Informational,
            title: title.into(),
            message: message.into(),
            buttons: vec![DialogButton::new(ButtonKind::Primary, ok)],
            default: 0,
            cancel: None,
            checkbox: None,
            input: None,
        }
    }

    pub fn confirm(
        title: impl Into<String>,
        message: impl Into<String>,
        primary: impl Into<String>,
        secondary: impl Into<String>,
    ) -> Self {
        let mut dialog = Self::alert(title, message, primary);
        dialog
            .buttons
            .push(DialogButton::new(ButtonKind::Secondary, secondary));
        dialog.style = DialogStyle::Warning;
        dialog.cancel = Some(1);
        dialog
    }

    #[must_use]
    pub fn danger(mut self) -> Self {
        self.style = DialogStyle::Critical;
        if let Some(action) = self.buttons.get_mut(self.default) {
            action.kind = ButtonKind::Danger;
        }
        self
    }

    pub fn form(
        title: impl Into<String>,
        primary: impl Into<String>,
        secondary: impl Into<String>,
    ) -> Self {
        Self::confirm(title, "", primary, secondary)
    }

    fn answer(&self, index: Option<usize>, checked: bool, input: Option<String>) -> DialogAnswer {
        if let Some(index) = index
            && Some(index) != self.cancel
            && self.buttons.get(index).is_some_and(|b| b.enabled)
        {
            DialogAnswer::Chosen {
                index,
                checked,
                input,
            }
        } else {
            DialogAnswer::Cancelled
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DialogAnswer {
    Cancelled,
    Chosen {
        index: usize,
        checked: bool,
        input: Option<String>,
    },
}

type Reply<S> = Box<dyn FnOnce(&mut S, DialogAnswer, &mut Tx)>;

pub struct DialogState<S> {
    pending: Option<(Dialog, Reply<S>)>,
    #[cfg(target_os = "macos")]
    sheet: Option<macos::Sheet>,
    edit: TextEdit,
    checked: bool,
}

impl<S> Default for DialogState<S> {
    fn default() -> Self {
        Self {
            pending: None,
            #[cfg(target_os = "macos")]
            sheet: None,
            edit: TextEdit::new(""),
            checked: false,
        }
    }
}

impl<S> fmt::Debug for DialogState<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogState")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl<S> DialogState<S> {
    pub fn is_open(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.sheet.as_ref().is_some_and(macos::Sheet::active) {
            return true;
        }
        self.pending.is_some()
    }

    pub fn present(
        &mut self,
        dialog: Dialog,
        parent: Option<&(rune::WindowHandle, rune::AppHandle<S>)>,
        reply: impl FnOnce(&mut S, DialogAnswer, &mut Tx) + Send + 'static,
    ) -> Result<(), String>
    where
        S: 'static,
    {
        #[cfg(target_os = "macos")]
        if let Some((window, app)) = parent {
            self.available()?;
            let app = app.clone();
            self.sheet = Some(macos::show(window, dialog, move |answer| {
                app.update(move |s, tx| reply(s, answer, tx));
            })?);
            return Ok(());
        }
        #[cfg(not(target_os = "macos"))]
        let _ = parent;
        self.open(dialog, reply)
    }

    fn available(&self) -> Result<(), String> {
        if self.is_open() {
            return Err("A dialog is already open".into());
        }
        Ok(())
    }

    pub fn open(
        &mut self,
        dialog: Dialog,
        reply: impl FnOnce(&mut S, DialogAnswer, &mut Tx) + 'static,
    ) -> Result<(), String> {
        self.available()?;
        self.checked = false;
        self.edit = TextEdit::new(dialog.input.as_ref().map_or("", |i| i.0.as_str()));
        self.pending = Some((dialog, Box::new(reply)));
        Ok(())
    }

    pub fn secure_input(&mut self) {
        self.edit.set_secure(true);
    }

    pub fn request(&self) -> Option<&Dialog> {
        self.pending.as_ref().map(|p| &p.0)
    }

    pub fn request_mut(&mut self) -> Option<&mut Dialog> {
        self.pending.as_mut().map(|p| &mut p.0)
    }
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn dialog(
        &mut self,
        key: &str,
        state: &DialogState<S>,
        access: impl Fn(&mut S) -> &mut DialogState<S> + Copy + 'static,
        body: Option<El>,
    ) {
        let Some((request, _)) = &state.pending else {
            return;
        };
        let k = self.k;
        let m = k.ext::<Metrics>();
        let empty_password = state.edit.is_secure() && state.edit.text.is_empty();
        let finish = move |s: &mut S, index: Option<usize>, tx: &mut Tx| {
            let state = access(s);
            if let Some((dialog, reply)) = state.pending.take() {
                let input = dialog.input.as_ref().map(|_| state.edit.text.clone());
                state.edit = TextEdit::new("");
                let answer = dialog.answer(index, state.checked, input);
                reply(s, answer, tx);
            }
        };
        let mut content = col().w_full().gap(m.space_12());
        if !request.message.is_empty() {
            content.push_child(
                text(request.message.clone())
                    .font(Text::Body.style(k))
                    .color(k.c.text_muted)
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        }
        if let Some((_, placeholder)) = &request.input {
            content.push_child(
                TextInput::new(format!("{key}-input"), &state.edit, move |s| {
                    &mut access(s).edit
                })
                .label(&request.title)
                .placeholder(placeholder)
                .on_cancel(move |s, tx| finish(s, None, tx))
                .build(k),
            );
        }
        let form = body.is_some();
        content.extend_children(body);
        if let Some(label) = &request.checkbox {
            let check = checkbox(k, label, state.checked, State::Rest)
                .tab_always(true)
                .gap(m.space_8())
                .child(Text::Body.truncated(k, label).a11y_hidden())
                .on_press(move |s: &mut S| {
                    let state = access(s);
                    state.checked = !state.checked;
                });
            content.push_child(check);
        }
        let mut footer = row().w_full().justify_end().flex_wrap().gap(m.space_8());
        for (index, action) in request.buttons.iter().enumerate().rev() {
            let enabled = action.enabled && !(empty_password && index == request.default);
            let mut button = Button::new(action.kind, &action.label)
                .state(if enabled {
                    State::Rest
                } else {
                    State::Disabled
                })
                .build(k)
                .key(format!("{key}-action-{index}"))
                .tab_always(true)
                .press_on_return();
            if enabled {
                button = button.on_press(move |s: &mut S, tx: &mut Tx| finish(s, Some(index), tx));
                if index == request.default {
                    button = button.default_button();
                    if !form && request.input.is_none() {
                        button = button.autofocus();
                    }
                }
            }
            footer.push_child(button);
        }
        let dialog = rune_kit::Dialog::new(key, &request.title)
            .click_outside(false)
            .body_scrollable(true)
            .child(content)
            .footer(footer)
            .on_close_tx(move |s, tx| finish(s, None, tx));
        self.modal(dialog, m.dialog_width(), None);
    }

    pub fn picker_dialog(
        &mut self,
        key: &str,
        name: &str,
        body: El,
        dismiss: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let dialog = rune_kit::Dialog::new(key, name)
            .header(false)
            .click_outside(true)
            .preserve_focus_on_body_press(true)
            .child(body)
            .on_close_tx(dismiss);
        let m = self.k.ext::<Metrics>();
        let top = if self.cx.window_width() < m.picker_width() {
            m.space_16()
        } else {
            m.picker_top()
        };
        let height = (self.cx.window_height() - top - m.space_16())
            .max(0.0)
            .min(m.picker_height());
        self.modal(dialog, m.picker_width(), Some((top, height)));
    }

    fn modal(&mut self, dialog: rune_kit::Dialog, width: f32, placement: Option<(f32, f32)>) {
        let m = self.k.ext::<Metrics>();
        let mut kit = self.k.clone();
        if placement.is_some()
            && let Some(dm) = &mut kit.metrics.dialog
        {
            dm.fill = Some(kit.c.bg_base);
            dm.border_width = m.stroke();
            dm.padding = m.stroke();
        }
        let mut layers = Vec::new();
        dialog
            .open(true)
            .fit()
            .width(width)
            .layer_margin(m.space_8())
            .close_button(false)
            .body_padded(true)
            .build(&kit, &mut layers);
        for (i, mut el) in layers.into_iter().enumerate() {
            let mut transition = Transition::opacity();
            if i != 0 {
                if let Some((top, height)) = placement {
                    el = el
                        .justify_start()
                        .pt(top)
                        .pb((self.cx.window_height() - top - height).max(0.0));
                }
                transition = transition.combined(Transition::scale(DIALOG_SCALE));
            }
            self.layer
                .push(Token::Standard.apply(el.transition(transition), self.cx));
        }
    }
}
