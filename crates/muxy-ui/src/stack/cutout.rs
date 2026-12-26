use super::{Measure, Stack, StackState};
use crate::webview::Cover;
use crate::{Sides, Style};
use gpui::{AbsoluteLength, Bounds, BoxShadow, IntoElement, Pixels, Styled, px};

#[derive(Clone, Debug)]
#[must_use]
pub struct Cutout {
    border: Pixels,
    radius: Pixels,
    shadows: Vec<BoxShadow>,
    opacity: f32,
}

impl<S: StackState> Stack<S> {
    pub fn cutout(&mut self) -> Cutout {
        let rem = self.style.metrics.rem_size();
        let pixels =
            |length: Option<AbsoluteLength>| length.map_or(px(0.0), |length| length.to_pixels(rem));
        let card = self.element.style();
        Cutout {
            border: pixels(card.border_widths.top),
            radius: pixels(card.corner_radii.top_left),
            shadows: card.box_shadow.clone().unwrap_or_default(),
            opacity: 1.0,
        }
    }
}

impl Cutout {
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    #[must_use]
    pub fn cover(&self, bounds: Bounds<Pixels>) -> Cover {
        let shadows = self.shadows.iter().cloned().map(|mut shadow| {
            shadow.color.a *= self.opacity;
            shadow
        });
        Cover {
            bounds,
            radius: self
                .radius
                .min(bounds.size.width / 2.0)
                .min(bounds.size.height / 2.0),
            shadows: shadows.collect(),
            page_opacity: 1.0 - self.opacity,
            pointer_only: false,
        }
    }

    #[track_caller]
    pub fn around(self, style: &Style, report: impl FnOnce(Cover) + 'static) -> Stack {
        Measure::new(style, move |bounds| report(self.cover(bounds))).into_element()
    }

    #[track_caller]
    pub fn inside(self, style: &Style, report: impl FnOnce(Cover) + 'static) -> Stack {
        let edge = -self.border;
        self.around(style, report).inset(Sides::ALL, edge)
    }
}
