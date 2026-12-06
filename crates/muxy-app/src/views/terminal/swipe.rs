use std::time::{Duration, Instant};

use gpui::TouchPhase;

const DISTANCE: f32 = 90.0;
const DOMINANCE: f32 = 2.0;
const PAUSE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Swipe {
    Previous,
    Next,
}

#[derive(Debug, Default)]
pub(crate) struct SwipeTracker {
    horizontal: f32,
    vertical: f32,
    fired: bool,
    last: Option<Instant>,
}

impl gpui::Global for SwipeTracker {}

impl SwipeTracker {
    /// True once the current gesture has switched a tab: its remaining events
    /// belong to the swipe and must not scroll.
    pub(crate) fn fired(&self) -> bool {
        self.fired
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn feed(
        &mut self,
        dx: f32,
        dy: f32,
        phase: TouchPhase,
        now: Instant,
    ) -> Option<Swipe> {
        let paused = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) > PAUSE);
        if matches!(phase, TouchPhase::Started) || paused {
            self.reset();
        }
        self.last = Some(now);
        if self.fired {
            return None;
        }
        self.horizontal += dx;
        self.vertical += dy.abs();
        if self.horizontal.abs() < DISTANCE || self.horizontal.abs() < self.vertical * DOMINANCE {
            return None;
        }
        self.fired = true;
        Some(if self.horizontal > 0.0 {
            Swipe::Previous
        } else {
            Swipe::Next
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        tracker: &mut SwipeTracker,
        start: Instant,
        steps: &[(f32, f32, TouchPhase, u64)],
    ) -> Vec<Swipe> {
        steps
            .iter()
            .filter_map(|&(dx, dy, phase, at)| {
                tracker.feed(dx, dy, phase, start + Duration::from_millis(at))
            })
            .collect()
    }

    #[test]
    fn one_gesture_moves_one_tab_even_through_momentum() {
        let mut tracker = SwipeTracker::default();
        let start = Instant::now();
        let mut steps = vec![(0.0, 0.0, TouchPhase::Started, 0)];
        steps.extend((1..60).map(|i| (12.0, 0.0, TouchPhase::Moved, i * 16)));
        assert_eq!(run(&mut tracker, start, &steps), [Swipe::Previous]);
    }

    #[test]
    fn a_new_gesture_after_a_pause_moves_again() {
        let mut tracker = SwipeTracker::default();
        let start = Instant::now();
        let steps = [
            (-100.0, 0.0, TouchPhase::Moved, 0),
            (-100.0, 0.0, TouchPhase::Moved, 16),
            (-100.0, 0.0, TouchPhase::Moved, 600),
        ];
        assert_eq!(run(&mut tracker, start, &steps), [Swipe::Next, Swipe::Next]);
    }

    #[test]
    fn started_phase_begins_a_new_gesture_without_a_pause() {
        let mut tracker = SwipeTracker::default();
        let start = Instant::now();
        let steps = [
            (100.0, 0.0, TouchPhase::Moved, 0),
            (100.0, 0.0, TouchPhase::Moved, 16),
            (100.0, 0.0, TouchPhase::Started, 32),
        ];
        assert_eq!(
            run(&mut tracker, start, &steps),
            [Swipe::Previous, Swipe::Previous]
        );
    }

    #[test]
    fn vertical_and_diagonal_scrolling_never_switches() {
        let mut tracker = SwipeTracker::default();
        let start = Instant::now();
        let vertical: Vec<_> = (0..100)
            .map(|i| (3.0, 20.0, TouchPhase::Moved, i * 16))
            .collect();
        assert!(run(&mut tracker, start, &vertical).is_empty());
        tracker.reset();
        let diagonal: Vec<_> = (0..20)
            .map(|i| (10.0, 8.0, TouchPhase::Moved, i * 16))
            .collect();
        assert!(run(&mut tracker, start, &diagonal).is_empty());
    }

    #[test]
    fn a_short_flick_does_not_switch() {
        let mut tracker = SwipeTracker::default();
        let start = Instant::now();
        let steps = [
            (30.0, 0.0, TouchPhase::Started, 0),
            (30.0, 0.0, TouchPhase::Moved, 16),
            (10.0, 0.0, TouchPhase::Ended, 32),
        ];
        assert!(run(&mut tracker, start, &steps).is_empty());
    }
}
