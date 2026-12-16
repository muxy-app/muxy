use std::{fmt, rc::Rc};

use rune::{El, Key, LiveRegion, Spring, TextEdit, Tx, TxHandler, col, row};
use rune_kit::Kit;

use crate::{
    Button, ButtonKind, Icon, Size, State, Text,
    controls::overlay,
    motion::QUICK,
    spinner,
    theme::{DISABLED_OPACITY, Metrics},
};

type Access<S> = Rc<dyn Fn(&mut S) -> &mut TextEdit>;

#[must_use]
pub struct TextInput<S> {
    key: String,
    input: rune_kit::TextInput,
    access: Access<S>,
    change: Option<TxHandler>,
    icon: Option<Icon>,
    error: Option<String>,
    focused: bool,
    has_value: bool,
    clear_label: Option<String>,
    state: State,
}

impl<S> fmt::Debug for TextInput<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextInput")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl<S: 'static> TextInput<S> {
    pub fn new(
        key: impl Into<String>,
        edit: &TextEdit,
        access: impl Fn(&mut S) -> &mut TextEdit + 'static,
    ) -> Self {
        let access: Access<S> = Rc::new(access);
        let paste = access.clone();
        let input = rune_kit::TextInput::new(edit)
            .plain()
            .width(None)
            .on_input_paste(move |s, content, _| {
                let text = content.text();
                if !text.contains(['\n', '\r']) {
                    return false;
                }
                paste(s).paste(&text.replace("\r\n", "\n").replace(['\n', '\r'], " "));
                true
            });
        Self {
            key: key.into(),
            input,
            access,
            change: None,
            icon: None,
            error: None,
            focused: edit.focused,
            has_value: !edit.text.is_empty(),
            clear_label: None,
            state: State::Rest,
        }
    }

    pub fn label(mut self, name: impl Into<String>) -> Self {
        self.input = self.input.label(name);
        self
    }

    pub fn placeholder(mut self, hint: impl Into<String>) -> Self {
        self.input = self.input.placeholder(hint);
        self
    }

    pub(crate) fn suggestions(mut self, active: Option<String>) -> Self {
        self.input = self
            .input
            .auto_complete(rune::AutoComplete::List)
            .active_descendant(active);
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn clear_button(mut self, name: impl Into<String>) -> Self {
        self.clear_label = self.has_value.then(|| name.into());
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        let message = message.into();
        self.input = self.input.invalid(true).description(&message);
        self.error = Some(message);
        self
    }

    pub fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&mut S, &mut Tx) + Clone + 'static) -> Self {
        self.input = self.input.on_change(f.clone());
        self.change = Some(TxHandler::new(f));
        self
    }

    pub fn on_submit(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.input = self.input.on_submit(f);
        self
    }

    pub fn on_cancel(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        let access = self.access.clone();
        self.input = self.input.on_key(move |s, event, tx| {
            if event.key != Key::Escape || access(s).preedit().is_some() {
                return false;
            }
            f(s, tx);
            true
        });
        self
    }

    fn clear(&self, k: &Kit, label: String) -> El {
        let access = self.access.clone();
        let key = self.key.clone();
        let button = Button::icon_only(ButtonKind::Ghost, Icon::X, label)
            .size(Size::Compact)
            .build(k)
            .key("clear")
            .on_press(move |s: &mut S, tx: &mut Tx| {
                access(s).replace_text_recorded("");
                tx.focus(&key, false);
            });
        match self.change.clone() {
            Some(change) => button.chain_on_press(change),
            None => button,
        }
    }

    pub fn in_field(mut self, k: &Kit, field: crate::Field<'_>) -> El {
        let error = self.error.take();
        let field = crate::Field {
            error: field.error.or(error.as_deref()),
            ..field
        };
        let invalid = field.error.is_some();
        self.input = self
            .input
            .label(field.label)
            .required(field.required)
            .invalid(invalid);
        field.build(k, self.render(k, invalid))
    }

    pub fn build(self, k: &Kit) -> El {
        let invalid = self.error.is_some();
        self.render(k, invalid)
    }

    fn render(mut self, k: &Kit, invalid: bool) -> El {
        let m = k.ext::<Metrics>();
        let c = k.c;
        if let Some(icon) = self.icon {
            self.input = self
                .input
                .leading(icon.build(k, Size::Default, c.icon_muted));
        }
        if self.state == State::Busy {
            self.input = self.input.trailing(spinner(k, Size::Default, c.text_muted));
        } else if let Some(label) = self.clear_label.take() {
            let clear = self.clear(k, label);
            self.input = self.input.trailing(clear);
        }
        let access = self.access;
        let field = self
            .input
            .text_style(Text::Body.style(k))
            .height(m.control())
            .on_edit(move |s| access(s))
            .build(&editor_kit(k, self.has_value));
        let field = chrome(k, field, self.state, self.focused, invalid);
        let mut group = col()
            .key(self.key)
            .busy(self.state == State::Busy)
            .w_full()
            .shrink()
            .gap(m.space_4())
            .child(field);
        if let Some(error) = self.error {
            group.push_child(
                Text::Label
                    .truncated(k, error)
                    .color(c.danger.fg)
                    .live_region(LiveRegion::Assertive),
            );
        }
        group
    }
}

