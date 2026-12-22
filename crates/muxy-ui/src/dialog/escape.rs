use std::ptr::NonNull;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSModalResponse, NSWindow};

const ESCAPE: u16 = 53;

#[derive(Debug)]
pub(super) struct Dismissal {
    monitor: Retained<AnyObject>,
}

impl Dismissal {
    pub(super) fn install(
        sheet: Retained<NSWindow>,
        parent: Retained<NSWindow>,
        response: NSModalResponse,
        main_thread: MainThreadMarker,
    ) -> Option<Self> {
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
            let key = unsafe { event.as_ref() };
            let modified = key.modifierFlags().intersects(
                NSEventModifierFlags::Command
                    | NSEventModifierFlags::Control
                    | NSEventModifierFlags::Option
                    | NSEventModifierFlags::Shift,
            );
            if key.keyCode() == ESCAPE
                && !modified
                && key.window(main_thread).as_deref() == Some(&*sheet)
            {
                parent.endSheet_returnCode(&sheet, response);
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

impl Drop for Dismissal {
    fn drop(&mut self) {
        unsafe { NSEvent::removeMonitor(&self.monitor) };
    }
}
