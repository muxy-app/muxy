use std::ptr::NonNull;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSButton, NSEvent, NSEventMask, NSEventModifierFlags, NSModalResponse, NSResponder, NSWindow,
};

const RETURN: u16 = 36;
const TAB: u16 = 48;
const ESCAPE: u16 = 53;
const KEYPAD_ENTER: u16 = 76;

#[derive(Debug)]
pub(super) struct Monitor {
    monitor: Retained<AnyObject>,
}

impl Monitor {
    pub(super) fn dismiss_on_escape(
        sheet: Retained<NSWindow>,
        parent: Retained<NSWindow>,
        response: NSModalResponse,
        main_thread: MainThreadMarker,
    ) -> Option<Self> {
        Self::install(sheet, main_thread, move |sheet, key, shift| {
            let dismissed = key == ESCAPE && !shift;
            if dismissed {
                parent.endSheet_returnCode(sheet, response);
            }
            dismissed
        })
    }

    pub(super) fn move_focus(
        sheet: Retained<NSWindow>,
        controls: Vec<Retained<NSButton>>,
        answers: usize,
        default: Option<usize>,
        main_thread: MainThreadMarker,
    ) -> Option<Self> {
        Self::install(sheet, main_thread, move |sheet, key, shift| {
            let responder = sheet.firstResponder();
            let focused = controls.iter().position(|control| {
                let control: &NSResponder = control;
                responder.as_deref() == Some(control)
            });
            match pressed(key, shift, focused, controls.len(), answers, default) {
                Some(Press::Focus(index)) => {
                    sheet.makeFirstResponder(Some(&controls[index]));
                    true
                }
                Some(Press::Answer(index)) => {
                    unsafe { controls[index].performClick(None) };
                    true
                }
                None => false,
            }
        })
    }

    fn install(
        sheet: Retained<NSWindow>,
        main_thread: MainThreadMarker,
        handle: impl Fn(&NSWindow, u16, bool) -> bool + 'static,
    ) -> Option<Self> {
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
            let key = unsafe { event.as_ref() };
            let modifiers = key.modifierFlags();
            let modified = modifiers.intersects(
                NSEventModifierFlags::Command
                    | NSEventModifierFlags::Control
                    | NSEventModifierFlags::Option,
            );
            if !modified
                && key.window(main_thread).as_deref() == Some(&*sheet)
                && handle(
                    &sheet,
                    key.keyCode(),
                    modifiers.contains(NSEventModifierFlags::Shift),
                )
            {
                return std::ptr::null_mut();
            }
            event.as_ptr()
        });
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
        }?;
        Some(Self { monitor })
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe { NSEvent::removeMonitor(&self.monitor) };
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Press {
    Focus(usize),
    Answer(usize),
}

fn pressed(
    key: u16,
    shift: bool,
    focused: Option<usize>,
    controls: usize,
    answers: usize,
    default: Option<usize>,
) -> Option<Press> {
    match key {
        TAB => Some(Press::Focus(match (focused, shift) {
            (None, false) => 0,
            (None, true) => controls - 1,
            (Some(index), false) => (index + 1) % controls,
            (Some(index), true) => (index + controls - 1) % controls,
        })),
        RETURN | KEYPAD_ENTER if !shift => focused
            .filter(|index| *index < answers)
            .or(default)
            .map(Press::Answer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_answers_with_the_focused_button_before_the_default() {
        let press =
            |key, shift, focused, default| pressed(key, shift, Some(focused), 3, 2, default);
        assert_eq!(press(TAB, false, 0, Some(0)), Some(Press::Focus(1)));
        assert_eq!(press(TAB, false, 1, Some(0)), Some(Press::Focus(2)));
        assert_eq!(press(TAB, false, 2, Some(0)), Some(Press::Focus(0)));
        assert_eq!(press(TAB, true, 0, Some(0)), Some(Press::Focus(2)));
        for key in [RETURN, KEYPAD_ENTER] {
            assert_eq!(press(key, false, 1, Some(0)), Some(Press::Answer(1)));
            assert_eq!(press(key, false, 2, Some(0)), Some(Press::Answer(0)));
            assert_eq!(press(key, false, 2, None), None);
        }
    }
}