pub(crate) fn editor_kit(k: &Kit, has_value: bool) -> Kit {
    let mut kit = k.clone();
    kit.c.text_faint = k.c.text_muted;
    kit.c.danger.fg = if has_value {
        k.c.text_base
    } else {
        k.c.text_muted
    };
    kit
}

pub(crate) fn chrome(k: &Kit, field: El, state: State, focused: bool, invalid: bool) -> El {
    let c = k.c;
    let m = k.ext::<Metrics>();
    let edge = if invalid { c.danger.fg } else { c.border_base };
    let field = field
        .instant_changes()
        .motion(Spring::NONE)
        .radius(k.radius.md)
        .border(m.stroke(), edge);
    let field = k.surface_state(
        field,
        state.preview(),
        if focused || state == State::Focus {
            c.bg_base
        } else {
            c.layer_02
        },
        c.layer_01,
        c.bg_base,
        state == State::Rest && !focused,
    );
    match state {
        State::Disabled => field.disabled(true).inert().layer_opacity(DISABLED_OPACITY),
        State::Busy => field.disabled(true).inert(),
        State::Focus => field.outline(m.focus_width(), m.space_2(), c.border_focus),
        _ => row()
            .key("field")
            .w_full()
            .child(field.hover_alone())
            .child(
                overlay()
                    .radius(k.radius.md)
                    .outline(m.focus_width(), m.space_2(), c.border_focus)
                    .group_focus_within("field")
                    .group_opacity(0.0, 1.0)
                    .group_motion(QUICK, QUICK),
            ),
    }
}

#[cfg(test)]
#[test]
fn paste_and_clear_are_separate_undo_steps_in_the_target_field() {
    use rune::{Env, Runtime};

    type Form = (TextEdit, TextEdit, usize);
    let (w, h) = crate::DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(
        (TextEdit::new("other"), TextEdit::new("🦀"), 0),
        |s: &Form, _| {
            let k = crate::theme::ColorScheme::default().kit(Metrics::new(1.0));
            col().children([
                TextInput::new("first", &s.0, |s: &mut Form| &mut s.0).build(&k),
                TextInput::new("second", &s.1, |s: &mut Form| &mut s.1)
                    .clear_button("Clear")
                    .on_change(|s, _| s.2 += 1)
                    .build(&k),
            ])
        },
        (w.into(), h.into()),
        Env::default(),
    );
    rt.frame(0.0);
    rt.update(|s, tx| {
        tx.focus("second", false);
        s.1.set_selection(s.1.text.len(), 0);
    });
    rt.frame(0.0);
    rt.paste("one\r\ntwo\n三");
    rt.frame(0.0);
    assert_eq!(rt.state.1.text, "one two 三");
    rt.click("clear");
    rt.frame(0.0);
    assert_eq!(rt.state.1.text, "");
    assert!(rt.state.1.focused);
    assert_eq!(rt.state.2, 2);
    rt.state.1.undo();
    assert_eq!(rt.state.1.text, "one two 三");
    rt.state.1.undo();
    assert_eq!(rt.state.1.selected(), "🦀");
    assert_eq!(rt.state.0.text, "other");
}
