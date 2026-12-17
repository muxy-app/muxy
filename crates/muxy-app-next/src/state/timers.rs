use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::{Tx, WakeKey};

const WAKE: WakeKey = WakeKey::new(1);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum TimerKey {
    #[cfg(unix)]
    Quick,
    #[cfg(target_os = "macos")]
    Frame(super::Win),
    Draft,
    Delivery,
    Market,
    Modal(super::Win),
    Folders(super::Win),
    FolderLoading(super::Win),
    Consent(u64),
    PageClose(u64),
    Identity,
    AppUpdates,
    ServerUpdates,
    ClientLink,
    Pairing,
    Hints,
    OfferTip,
    HideTip,
    Notice,
    Peek,
    AgentSwitch,
    AgentClock,
    Icons(muxy_app_core::ServerId),
    Cursor,
    Images(muxy_app_core::PaneId),
    Slide(muxy_app_core::PaneId),
    Find(muxy_app_core::PaneId),
    Glide(muxy_app_core::PaneId),
    Thumb(muxy_app_core::PaneId),
    Selection(muxy_app_core::PaneId),
    Settle(muxy_app_core::PaneId),
    Bell(muxy_app_core::PaneId),
    Save,
    Diagnostics,
    Retry(muxy_app_core::ServerId),
}

pub(crate) enum Clock {
    Running(Instant),
    Manual(Duration),
}

impl Clock {
    pub(crate) fn now(&self) -> Duration {
        match self {
            Self::Running(origin) => origin.elapsed(),
            Self::Manual(now) => *now,
        }
    }

    pub(crate) fn advance(&mut self, by: Duration) {
        if let Self::Manual(now) = self {
            *now += by;
        }
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Deadline {
    due: Duration,
    ticket: u64,
}

#[derive(Default)]
pub(crate) struct Timers {
    next: u64,
    pending: HashMap<TimerKey, Deadline>,
}

impl Timers {
    pub(crate) fn set(&mut self, key: TimerKey, due: Option<Duration>) {
        if let Some(due) = due {
            self.next += 1;
            let ticket = self.next;
            self.pending.insert(key, Deadline { due, ticket });
        } else {
            self.pending.remove(&key);
        }
    }

    pub(crate) fn due(&self, now: Duration) -> Vec<(TimerKey, Deadline)> {
        let mut due: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, deadline)| deadline.due <= now)
            .map(|(&key, &deadline)| (key, deadline))
            .collect();
        due.sort_unstable_by_key(|&(_, deadline)| deadline);
        due
    }

    pub(crate) fn take(&mut self, key: TimerKey, deadline: Deadline) -> bool {
        if self.pending.get(&key) != Some(&deadline) {
            return false;
        }
        self.pending.remove(&key);
        true
    }

    pub(crate) fn arm(&self, now: Duration, tx: &mut Tx) {
        if let Some(deadline) = self.pending.values().min() {
            tx.wake_after_key(WAKE, deadline.due.saturating_sub(now));
        } else {
            tx.cancel_wake(WAKE);
        }
    }
}
