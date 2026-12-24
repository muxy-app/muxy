use crate::{Paint, Stack, Style};
use gpui::{AnyElement, Bounds, IntoElement, Pixels, Styled, canvas, point, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

#[derive(Debug)]
#[must_use]
pub struct SplitPane(Stack);

impl SplitPane {
    pub fn new(
        style: &Style,
        axis: SplitAxis,
        ratio: f32,
        divider: impl Into<Paint>,
        children: [AnyElement; 2],
        measure: impl FnOnce(Bounds<Pixels>) + 'static,
    ) -> Self {
        Self::with_divider(style, axis, ratio, divider, children, measure, |line| line)
    }

    pub fn with_divider(
        style: &Style,
        axis: SplitAxis,
        ratio: f32,
        divider: impl Into<Paint>,
        [mut first, mut second]: [AnyElement; 2],
        measure: impl FnOnce(Bounds<Pixels>) + 'static,
        place: impl FnOnce(Bounds<Pixels>) -> Bounds<Pixels> + 'static,
    ) -> Self {
        let border = style.paint(divider);
        let background = style.paint(Paint::Bg);
        let content = canvas(
            move |bounds, window, cx| {
                measure(bounds);
                let [a, divider, b] = Self::bounds(bounds, axis, ratio, window.scale_factor());
                first.layout_as_root(a.size.into(), window, cx);
                first.prepaint_at(a.origin, window, cx);
                second.layout_as_root(b.size.into(), window, cx);
                second.prepaint_at(b.origin, window, cx);
                (first, divider, place(divider), second)
            },
            move |_, (mut first, gap, divider, mut second), window, cx| {
                first.paint(window, cx);
                if gap != divider {
                    window.paint_quad(gpui::fill(gap, background));
                }
                window.paint_quad(gpui::fill(divider, border));
                second.paint(window, cx);
            },
        )
        .size_full();
        Self(
            Stack::block(style)
                .relative()
                .fill()
                .min_width(crate::Length::ZERO)
                .min_height(crate::Length::ZERO)
                .child(content),
        )
    }

    pub fn bounds(
        bounds: Bounds<Pixels>,
        axis: SplitAxis,
        ratio: f32,
        scale_factor: f32,
    ) -> [Bounds<Pixels>; 3] {
        let extent = match axis {
            SplitAxis::Horizontal => bounds.size.width,
            SplitAxis::Vertical => bounds.size.height,
        };
        let available = (extent - px(1.0)).max(px(0.0));
        let first =
            ((available * ratio * scale_factor).round() / scale_factor).clamp(px(0.0), available);
        let second = first + extent.min(px(1.0));
        let (first_end, divider_start, divider_end, second_start) = match axis {
            SplitAxis::Horizontal => (
                point(bounds.left() + first, bounds.bottom()),
                point(bounds.left() + first, bounds.top()),
                point(bounds.left() + second, bounds.bottom()),
                point(bounds.left() + second, bounds.top()),
            ),
            SplitAxis::Vertical => (
                point(bounds.right(), bounds.top() + first),
                point(bounds.left(), bounds.top() + first),
                point(bounds.right(), bounds.top() + second),
                point(bounds.left(), bounds.top() + second),
            ),
        };
        [
            Bounds::from_corners(bounds.origin, first_end),
            Bounds::from_corners(divider_start, divider_end),
            Bounds::from_corners(second_start, bounds.bottom_right()),
        ]
    }
}

impl IntoElement for SplitPane {
    type Element = Stack;

    fn into_element(self) -> Stack {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_scales_snap_the_split_without_gaps_or_overlaps() {
        let area = Bounds::new(point(px(12.), px(35.)), gpui::size(px(413.), px(291.)));
        for scale in [1.25, 1.5, 1.75] {
            for axis in [SplitAxis::Horizontal, SplitAxis::Vertical] {
                let [a, divider, b] = SplitPane::bounds(area, axis, 0.37, scale);
                assert_eq!(a.origin, area.origin);
                assert_eq!(b.bottom_right(), area.bottom_right());
                let (extent, first) = match axis {
                    SplitAxis::Horizontal => {
                        assert_eq!(a.right(), divider.left());
                        assert_eq!(divider.right(), b.left());
                        (area.size.width, a.size.width)
                    }
                    SplitAxis::Vertical => {
                        assert_eq!(a.bottom(), divider.top());
                        assert_eq!(divider.bottom(), b.top());
                        (area.size.height, a.size.height)
                    }
                };
                let target = f32::from(extent - px(1.)) * scale * 0.37;
                assert!((f32::from(first) * scale - target.round()).abs() < 0.001);
            }
        }
    }
}
