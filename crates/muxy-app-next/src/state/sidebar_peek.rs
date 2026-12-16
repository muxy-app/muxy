use std::time::Duration;

use super::{Effect, Effects, S, TimerKey, Win};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Peek {
    #[default]
    Hidden,
    Arming,
    Shown,
    Leaving,
    Pinned,
    Closing,
}

impl Peek {
    pub(crate) fn open(self) -> bool {
        matches!(self, Self::Shown | Self::Leaving | Self::Pinned)
    }
}

impl S {
    pub(super) fn set_peek(&mut self, phase: Peek, out: &mut Effects) {
        let delay = match phase {
            Peek::Arming => Some(Duration::from_millis(100)),
            Peek::Leaving | Peek::Closing => Some(Duration::from_millis(300)),
            _ => None,
        };
        self.sidebar.peek = phase;
        out.push(Effect::Timer(TimerKey::Peek, delay));
        out.push(Effect::RedrawShared);
    }

    pub(super) fn peek_hover(&mut self, edge: bool, inside: bool, out: &mut Effects) {
        use Peek::{Arming, Closing, Hidden, Leaving, Pinned, Shown};
        let Some(ui) = self.windows.get(&Win::Main) else {
            return;
        };
        let next = match (self.sidebar.peek, edge, inside) {
            (Hidden, true, true) if ui.active && !ui.modal() => Arming,
            (Arming, true, false) => Hidden,
            (Shown, false, false) => Leaving,
            (Leaving | Pinned | Closing, false, true) => Shown,
            _ => return,
        };
        self.set_peek(next, out);
    }

    pub(super) fn peek_elapsed(&mut self, out: &mut Effects) {
        let Some(ui) = self.windows.get(&Win::Main) else {
            return;
        };
        let held = ui.modal()
            || ui.popup.is_some()
            || ui.tab_menu.is_open()
            || self.gesture.is_some()
            || self.sidebar.menu.is_open()
            || self.sidebar.filter
            || self.sidebar.dragging;
        let next = match self.sidebar.peek {
            Peek::Arming if !held && ui.active && self.settings.appearance.sidebar_auto_hide => {
                Peek::Shown
            }
            Peek::Leaving if held => Peek::Leaving,
            Peek::Leaving => Peek::Closing,
            _ => Peek::Hidden,
        };
        self.set_peek(next, out);
    }
}
