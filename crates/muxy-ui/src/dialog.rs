use std::cell::Cell;
use std::io;
use std::rc::Rc;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertStyle, NSButton,
    NSControlStateValueOn, NSModalResponse, NSWindow,
};
use objc2_foundation::NSString;

use crate::controls::Style;
use crate::tr;

mod ask;
#[allow(
    unsafe_code,
    reason = "Alert keys that AppKit leaves unhandled need a key monitor while the alert is open."
)]
mod keys;
mod message;
#[allow(
    unsafe_code,
    reason = "AppKit text delegates and target/action use Objective-C FFI."
)]
mod prompt;
pub use crate::dialog_types::{
    ADDITIONAL_PROMPT_LIMIT, ConfirmRole, ConfirmationResponse, ConsentResponse, DialogOptions,
    PromptCheckbox, PromptChoices, PromptPicker, PromptResponse,
};
pub use ask::{Parent, Question, ask, choose};
#[cfg(any(test, feature = "test-support"))]
pub use ask::{simulate, ticked_label};
pub use prompt::{PromptConfirmation, confirm_with_prompt};

#[derive(Debug)]
pub struct Confirmation {
    alert: Retained<NSAlert>,
    parent: Retained<NSWindow>,
    completed: Rc<Cell<bool>>,
    dismissal: NSModalResponse,
    _keys: Option<keys::Monitor>,
}

impl Drop for Confirmation {
    fn drop(&mut self) {
        if !self.completed.replace(true) {
            self.parent
                .endSheet_returnCode(&self.alert.window(), self.dismissal);
        }
    }
}

fn consent_choice(response: NSModalResponse, block: bool) -> ConsentResponse {
    let index = response - NSAlertFirstButtonReturn;
    match (index, block) {
        (..0 | 2 | 5.., _) => ConsentResponse::Cancel,
        (_, true) => ConsentResponse::Block,
        (0, false) => ConsentResponse::AllowAndRemember,
        (1, false) => ConsentResponse::Allow,
        (3, false) => ConsentResponse::DenyAndRemember,
        (_, false) => ConsentResponse::Trust,
    }
}

