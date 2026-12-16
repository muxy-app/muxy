use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSControlStateValueOn, NSFont,
    NSModalResponse, NSModalResponseAbort, NSScrollView, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use rune::{WindowHandle, raw_window_handle::RawWindowHandle};

use super::{ButtonKind, Dialog, DialogAnswer, DialogStyle, Metrics};

struct Active {
    alert: Retained<NSAlert>,
    parent: Retained<NSWindow>,
}

pub(super) struct Sheet(Rc<RefCell<Option<Active>>>);

impl Sheet {
    pub(super) fn active(&self) -> bool {
        self.0.borrow().is_some()
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        let active = self.0.take();
        if let Some(sheet) = active {
            sheet
                .parent
                .endSheet_returnCode(&sheet.alert.window(), NSModalResponseAbort);
        }
    }
}

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::ZERO, NSSize::new(width, height))
}

fn content(
    alert: &NSAlert,
    parent: &NSWindow,
    dialog: &Dialog,
    mt: MainThreadMarker,
) -> Option<Retained<NSTextField>> {
    let m = Metrics::new(1.0);
    let width = f64::from(m.alert_accessory_width());
    let limit = f64::from(m.alert_height());
    let limit = parent
        .screen()
        .map_or(limit, |s| limit.min(s.visibleFrame().size.height / 3.0));
    let input = dialog.input.as_ref().map(|(value, placeholder)| {
        let field = NSTextField::textFieldWithString(&NSString::from_str(value), mt);
        field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
        field.setFrame(rect(width, m.control_compact().into()));
        field
    });
    let message = NSString::from_str(&dialog.message);
    let text = NSTextField::wrappingLabelWithString(&message, mt);
    text.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    let height = |w| {
        text.cell().map_or(limit, |cell| {
            cell.cellSizeForBounds(rect(w, f64::MAX)).height.ceil()
        })
    };
    if height(m.alert_inline_width().into()) <= limit {
        alert.setInformativeText(&message);
        if let Some(field) = &input {
            alert.setAccessoryView(Some(field));
        }
    } else {
        let below = input.as_ref().map_or(0.0, |field| {
            field.frame().size.height + f64::from(m.space_8())
        });
        let h = height(width).min(limit);
        let container = NSView::initWithFrame(NSView::alloc(mt), rect(width, h + below));
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mt), rect(width, h));
        scroll.setFrameOrigin(NSPoint::new(0.0, below));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        let w = scroll.contentSize().width;
        text.setFrame(rect(w, height(w)));
        text.setSelectable(true);
        scroll.setDocumentView(Some(&text));
        container.addSubview(&scroll);
        if let Some(field) = &input {
            container.addSubview(field);
        }
        alert.setAccessoryView(Some(&container));
    }
    if let Some(field) = &input {
        alert.window().setInitialFirstResponder(Some(field));
    }
    input
}

pub(super) fn show(
    window: &WindowHandle,
    dialog: Dialog,
    reply: impl FnOnce(DialogAnswer) + 'static,
) -> Result<Sheet, String> {
    let mt = MainThreadMarker::new().ok_or("Dialogs require the main thread")?;
    let parent = window
        .with_raw_handle(|handle| {
            let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
                return None;
            };
            let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
            view.window()
        })?
        .ok_or("Missing dialog parent")?;
    if parent.attachedSheet().is_some() {
        return Err("The parent window already has a sheet".into());
    }
    let alert = NSAlert::new(mt);
    alert.setMessageText(&NSString::from_str(&dialog.title));
    alert.setAlertStyle(match dialog.style {
        DialogStyle::Informational => NSAlertStyle::Informational,
        DialogStyle::Warning => NSAlertStyle::Warning,
        DialogStyle::Critical => NSAlertStyle::Critical,
    });
    for (index, action) in dialog.buttons.iter().enumerate() {
        let button = alert.addButtonWithTitle(&NSString::from_str(&action.label));
        let key = if index == dialog.default {
            "\r"
        } else if Some(index) == dialog.cancel {
            "\u{1b}"
        } else {
            ""
        };
        button.setKeyEquivalent(&NSString::from_str(key));
        if action.kind == ButtonKind::Danger && index != dialog.default {
            button.setHasDestructiveAction(true);
        }
        button.setEnabled(action.enabled);
    }
    alert.setShowsSuppressionButton(dialog.checkbox.is_some());
    let check = alert.suppressionButton();
    if let (Some(button), Some(label)) = (&check, &dialog.checkbox) {
        button.setTitle(&NSString::from_str(label));
    }
    let input = content(&alert, &parent, &dialog, mt);
    let sheet = Sheet(Rc::new(RefCell::new(Some(Active {
        alert: alert.clone(),
        parent: parent.clone(),
    }))));
    let active = Rc::downgrade(&sheet.0);
    let reply = Cell::new(Some(reply));
    let handler = RcBlock::new(move |response: NSModalResponse| {
        if let Some(state) = active.upgrade() {
            state.take();
        }
        if let Some(reply) = reply.take() {
            let index = response
                .checked_sub(NSAlertFirstButtonReturn)
                .and_then(|i| usize::try_from(i).ok());
            let checked = check
                .as_ref()
                .is_some_and(|b| b.state() == NSControlStateValueOn);
            let value = input.as_ref().map(|field| field.stringValue().to_string());
            reply(dialog.answer(index, checked, value));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&parent, Some(&handler));
    Ok(sheet)
}
