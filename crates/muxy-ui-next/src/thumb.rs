use rune::{Color, El, el};

use crate::theme::Metrics;

#[derive(Debug)]
pub struct ScrollThumb {
    pub top: f32,
    length: f32,
    track: [f32; 2],
    page: f64,
    maximum: f64,
    metrics: Metrics,
}

impl ScrollThumb {
    #[allow(clippy::cast_possible_truncation)]
    pub fn new(
        metrics: Metrics,
        track: [f32; 2],
        rows: u16,
        maximum: f64,
        offset: f64,
    ) -> Option<Self> {
        let page = f64::from(rows);
        let length = (track[1] * (page / (maximum + page)) as f32)
            .max(metrics.space_24())
            .min(track[1]);
        let travel = track[1] - length;
        if maximum <= 0.0 || track[1] <= 0.0 {
            return None;
        }
        let top = travel * (1.0 - (offset / maximum).clamp(0.0, 1.0)) as f32;
        Some(Self {
            top,
            length,
            track,
            page,
            maximum,
            metrics,
        })
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.track[1] > self.length
            && (0.0..self.track[1]).contains(&y)
            && (0.0..=self.metrics.space_14()).contains(&(self.track[0] - x))
    }

    pub fn page(&self, y: f32) -> f64 {
        if y < self.top {
            self.page
        } else if y > self.top + self.length {
            -self.page
        } else {
            0.0
        }
    }

    pub fn position(&self, top: f32) -> f64 {
        let travel = self.track[1] - self.length;
        if travel <= 0.0 {
            return 0.0;
        }
        self.maximum * (1.0 - f64::from(top / travel).clamp(0.0, 1.0))
    }

    pub fn draw(&self, [normal, _]: [Color; 2], _active: bool) -> El {
        let width = self.metrics.scrollbar_width();
        let radius = width / 2.0;
        el().absolute(self.track[0] - width - self.metrics.space_2(), self.top)
            .size(width, self.length)
            .radius(radius)
            .fill(normal.alpha(crate::theme::TERMINAL_THUMB))
            .a11y_hidden()
    }
}
