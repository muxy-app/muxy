use gpui::{
    Action, App, FontWeight, IntoElement, KeyBinding, Keystroke, Modifiers, OperatingSystem,
    Pixels, SharedString,
};

use crate::{
    Align, Justify, Paint, Radius, Stack, Style, TextStyle, components, form, menu, picker,
    text_input,
};

#[derive(Debug)]
#[must_use]
pub struct KeyHint(Stack);

impl KeyHint {
    pub fn new(style: &Style, label: impl Into<SharedString>, size: Pixels) -> Self {
        let label = label.into();
        let cap = size.min(style.metrics.control_small());
        let scale = match label.chars().count() {
            0 | 1 => 0.8,
            2 => 0.6,
            _ => 0.45,
        };
        let font = (cap * scale).min(style.metrics.font_body());
        let key = Stack::new(style)
            .align(Align::Center)
            .justify(Justify::Center)
            .fixed()
            .size(cap)
            .radius(Radius::SM)
            .background(Paint::Fg)
            .text_paint(Paint::Bg)
            .no_wrap()
            .text_style(
                TextStyle::default()
                    .size(font.into())
                    .line_height(cap.into())
                    .weight(FontWeight::SEMIBOLD),
            )
            .child(label);
        Self(
            Stack::new(style)
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(size)
                .child(key),
        )
    }
}

impl IntoElement for KeyHint {
    type Element = Stack;

    fn into_element(self) -> Self::Element {
        self.0
    }
}

#[derive(Debug)]
pub struct Binding {
    pub key: String,
    pub action: Box<dyn Action>,
    pub context: Option<&'static str>,
}

impl Binding {
    pub fn new(key: impl Into<String>, action: &dyn Action, context: Option<&'static str>) -> Self {
        Self {
            key: key.into(),
            action: action.boxed_clone(),
            context,
        }
    }

    fn load(self, cx: &App) -> Option<KeyBinding> {
        use std::io::Write;

        let Self {
            key,
            action,
            context,
        } = self;
        let binding = context
            .map(gpui::KeyBindingContextPredicate::parse)
            .transpose()
            .and_then(|predicate| {
                KeyBinding::load(&key, action, predicate.map(Into::into), false, None, cx)
                    .map_err(Into::into)
            });
        match binding {
            Ok(binding) => Some(binding),
            Err(error) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "{}: could not bind {key:?} in {context:?}: {error}",
                    crate::identity::current().log_prefix
                );
                None
            }
        }
    }
}

pub fn register(bindings: impl IntoIterator<Item = Binding>, cx: &mut App) {
    let bindings: Vec<_> = bindings
        .into_iter()
        .filter_map(|binding| binding.load(cx))
        .collect();
    cx.bind_keys(bindings);
}

pub fn defaults() -> impl Iterator<Item = Binding> {
    DEFAULTS.iter().flat_map(|&(key, action, contexts)| {
        contexts
            .iter()
            .map(move |&context| Binding::new(key, action, Some(context)))
    })
}

