use std::time::Duration;

pub struct VisibilityMotion {
    clock: gpui::BackgroundExecutor,
    started: std::time::Instant,
    duration: Duration,
    from: f32,
    target: f32,
}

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
        }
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
        self.from + (self.target - self.from) * ease_in_out(progress)
    }

    pub fn sample(&self, window: &gpui::Window) -> f32 {
        if self.clock.now().duration_since(self.started) < self.duration {
            window.request_animation_frame();
        }
        self.value()
    }
}

fn ease_in_out(progress: f32) -> f32 {
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..16 {
        let time = f32::midpoint(low, high);
        let inverse = 1.0 - time;
        let x = 3.0 * inverse * inverse * time * 0.42
            + 3.0 * inverse * time * time * 0.58
            + time * time * time;
        if x < progress {
            low = time;
        } else {
            high = time;
        }
    }
    let time = f32::midpoint(low, high);
    3.0 * (1.0 - time) * time * time + time * time * time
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
