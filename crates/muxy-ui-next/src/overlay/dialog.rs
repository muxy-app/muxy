use std::fmt;

use rune::{El, TextEdit, Transition, Tx, col, row, text};

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "The borrowed AppKit view connects Rune to the parent NSWindow."
)]
mod macos;

use super::{OverlayStack, Popover};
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

#[derive(Default)]
enum InputLayout {
    #[default]
    Field,
    Editor(Option<rune::PointerPress>),
    Password(Option<String>),
    Prompt(bool),
}

pub struct DialogState<S> {
    pending: Option<(Dialog, Reply<S>)>,
    #[cfg(target_os = "macos")]
    sheet: Option<macos::Sheet>,
    layout: InputLayout,
    edit: TextEdit,
    checked: bool,
}

impl<S> Default for DialogState<S> {
    fn default() -> Self {
        Self {
            pending: None,
            #[cfg(target_os = "macos")]
            sheet: None,
            layout: InputLayout::default(),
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
        self.layout = InputLayout::default();
        self.checked = false;
        self.edit = TextEdit::new(dialog.input.as_ref().map_or("", |i| i.0.as_str()));
        self.pending = Some((dialog, Box::new(reply)));
        Ok(())
    }

    fn append_controls(
        &self,
        k: &rune_kit::Kit,
        content: &mut El,
        body: Option<El>,
        label: Option<&str>,
        access: impl Fn(&mut S) -> &mut Self + 'static,
    ) where
        S: 'static,
    {
        let m = k.ext::<Metrics>();
        if let InputLayout::Password(Some(error)) = &self.layout {
            content.push_child(
                text(error)
                    .role("alert")
                    .font(m.popover_text(k.caption()))
                    .color(k.c.danger.icon)
                    .wrap(),
            );
        }
        content.extend_children(body);
        if let Some(label) = label {
            let check = checkbox(k, label, self.checked, State::Rest)
                .tab_always(true)
                .gap(m.space_8())
                .child(Text::Body.truncated(k, label).a11y_hidden())
                .on_press(move |s: &mut S| {
                    let state = access(s);
                    state.checked = !state.checked;
                });
            content.push_child(check);
        }
    }

    pub fn optional_prompt(&mut self) {
        self.layout = InputLayout::Prompt(false);
    }

    pub fn editor(&mut self) {
        self.edit.set_selection(0, self.edit.text.len());
        self.layout = InputLayout::Editor(None);
    }

    pub fn position_editor(&mut self, point: Option<rune::PointerPress>) {
        if let InputLayout::Editor(origin) = &mut self.layout {
            *origin = point;
        }
    }

    pub fn secure_input(&mut self, error: Option<String>) {
        self.layout = InputLayout::Password(error);
        self.edit.set_secure(true);
    }

    pub fn request(&self) -> Option<&Dialog> {
        self.pending.as_ref().map(|p| &p.0)
    }

    pub fn request_mut(&mut self) -> Option<&mut Dialog> {
        self.pending.as_mut().map(|p| &mut p.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Prompt,
    Form,
    Compact,
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn dialog(
        &mut self,
        key: &str,
        state: &DialogState<S>,
        access: impl Fn(&mut S) -> &mut DialogState<S> + Copy + 'static,
        body: Option<El>,
    ) {
        let layout = if body.is_some() || state.request().is_some_and(|r| r.input.is_some()) {
            Layout::Form
        } else {
            Layout::Prompt
        };
        self.dialog_layout(key, state, access, body, layout);
    }

    pub fn compact_dialog(
        &mut self,
        key: &str,
        state: &DialogState<S>,
        access: impl Fn(&mut S) -> &mut DialogState<S> + Copy + 'static,
        build: impl FnOnce(f32, f32) -> El,
    ) {
        let m = self.k.ext::<Metrics>();
        let width = m.card_width().min(self.cx.window_width() - m.space_16());
        let body = build(width, self.cx.window_height());
        self.dialog_layout(key, state, access, Some(body), Layout::Compact);
    }

    pub fn dialog_with_popups(
        &mut self,
        key: &str,
        state: &DialogState<S>,
        access: impl Fn(&mut S) -> &mut DialogState<S> + Copy + 'static,
        build: impl FnOnce(&mut Self) -> Option<El>,
    ) {
        let mut inner = Self::new(self.k, self.cx);
        let body = build(&mut inner);
        self.dialog(key, state, access, body);
        self.layer.extend(inner.layer);
    }

    fn prompt_body(
        &self,
        key: &str,
        mut content: El,
        actions: El,
        input: Option<El>,
        expanded: bool,
        access: impl Fn(&mut S) -> &mut DialogState<S> + Copy + 'static,
    ) -> El {
        let k = self.k;
        let m = k.ext::<Metrics>();
        let mut footer = row().w_full().gap(m.space_6());
        if expanded {
            content.extend_children(input);
        } else {
            let field = format!("{key}-input");
            footer.push_child(
                Button::new(ButtonKind::Secondary, crate::tr!("Add Prompt"))
                    .build(k)
                    .key(format!("{key}-add-prompt"))
                    .tab_always(true)
                    .press_on_return()
                    .on_press(move |s: &mut S, tx: &mut Tx| {
                        access(s).layout = InputLayout::Prompt(true);
                        tx.focus(&field, false);
                    }),
            );
        }
        footer.push_child(
            actions
                .gap(m.space_6())
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        );
        content.child(footer)
    }

    fn dialog_layout(
        &mut self,
        key: &str,
        state: &DialogState<S>,
        access: impl Fn(&mut S) -> &mut DialogState<S> + Copy + 'static,
        body: Option<El>,
        layout: Layout,
    ) {
        let Some((request, _)) = &state.pending else {
            return;
        };
        let k = self.k;
        let m = k.ext::<Metrics>();
        let default = request.default;
        let finish = move |s: &mut S, index: Option<usize>, tx: &mut Tx| {
            let state = access(s);
            if index == Some(default) && state.edit.is_secure() && state.edit.text.is_empty() {
                return;
            }
            if let Some((dialog, reply)) = state.pending.take() {
                let input = dialog.input.as_ref().map(|_| state.edit.text.clone());
                state.edit = TextEdit::new("");
                let answer = dialog.answer(index, state.checked, input);
                reply(s, answer, tx);
            }
        };
        let input = request.input.as_ref().map(|(_, placeholder)| {
            TextInput::new(format!("{key}-input"), &state.edit, move |s| {
                &mut access(s).edit
            })
            .label(&request.title)
            .placeholder(placeholder)
            .on_cancel(move |s, tx| finish(s, None, tx))
            .build(k)
        });

        let actions = request.actions(k, key, layout, finish);
        let mut dialog = rune_kit::Dialog::new(key, &request.title)
            .click_outside(false)
            .header(false)
            .on_close_tx(move |s, tx| finish(s, None, tx));
        if let InputLayout::Prompt(expanded) = state.layout {
            let content = request
                .content(k, Layout::Form, false, m.space_12(), k.c.text_muted)
                .children(body);
            let prompt = self.prompt_body(key, content, actions, input, expanded, access);
            self.modal(
                dialog.body_scrollable(true).child(prompt),
                Modal::Confirmation,
            );
            return;
        }
        if let InputLayout::Editor(origin) = state.layout {
            let frame = Popover::sections(k)
                .child(Popover::header(k, &request.title))
                .child(Popover::body(k).children(input))
                .child(Popover::footer(k).child(actions.gap(m.space_6())))
                .modal_tx(true, move |s, tx| finish(s, None, tx));
            let size = [m.editor_width(), m.editor_height()];
            self.positioned(key, &request.title, frame, origin, size);
            return;
        }
        let secure = state.edit.is_secure();
        let gap = match layout {
            Layout::Compact => m.space_12(),
            Layout::Form => m.space_14(),
            Layout::Prompt => m.space_10(),
        };
        let ink = if secure {
            k.c.text_muted
        } else {
            k.c.text_base
        };
        let mut content = request.content(k, layout, secure, gap, ink);
        content.extend_children(input);
        state.append_controls(k, &mut content, body, request.checkbox.as_deref(), access);
        if layout == Layout::Prompt {
            let body = content
                .shrink()
                .min_h(0.0)
                .max_h(m.prompt_height())
                .scroll(rune::ScrollSpec::default());
            let prompt = col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .gap(m.space_20())
                .child(body)
                .child(actions);
            self.modal(dialog.child(prompt), Modal::Prompt);
        } else {
            let width = if secure {
                m.form_width()
            } else if layout == Layout::Compact {
                m.card_width()
            } else {
                m.dialog_width()
            };
            let actions = if secure {
                actions.pt(m.space_6()).gap(m.space_6())
            } else {
                actions
            };
            dialog = dialog.body_scrollable(true).child(content.child(actions));
            self.modal(dialog, Modal::Card(width));
        }
    }
}

impl Dialog {
    fn content(
        &self,
        k: &rune_kit::Kit,
        layout: Layout,
        secure: bool,
        gap: f32,
        ink: rune::Color,
    ) -> El {
        let m = k.ext::<Metrics>();
        let mut content = col().w_full().gap(gap).child(
            text(self.title.clone())
                .role("heading")
                .wrap()
                .font(match layout {
                    Layout::Form => Metrics::semibold(m.popover_text(m.headline())),
                    Layout::Compact => Metrics::semibold(m.popover_text(k.ty.body)),
                    Layout::Prompt => m.headline(),
                })
                .color(k.c.text_base),
        );
        if !self.message.is_empty() {
            content.push_child(
                text(self.message.clone())
                    .font(if secure {
                        m.popover_text(k.caption())
                    } else if layout != Layout::Prompt {
                        k.ty.body
                    } else {
                        m.field()
                    })
                    .color(ink)
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        }
        content
    }

    fn actions<S: 'static>(
        &self,
        k: &rune_kit::Kit,
        key: &str,
        layout: Layout,
        finish: impl Fn(&mut S, Option<usize>, &mut Tx) + Copy + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        let form = layout != Layout::Prompt;
        let mut footer = if !form && self.buttons.len() > 3 {
            col()
        } else {
            row().flex_wrap()
        }
        .w_full()
        .justify_end()
        .gap(m.space_8());
        if layout == Layout::Compact {
            footer = footer.justify_between();
        }
        for pos in 0..self.buttons.len() {
            let index = if form {
                self.buttons.len() - pos - 1
            } else {
                pos
            };
            let action = &self.buttons[index];
            let kind = if form || action.kind == ButtonKind::Danger {
                action.kind
            } else {
                ButtonKind::Secondary
            };
            let button = Button::new(kind, &action.label).state(if action.enabled {
                State::Rest
            } else {
                State::Disabled
            });
            let mut button = if layout == Layout::Compact {
                button.build_on_card(k)
            } else {
                button.build(k)
            }
            .key(format!("{key}-action-{index}"))
            .tab_always(true)
            .press_on_return();
            if action.enabled {
                button = button.on_press(move |s: &mut S, tx: &mut Tx| finish(s, Some(index), tx));
                if index == self.default {
                    button = button.default_button();
                    if !form {
                        button = button.autofocus();
                    }
                }
            }
            footer.push_child(button);
        }
        footer
    }
}

#[derive(Clone, Copy)]
enum Modal {
    Card(f32),
    Confirmation,
    Prompt,
    Picker,
    Popover(f32),
    Page(f32, f32),
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn positioned(
        &mut self,
        key: &str,
        name: &str,
        frame: El,
        origin: Option<rune::PointerPress>,
        [panel_width, panel_height]: [f32; 2],
    ) {
        let k = self.k;
        let m = k.ext::<Metrics>();
        let (width, height) = (self.cx.window_width(), self.cx.window_height());
        let margin = m.space_8();
        let x = origin.map_or(width / 2.0 - m.editor_offset(), |p| p.x);
        let y = origin.map_or(height / 3.0, |p| p.y);
        let x = x.clamp(margin, (width - panel_width - margin).max(margin));
        let y = y.clamp(margin, (height - panel_height - margin).max(margin));
        let surface = frame
            .key(key)
            .role("dialog")
            .label(name)
            .pin(Some(x), Some(y), None, None)
            .w(panel_width.min((width - m.space_16()).max(0.0)))
            .max_h((height - m.space_16()).max(0.0))
            .padding(m.space_4() + m.stroke())
            .fill(k.c.bg_base)
            .radius(k.radius.lg)
            .border(m.stroke(), k.c.border_base)
            .transition(Transition::opacity());
        let surface = k.elevate(surface, &k.elevation.floating);
        self.layer.push(Token::Standard.apply(surface, self.cx));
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
        self.modal(dialog, Modal::Picker);
    }

    pub fn page_dialog(
        &mut self,
        key: &str,
        name: &str,
        page: El,
        [width, height]: [f32; 2],
        click_outside: bool,
        dismiss: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let m = self.k.ext::<Metrics>();
        let top = m.page_top().min(self.cx.window_height() / 4.);
        let width = width.min((self.cx.window_width() - m.space_20() * 2.).max(0.));
        let height = height.min(self.cx.window_height() - top - m.space_20()) - m.stroke() * 2.;
        let dialog = rune_kit::Dialog::new(key, name)
            .header(false)
            .click_outside(click_outside)
            .preserve_focus_on_body_press(true)
            .child(
                page.h(height.max(0.))
                    .radius(self.k.radius.xl - m.stroke())
                    .clip_rounded(self.k.radius.xl - m.stroke()),
            )
            .on_close_tx(dismiss);
        self.modal(dialog, Modal::Page(width, top));
    }

    pub fn popover_dialog(
        &mut self,
        key: &str,
        name: &str,
        body: El,
        width: f32,
        dismiss: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let dialog = rune_kit::Dialog::new(key, name)
            .header(false)
            .click_outside(true)
            .preserve_focus_on_body_press(true)
            .child(body)
            .on_close_tx(dismiss);
        self.modal(dialog, Modal::Popover(width));
    }

    pub fn form_card(
        &mut self,
        key: &str,
        name: &str,
        body: El,
        dismiss: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let dialog = rune_kit::Dialog::new(key, name)
            .header(false)
            .body_scrollable(true)
            .preserve_focus_on_body_press(true)
            .child(body)
            .on_close_tx(dismiss);
        self.modal(dialog, Modal::Card(self.k.ext::<Metrics>().form_width()));
    }

    fn modal(&mut self, dialog: rune_kit::Dialog, kind: Modal) {
        let m = self.k.ext::<Metrics>();
        let mut kit = self.k.clone();
        let (width, placement) = match kind {
            Modal::Page(width, top) => {
                kit.c.scrim = crate::theme::page_scrim();
                if let Some(dm) = &mut kit.metrics.dialog {
                    dm.radius = kit.radius.xl;
                }
                (width, Some((top, m.space_20())))
            }
            Modal::Confirmation => (m.form_width(), None),
            Modal::Prompt => {
                kit.elevation.overlay.clear();
                (m.prompt_width(), None)
            }
            Modal::Card(width) | Modal::Popover(width) => {
                (width, Some((m.picker_top(), m.space_32())))
            }
            Modal::Picker => {
                let top = if self.cx.window_width() < m.picker_width() {
                    m.space_16()
                } else {
                    (m.picker_top() - self.shadow_inset()).max(0.)
                };
                let bottom = (self.cx.window_height() - top - m.picker_height()).max(m.space_16());
                (m.picker_width(), Some((top, bottom)))
            }
        };
        if !matches!(kind, Modal::Prompt)
            && let Some(dm) = &mut kit.metrics.dialog
        {
            dm.border_width = m.stroke();
            dm.padding = if matches!(kind, Modal::Popover(_)) {
                m.space_4() + m.stroke()
            } else if matches!(kind, Modal::Picker | Modal::Page(..)) {
                m.stroke()
            } else {
                m.space_20() + m.stroke()
            };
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
                if let Some((top, bottom)) = placement {
                    el = el.justify_start().pt(top).pb(bottom);
                }
                transition = transition.combined(Transition::scale(DIALOG_SCALE));
            }
            self.layer
                .push(Token::Standard.apply(el.transition(transition), self.cx));
        }
    }
}
