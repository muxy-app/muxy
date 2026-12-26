use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
pub const DURATION: Duration = Duration::from_millis(120);
pub const MAX_LAG: f32 = 4.0;

#[derive(Debug, Default, Clone)]
pub struct SlideClock(Rc<RefCell<Clock>>);
#[derive(Debug, Default)]
struct Clock {
    from: f32,
    started: Option<Instant>,
    sampled: f32,
}
impl SlideClock {
    pub fn clear(&self) {
        self.0.replace(Clock::default());
    }
    pub fn advance(&self, rows: u16, now: Instant) -> bool {
        let remaining = self.rows(now);
        let mut clock = self.0.borrow_mut();
        clock.from = (remaining + f32::from(rows)).min(MAX_LAG);
        clock.started = Some(now);
        remaining > 0.0
    }
    pub fn rows(&self, now: Instant) -> f32 {
        let Some(started) = self.0.borrow().started else {
            return 0.0;
        };
        let progress = (now.saturating_duration_since(started).as_secs_f32()
            / DURATION.as_secs_f32())
        .min(1.0);
        if progress >= 1.0 {
            return 0.0;
        }
        self.0.borrow().from * (1.0 - ease_out(progress))
    }

    pub fn sample(&self, now: Option<Instant>) -> f32 {
        let value = now.map_or(0.0, |now| self.rows(now));
        self.0.borrow_mut().sampled = value;
        value
    }
    pub fn sampled(&self) -> f32 {
        self.0.borrow().sampled
    }
}
fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress).powi(3)
}
