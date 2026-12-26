use std::time::Duration;

pub struct VisibilityMotion {
    clock: gpui::BackgroundExecutor,
    started: std::time::Instant,
    duration: Duration,
    from: f32,
    target: f32,
    curve: [f32; 4],
}

const EASE_IN_OUT: [f32; 4] = [0.42, 0.0, 0.58, 1.0];
const EMPHASIZED: [f32; 4] = [0.2, 0.0, 0.0, 1.0];

impl std::fmt::Debug for VisibilityMotion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VisibilityMotion")
            .field("duration", &self.duration)
            .field("from", &self.from)
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

impl VisibilityMotion {
    pub fn showing(duration: Duration, clock: gpui::BackgroundExecutor) -> Self {
        Self {
            started: clock.now(),
            clock,
            duration,
            from: 0.0,
            target: 1.0,
            curve: EASE_IN_OUT,
        }
    }

    #[must_use]
    pub fn emphasized(mut self) -> Self {
        self.curve = EMPHASIZED;
        self
    }

    pub fn hide(&mut self) {
        self.from = self.value();
        self.target = 0.0;
        self.started = self.clock.now();
    }

    pub fn show(&mut self) {
        self.from = self.value();
        self.target = 1.0;
        self.started = self.clock.now();
    }

    fn value(&self) -> f32 {
        let progress = (self.clock.now().duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .min(1.0);
        self.from + (self.target - self.from) * eased(self.curve, progress)
    }

    pub fn sample(&self, window: &gpui::Window) -> f32 {
        if self.clock.now().duration_since(self.started) < self.duration {
            window.request_animation_frame();
        }
        self.value()
    }
}

fn eased([x1, y1, x2, y2]: [f32; 4], progress: f32) -> f32 {
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..16 {
        let time = f32::midpoint(low, high);
        if bezier(x1, x2, time) < progress {
            low = time;
        } else {
            high = time;
        }
    }
    bezier(y1, y2, f32::midpoint(low, high))
}

fn bezier(first: f32, second: f32, time: f32) -> f32 {
    let inverse = 1.0 - time;
    3.0 * inverse * inverse * time * first
        + 3.0 * inverse * time * time * second
        + time * time * time
}

#[derive(Clone, Copy, Debug)]
pub enum Easing {
    Linear,
    EaseOutQuint,
}

pub trait Animate: gpui::IntoElement + Sized + 'static {
    fn animate(
        self,
        id: impl Into<gpui::ElementId>,
        duration: Duration,
        easing: Easing,
        frame: impl Fn(Self, f32) -> Self + 'static,
    ) -> gpui::AnyElement {
        use gpui::{AnimationExt as _, IntoElement as _};
        let animation = gpui::Animation::new(duration);
        let animation = match easing {
            Easing::Linear => animation,
            Easing::EaseOutQuint => animation.with_easing(gpui::ease_out_quint()),
        };
        self.with_animation(id, animation, frame).into_any_element()
    }
}

impl<T: gpui::IntoElement + 'static> Animate for T {}