const fn platform(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

const INPUTS: &[&str] = &[
    text_input::DEFAULT_CONTEXT,
    text_input::BARE_CONTEXT,
    text_input::MULTILINE_CONTEXT,
];
const MULTILINE: &[&str] = &[text_input::MULTILINE_CONTEXT];
const PICKER: &[&str] = &[picker::KEY_CONTEXT];
const MENU: &[&str] = &[menu::KEY_CONTEXT];

const DEFAULTS: &[(&str, &dyn Action, &[&str])] = &[
    ("backspace", &text_input::Backspace, INPUTS),
    ("delete", &text_input::Delete, INPUTS),
    ("left", &text_input::Left, INPUTS),
    ("right", &text_input::Right, INPUTS),
    (
        platform("alt-left", "ctrl-left"),
        &text_input::WordLeft,
        INPUTS,
    ),
    (
        platform("alt-right", "ctrl-right"),
        &text_input::WordRight,
        INPUTS,
    ),
    (platform("cmd-left", "home"), &text_input::Home, INPUTS),
    (platform("cmd-right", "end"), &text_input::End, INPUTS),
    ("shift-left", &text_input::SelectLeft, INPUTS),
    ("shift-right", &text_input::SelectRight, INPUTS),
    (
        platform("shift-alt-left", "shift-ctrl-left"),
        &text_input::SelectWordLeft,
        INPUTS,
    ),
    (
        platform("shift-alt-right", "shift-ctrl-right"),
        &text_input::SelectWordRight,
        INPUTS,
    ),
    (
        platform("shift-cmd-left", "shift-home"),
        &text_input::SelectHome,
        INPUTS,
    ),
    (
        platform("shift-cmd-right", "shift-end"),
        &text_input::SelectEnd,
        INPUTS,
    ),
    (platform("cmd-a", "ctrl-a"), &text_input::SelectAll, INPUTS),
    (platform("cmd-c", "ctrl-c"), &text_input::Copy, INPUTS),
    (platform("cmd-x", "ctrl-x"), &text_input::Cut, INPUTS),
    (platform("cmd-v", "ctrl-v"), &text_input::Paste, INPUTS),
    (platform("cmd-z", "ctrl-z"), &text_input::Undo, INPUTS),
    (
        platform("shift-cmd-z", "shift-ctrl-z"),
        &text_input::Redo,
        INPUTS,
    ),
    (
        platform("home", "ctrl-home"),
        &text_input::DocumentStart,
        INPUTS,
    ),
    (
        platform("cmd-up", "ctrl-up"),
        &text_input::DocumentStart,
        MULTILINE,
    ),
    (
        platform("end", "ctrl-end"),
        &text_input::DocumentEnd,
        INPUTS,
    ),
    (
        platform("cmd-down", "ctrl-down"),
        &text_input::DocumentEnd,
        MULTILINE,
    ),
    (
        platform("ctrl-cmd-space", "ctrl-space"),
        &text_input::ShowCharacterPalette,
        INPUTS,
    ),
    ("enter", &text_input::InsertNewline, MULTILINE),
    ("up", &text_input::Up, MULTILINE),
    ("down", &text_input::Down, MULTILINE),
    ("shift-up", &text_input::SelectUp, MULTILINE),
    ("shift-down", &text_input::SelectDown, MULTILINE),
    (
        platform("alt-backspace", "ctrl-backspace"),
        &text_input::DeleteWord,
        &[text_input::MULTILINE_CONTEXT, text_input::DEFAULT_CONTEXT],
    ),
    ("pageup", &text_input::PageUp, MULTILINE),
    ("pagedown", &text_input::PageDown, MULTILINE),
    ("shift-pageup", &text_input::SelectPageUp, MULTILINE),
    ("shift-pagedown", &text_input::SelectPageDown, MULTILINE),
    (
        platform("shift-cmd-up", "ctrl-shift-home"),
        &text_input::SelectDocumentStart,
        MULTILINE,
    ),
    (
        platform("shift-cmd-down", "ctrl-shift-end"),
        &text_input::SelectDocumentEnd,
        MULTILINE,
    ),
    ("enter", &text_input::Submit, &[text_input::DEFAULT_CONTEXT]),
    (
        "escape",
        &text_input::Cancel,
        &[text_input::DEFAULT_CONTEXT],
    ),
    ("down", &picker::SelectNext, PICKER),
    ("up", &picker::SelectPrevious, PICKER),
    ("enter", &picker::Confirm, PICKER),
    ("alt-enter", &picker::SecondaryConfirm, PICKER),
    (
        platform("cmd-enter", "ctrl-shift-enter"),
        &picker::SecondaryConfirm,
        PICKER,
    ),
    ("tab", &picker::TabPressed, PICKER),
    ("shift-tab", &picker::ShiftTabPressed, PICKER),
    ("alt-backspace", &picker::NavigateBack, PICKER),
    ("alt-left", &picker::NavigateBack, PICKER),
    ("escape", &picker::Dismiss, PICKER),
    ("ctrl-tab", &picker::NextTab, PICKER),
    ("ctrl-shift-tab", &picker::PreviousTab, PICKER),
    (
        "enter",
        &components::ActivateButton,
        &[components::BUTTON_CONTEXT],
    ),
    (
        "space",
        &components::ActivateButton,
        &[components::BUTTON_CONTEXT],
    ),
    ("tab", &form::NextControl, &[form::KEY_CONTEXT]),
    ("shift-tab", &form::PreviousControl, &[form::KEY_CONTEXT]),
    ("escape", &menu::DismissMenu, MENU),
    ("up", &menu::HighlightPrevious, MENU),
    ("down", &menu::HighlightNext, MENU),
    ("home", &menu::HighlightFirst, MENU),
    ("end", &menu::HighlightLast, MENU),
    ("enter", &menu::ConfirmHighlighted, MENU),
    ("right", &menu::OpenSubmenu, MENU),
    ("left", &menu::CloseSubmenu, MENU),
];

pub fn with_key(name: &str, key: &str) -> SharedString {
    format!("{name} ({key})").into()
}

pub fn label(modifiers: &Modifiers, key: &str, os: OperatingSystem) -> String {
    if cfg!(target_os = "macos") {
        return caps(modifiers, key).concat();
    }
    let function = if modifiers.function { "fn-" } else { "" };
    let key = Keystroke {
        modifiers: *modifiers,
        key: key.into(),
        key_char: None,
    };
    format!("{function}{}", key.display(os))
}

pub fn caps(modifiers: &Modifiers, key: &str) -> Vec<String> {
    let names = if cfg!(target_os = "macos") {
        ["fn", "⌃", "⌥", "⇧", "⌘"]
    } else {
        ["Fn", "Ctrl", "Alt", "Shift", "Super"]
    };
    let held = [
        modifiers.function,
        modifiers.control,
        modifiers.alt,
        modifiers.shift,
        modifiers.platform,
    ];
    names
        .into_iter()
        .zip(held)
        .filter(|(_, held)| *held)
        .map(|(name, _)| name.to_owned())
        .chain([key_glyph(key)])
        .collect()
}

pub fn key_glyph(key: &str) -> String {
    match key {
        "enter" => "↩".into(),
        "escape" => "⎋".into(),
        "tab" => "⇥".into(),
        "space" => "␣".into(),
        "backspace" => "⌫".into(),
        "delete" => "⌦".into(),
        "insert" => "Ins".into(),
        "home" => "↖".into(),
        "end" => "↘".into(),
        "pageup" => "⇞".into(),
        "pagedown" => "⇟".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        key => {
            let upper = key.to_uppercase();
            if upper.chars().count() == key.chars().count() {
                upper
            } else {
                key.into()
            }
        }
    }
}

pub fn key_for(action: &dyn Action, cx: &App) -> Option<SharedString> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let binding = keymap.bindings_for_action(action).next()?;
    let keys: Vec<_> = binding
        .keystrokes()
        .iter()
        .map(|key| label(key.modifiers(), key.key(), cx.platform_info().os))
        .collect();
    Some(keys.join(" ").into())
}

pub fn tooltip_text(name: impl Into<SharedString>, action: &dyn Action, cx: &App) -> SharedString {
    let name = name.into();
    match key_for(action, cx) {
        Some(key) => with_key(&name, &key),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_whose_capital_is_two_letters_keeps_its_own_name() {
        assert_eq!(super::key_glyph("ß"), "ß");
        assert_eq!(super::key_glyph("ö"), "Ö");
    }
}