pub fn consent(
    window: &mut gpui::Window,
    _cx: &mut gpui::App,
    title: &str,
    message: &str,
    block_label: &str,
    _style: &Style,
    on_complete: impl FnOnce(ConsentResponse) + 'static,
) -> io::Result<Confirmation> {
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| io::Error::other("native dialogs require the main thread"))?;
    let parent = parent_window(window)?;
    let alert = NSAlert::new(main_thread);
    alert.setMessageText(&NSString::from_str(title));
    message::show(&alert, &parent, message, None, main_thread);
    alert.setAlertStyle(NSAlertStyle::Warning);
    let buttons: Vec<_> = [
        tr!("Allow & Remember"),
        tr!("Allow"),
        tr!("Cancel"),
        tr!("Deny & Remember"),
    ]
    .into_iter()
    .zip(CONSENT_KEYS)
    .map(|(label, key)| {
        let button = alert.addButtonWithTitle(&NSString::from_str(&label));
        button.setKeyEquivalent(&NSString::from_str(key));
        button
    })
    .collect();
    let trust = alert.addButtonWithTitle(&NSString::from_str(&tr!("Always Allow This Extension…")));
    trust.setKeyEquivalent(&NSString::from_str(""));
    trust.setHasDestructiveAction(true);
    alert.setShowsSuppressionButton(true);
    let suppression = alert.suppressionButton();
    if let Some(button) = &suppression {
        button.setTitle(&NSString::from_str(block_label));
    }
    let completed = Rc::new(Cell::new(false));
    let finished = Rc::clone(&completed);
    let callback = Cell::new(Some(on_complete));
    let handler = RcBlock::new(move |response| {
        finished.set(true);
        let block = suppression
            .as_ref()
            .is_some_and(|button| button.state() == NSControlStateValueOn);
        if let Some(callback) = callback.take() {
            callback(consent_choice(response, block));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&parent, Some(&handler));
    focus(&alert, &buttons[2]);
    Ok(Confirmation {
        alert,
        parent,
        completed,
        dismissal: NSAlertFirstButtonReturn + 2,
        _keys: None,
    })
}

const CONSENT_KEYS: [&str; 4] = ["", "", "\u{1b}", ""];

fn confirm_keys(role: ConfirmRole) -> [&'static str; 2] {
    [if role.is_default() { "\r" } else { "" }, "\u{1b}"]
}

fn focus(alert: &NSAlert, button: &NSButton) {
    alert.window().makeFirstResponder(Some(button));
}

fn parent_window(window: &gpui::Window) -> io::Result<Retained<NSWindow>> {
    let parent = crate::appkit::ns_window(window)
        .map_err(|_| io::Error::other("native dialog parent window is closed"))?;
    if parent.attachedSheet().is_some() {
        return Err(io::Error::other("an application dialog is already open"));
    }
    Ok(parent)
}

#[allow(
    clippy::too_many_arguments,
    reason = "Native confirmation fields and GPUI context"
)]
pub fn confirm(
    window: &mut gpui::Window,
    _cx: &mut gpui::App,
    title: &str,
    message: &str,
    confirm_label: &str,
    suppression_label: Option<&str>,
    role: ConfirmRole,
    _style: &Style,
    on_complete: impl FnOnce(ConfirmationResponse) + 'static,
) -> io::Result<Confirmation> {
    let cancel = tr!("Cancel");
    two_button_alert(
        window,
        NSAlertStyle::Warning,
        title,
        message,
        [confirm_label, &cancel],
        suppression_label,
        role,
        move |response, dont_ask_again| on_complete(classify(response, dont_ask_again)),
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Native confirmation fields and GPUI context"
)]
pub fn confirm_with_checkbox(
    window: &mut gpui::Window,
    _cx: &mut gpui::App,
    title: &str,
    message: &str,
    [confirm_label, decline_label]: [&str; 2],
    checkbox_label: &str,
    _style: &Style,
    on_complete: impl FnOnce(Option<bool>) + 'static,
) -> io::Result<Confirmation> {
    two_button_alert(
        window,
        NSAlertStyle::Informational,
        title,
        message,
        [confirm_label, decline_label],
        Some(checkbox_label),
        ConfirmRole::Normal,
        move |response, checked| on_complete(checked_if_confirmed(response, checked)),
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Native alert fields and completion"
)]
fn two_button_alert(
    window: &gpui::Window,
    style: NSAlertStyle,
    title: &str,
    message: &str,
    [confirm_label, decline_label]: [&str; 2],
    checkbox_label: Option<&str>,
    role: ConfirmRole,
    on_complete: impl FnOnce(NSModalResponse, bool) + 'static,
) -> io::Result<Confirmation> {
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| io::Error::other("native dialogs require the main thread"))?;
    let parent = parent_window(window)?;
    let alert = NSAlert::new(main_thread);
    alert.setMessageText(&NSString::from_str(title));
    message::show(&alert, &parent, message, None, main_thread);
    alert.setAlertStyle(style);
    let [confirm_key, decline_key] = confirm_keys(role);
    let confirm = alert.addButtonWithTitle(&NSString::from_str(confirm_label));
    confirm.setKeyEquivalent(&NSString::from_str(confirm_key));
    confirm.setHasDestructiveAction(role.is_destructive());
    let decline = alert.addButtonWithTitle(&NSString::from_str(decline_label));
    decline.setKeyEquivalent(&NSString::from_str(decline_key));
    alert.setShowsSuppressionButton(checkbox_label.is_some());
    let checkbox = alert.suppressionButton();
    if let (Some(button), Some(label)) = (&checkbox, checkbox_label) {
        button.setTitle(&NSString::from_str(label));
    }
    let controls: Vec<_> = [confirm.clone(), decline.clone()]
        .into_iter()
        .chain(checkbox.clone().filter(|_| checkbox_label.is_some()))
        .collect();
    let completed = Rc::new(Cell::new(false));
    let finished = Rc::clone(&completed);
    let callback = Cell::new(Some(on_complete));
    let handler = RcBlock::new(move |response| {
        finished.set(true);
        let checked = checkbox
            .as_ref()
            .is_some_and(|button| button.state() == NSControlStateValueOn);
        if let Some(callback) = callback.take() {
            callback(response, checked);
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&parent, Some(&handler));
    focus(
        &alert,
        if role.is_default() {
            &confirm
        } else {
            &decline
        },
    );
    let keys = keys::Monitor::move_focus(
        alert.window(),
        controls,
        2,
        role.is_default().then_some(0),
        main_thread,
    );
    Ok(Confirmation {
        alert,
        parent,
        completed,
        dismissal: NSAlertSecondButtonReturn,
        _keys: keys,
    })
}

fn classify(response: NSModalResponse, dont_ask_again: bool) -> ConfirmationResponse {
    if response == NSAlertFirstButtonReturn {
        ConfirmationResponse::Confirmed { dont_ask_again }
    } else {
        ConfirmationResponse::Cancelled
    }
}

fn checked_if_confirmed(response: NSModalResponse, checked: bool) -> Option<bool> {
    (response == NSAlertFirstButtonReturn).then_some(checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_buttons_map_to_main_choices_and_block_overrides_allowing_and_trust() {
        let button = |index| NSAlertFirstButtonReturn + index;
        let choices = [
            ConsentResponse::AllowAndRemember,
            ConsentResponse::Allow,
            ConsentResponse::Cancel,
            ConsentResponse::DenyAndRemember,
            ConsentResponse::Trust,
        ];
        for (index, choice) in (0..).zip(choices) {
            assert_eq!(consent_choice(button(index), false), choice);
            let blocked = if choice == ConsentResponse::Cancel {
                ConsentResponse::Cancel
            } else {
                ConsentResponse::Block
            };
            assert_eq!(consent_choice(button(index), true), blocked);
        }
        assert_eq!(consent_choice(0, false), ConsentResponse::Cancel);
        assert_eq!(consent_choice(button(5), false), ConsentResponse::Cancel);
        assert_eq!(consent_choice(button(7), true), ConsentResponse::Cancel);
    }
}

#[derive(Debug)]
pub struct FolderPicker {
    panel: Retained<objc2_app_kit::NSOpenPanel>,
    completed: Rc<Cell<bool>>,
}

impl Drop for FolderPicker {
    #[allow(
        unsafe_code,
        reason = "AppKit target/action cancellation accepts a nil sender."
    )]
    fn drop(&mut self) {
        if !self.completed.replace(true) {
            unsafe {
                self.panel.cancel(None);
            }
        }
    }
}

