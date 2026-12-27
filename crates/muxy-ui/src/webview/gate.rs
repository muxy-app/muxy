use std::cell::{Cell, RefCell};
use std::time::Instant;

use gpui::{Bounds, MouseButton, Pixels, Point};

use super::Pointer;

#[derive(Debug, Default)]
pub(super) struct Gate {
    passthrough: Cell<bool>,
    regions: RefCell<Option<Vec<Bounds<Pixels>>>>,
    held: Cell<u8>,
    last_click: Cell<Option<Instant>>,
}

impl Gate {
    pub(super) fn set_passthrough(&self, enabled: bool) {
        self.passthrough.set(enabled);
    }

    #[cfg(target_os = "linux")]
    pub(super) fn passthrough(&self) -> bool {
        self.passthrough.get()
    }

    pub(super) fn set_regions(&self, regions: Option<&[Bounds<Pixels>]>) {
        let regions = regions.map(<[_]>::to_vec);
        if *self.regions.borrow() != regions {
            *self.regions.borrow_mut() = regions;
        }
    }

    pub(super) fn take_click(&self) -> bool {
        super::rules::take_click(&self.last_click)
    }

    pub(super) fn admit(&self, event: Pointer) -> Option<Pointer> {
        if self.passthrough.get() {
            return None;
        }
        let regions = self.regions.borrow();
        let inside = |position: Point<Pixels>| {
            regions
                .as_ref()
                .is_none_or(|regions| regions.iter().any(|region| region.contains(&position)))
        };
        let held = self.held.get();
        match event {
            Pointer::Pressed {
                position, button, ..
            } => {
                if !inside(position) {
                    return None;
                }
                self.held.set(held | button_bit(button));
                self.last_click.set(Some(Instant::now()));
                Some(event)
            }
            Pointer::Released { button, .. } => {
                let bit = button_bit(button);
                self.held.set(held & !bit);
                (held & bit != 0 || regions.is_none()).then_some(event)
            }
            Pointer::Moved { position, .. } => {
                if held != 0 || inside(position) {
                    Some(event)
                } else {
                    Some(Pointer::Left)
                }
            }
            Pointer::Scrolled { position, .. } => inside(position).then_some(event),
            Pointer::Left => Some(event),
        }
    }
}

fn button_bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
        MouseButton::Navigate(_) => 8,
    }
}