pub fn choose_folder(
    cx: &mut gpui::App,
    message: &str,
    directory: &std::path::Path,
    on_complete: impl FnOnce(io::Result<Option<std::path::PathBuf>>) + 'static,
) -> io::Result<FolderPicker> {
    choose_folder_with(cx, message, "", directory, on_complete)
}

pub fn choose_folder_with(
    _cx: &mut gpui::App,
    message: &str,
    prompt: &str,
    directory: &std::path::Path,
    on_complete: impl FnOnce(io::Result<Option<std::path::PathBuf>>) + 'static,
) -> io::Result<FolderPicker> {
    open_panel(message, prompt, directory, false, on_complete)
}

pub fn choose_file(
    _cx: &mut gpui::App,
    message: &str,
    directory: &std::path::Path,
    on_complete: impl FnOnce(io::Result<Option<std::path::PathBuf>>) + 'static,
) -> io::Result<FolderPicker> {
    open_panel(message, "", directory, true, on_complete)
}

fn open_panel(
    message: &str,
    prompt: &str,
    directory: &std::path::Path,
    files: bool,
    on_complete: impl FnOnce(io::Result<Option<std::path::PathBuf>>) + 'static,
) -> io::Result<FolderPicker> {
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| io::Error::other("native dialogs require the main thread"))?;
    let panel = objc2_app_kit::NSOpenPanel::openPanel(main_thread);
    panel.setMessage(Some(&NSString::from_str(message)));
    if !prompt.is_empty() {
        panel.setPrompt(Some(&NSString::from_str(prompt)));
    }
    panel.setCanChooseFiles(files);
    panel.setCanChooseDirectories(!files);
    panel.setShowsHiddenFiles(files);
    panel.setAllowsMultipleSelection(false);
    panel.setDirectoryURL(Some(&objc2_foundation::NSURL::fileURLWithPath(
        &NSString::from_str(&directory.to_string_lossy()),
    )));
    let completed = Rc::new(Cell::new(false));
    let finished = Rc::clone(&completed);
    let result_panel = panel.clone();
    let callback = Cell::new(Some(on_complete));
    let handler = RcBlock::new(move |response| {
        finished.set(true);
        let path = (response == objc2_app_kit::NSModalResponseOK)
            .then(|| {
                result_panel
                    .URL()
                    .and_then(|url| url.path())
                    .map(|path| path.to_string().into())
            })
            .flatten();
        if let Some(callback) = callback.take() {
            callback(Ok(path));
        }
    });
    panel.beginWithCompletionHandler(&handler);
    Ok(FolderPicker { panel, completed })
}

pub fn present(
    window: &mut gpui::Window,
    _cx: &mut gpui::App,
    options: DialogOptions,
    _style: &Style,
    on_complete: impl FnOnce(Option<String>) + 'static,
) -> io::Result<Confirmation> {
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| io::Error::other("dialogs require the main thread"))?;
    let parent = crate::appkit::ns_window(window)
        .map_err(|_| io::Error::other("dialog parent is closed"))?;
    if parent.attachedSheet().is_some() {
        return Err(io::Error::other("an application dialog is already open"));
    }
    let alert = NSAlert::new(main_thread);
    alert.setMessageText(&NSString::from_str(&options.title));
    alert.setAlertStyle(match options.style.as_str() {
        "warning" => NSAlertStyle::Warning,
        "critical" => NSAlertStyle::Critical,
        _ => NSAlertStyle::Informational,
    });
    let mut escapes = false;
    for (index, label) in options.buttons.iter().enumerate() {
        let button = alert.addButtonWithTitle(&NSString::from_str(label));
        let key = if options.default_button.as_ref() == Some(label)
            || (options.default_button.is_none() && index == 0)
        {
            "\r"
        } else if options.cancel_button.as_ref() == Some(label) {
            escapes = true;
            "\u{1b}"
        } else {
            ""
        };
        button.setKeyEquivalent(&NSString::from_str(key));
    }
    let input = options.input.map(|(value, placeholder)| {
        let input = objc2_app_kit::NSTextField::textFieldWithString(
            &NSString::from_str(&value),
            main_thread,
        );
        input.setPlaceholderString(Some(&NSString::from_str(&placeholder)));
        input.setFrame(objc2_foundation::NSRect::new(
            objc2_foundation::NSPoint::new(0.0, 0.0),
            objc2_foundation::NSSize::new(320.0, 24.0),
        ));
        input
    });
    message::show(
        &alert,
        &parent,
        &options.message,
        input.as_deref().map(AsRef::<objc2_app_kit::NSView>::as_ref),
        main_thread,
    );
    if let Some(input) = &input {
        alert.window().setInitialFirstResponder(Some(input));
    }
    let completed = Rc::new(Cell::new(false));
    let finished = completed.clone();
    let callback = Cell::new(Some(on_complete));
    let handler = RcBlock::new(move |response| {
        finished.set(true);
        let label = usize::try_from(response - NSAlertFirstButtonReturn)
            .ok()
            .and_then(|index| options.buttons.get(index));
        let value = match (label, &input) {
            (Some(label), Some(input)) if options.cancel_button.as_ref() != Some(label) => {
                Some(input.stringValue().to_string())
            }
            (Some(label), None) => Some(label.clone()),
            _ => None,
        };
        if let Some(callback) = callback.take() {
            callback(value);
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&parent, Some(&handler));
    let keys = if escapes {
        None
    } else {
        keys::Monitor::dismiss_on_escape(
            alert.window(),
            parent.clone(),
            objc2_app_kit::NSModalResponseAbort,
            main_thread,
        )
    };
    Ok(Confirmation {
        alert,
        parent,
        completed,
        dismissal: objc2_app_kit::NSModalResponseAbort,
        _keys: keys,
    })
}
