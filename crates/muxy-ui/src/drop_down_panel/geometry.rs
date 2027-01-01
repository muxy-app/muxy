#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Point {
    pub(super) x: f64,
    pub(super) y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Size {
    pub(super) width: f64,
    pub(super) height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Rect {
    pub(super) origin: Point,
    pub(super) size: Size,
}

impl Rect {
    pub(super) const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            origin: Point { x, y },
            size: Size { width, height },
        }
    }

    fn overlap(&self, other: &Rect) -> f64 {
        let width = (self.origin.x + self.size.width).min(other.origin.x + other.size.width)
            - self.origin.x.max(other.origin.x);
        let height = (self.origin.y + self.size.height).min(other.origin.y + other.size.height)
            - self.origin.y.max(other.origin.y);
        if width > 0.0 && height > 0.0 {
            width * height
        } else {
            0.0
        }
    }

    fn contains(&self, point: Point) -> bool {
        point.x >= self.origin.x
            && point.x < self.origin.x + self.size.width
            && point.y >= self.origin.y
            && point.y < self.origin.y + self.size.height
    }
}

pub(super) fn panel_frame(screen: Rect, visible: Rect, preferred: Size) -> Rect {
    if screen.size.width <= 0.0
        || screen.size.height <= 0.0
        || visible.size.width <= 0.0
        || visible.size.height <= 0.0
        || preferred.width <= 0.0
        || preferred.height <= 0.0
    {
        return Rect::default();
    }
    let size = Size {
        width: preferred.width.min(visible.size.width),
        height: preferred.height.min(visible.size.height),
    };
    let centered_x = screen.origin.x + screen.size.width / 2.0 - size.width / 2.0;
    let minimum_x = visible.origin.x;
    let maximum_x = minimum_x.max(visible.origin.x + visible.size.width - size.width);
    Rect::new(
        centered_x.clamp(minimum_x, maximum_x),
        visible.origin.y + visible.size.height - size.height,
        size.width,
        size.height,
    )
}

pub(super) fn detached_frame(
    visible_frames: &[Rect],
    origin: Point,
    preferred: Size,
) -> Option<Rect> {
    if preferred.width <= 0.0 || preferred.height <= 0.0 {
        return None;
    }
    let wanted = Rect {
        origin,
        size: preferred,
    };
    let visible = visible_frames
        .iter()
        .map(|visible| (visible, visible.overlap(&wanted)))
        .filter(|(_, area)| *area > 0.0)
        .max_by(|left, right| left.1.total_cmp(&right.1))?
        .0;
    let width = preferred.width.min(visible.size.width);
    let height = preferred.height.min(visible.size.height);
    let maximum_x = visible.origin.x + visible.size.width - width;
    let maximum_y = visible.origin.y + visible.size.height - height;
    Some(Rect::new(
        origin.x.clamp(visible.origin.x, maximum_x),
        origin.y.clamp(visible.origin.y, maximum_y),
        width,
        height,
    ))
}

pub(super) fn preferred_screen_index(
    mouse: Point,
    screens: &[Rect],
    key_window: Option<usize>,
    main_window: Option<usize>,
    main_screen: Option<usize>,
) -> Option<usize> {
    screens
        .iter()
        .position(|screen| screen.contains(mouse))
        .or_else(|| {
            [key_window, main_window, main_screen]
                .into_iter()
                .flatten()
                .find(|candidate| *candidate < screens.len())
        })
        .or_else(|| (!screens.is_empty()).then_some(0))
}

pub(super) fn cutout_rect(
    screen: Rect,
    safe_area_top: f64,
    left_auxiliary_width: Option<f64>,
    right_auxiliary_width: Option<f64>,
) -> Option<Rect> {
    let left = left_auxiliary_width?;
    let right = right_auxiliary_width?;
    if safe_area_top <= 0.0 || screen.size.width <= 0.0 {
        return None;
    }
    let width = screen.size.width - left - right;
    (width > 0.0).then(|| {
        Rect::new(
            screen.origin.x + left,
            screen.origin.y + screen.size.height - safe_area_top,
            width,
            safe_area_top,
        )
    })
}

pub(super) fn collapsed_rect(cutout: Rect, panel: Rect) -> Rect {
    Rect::new(
        cutout.origin.x - panel.origin.x,
        panel.size.height - cutout.size.height,
        cutout.size.width,
        cutout.size.height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size {
        width: 720.0,
        height: 430.0,
    };

    fn screens() -> [Rect; 2] {
        [
            Rect::new(0.0, 0.0, 1600.0, 1000.0),
            Rect::new(1600.0, 100.0, 1920.0, 1000.0),
        ]
    }

    #[test]
    fn a_dragged_panel_keeps_its_position() {
        let origin = Point { x: 300.0, y: 200.0 };
        assert_eq!(
            detached_frame(&screens(), origin, SIZE),
            Some(Rect::new(300.0, 200.0, 720.0, 430.0))
        );
    }

    #[test]
    fn a_panel_dragged_past_a_screen_edge_is_pulled_back_inside() {
        let origin = Point {
            x: 1300.0,
            y: 800.0,
        };
        assert_eq!(
            detached_frame(&screens()[..1], origin, SIZE),
            Some(Rect::new(880.0, 570.0, 720.0, 430.0))
        );
    }

    #[test]
    fn a_panel_mostly_past_the_left_edge_is_pulled_back_onto_that_screen() {
        let origin = Point {
            x: -500.0,
            y: 200.0,
        };
        assert_eq!(
            detached_frame(&screens(), origin, SIZE),
            Some(Rect::new(0.0, 200.0, 720.0, 430.0))
        );
    }

    #[test]
    fn a_panel_straddling_two_screens_goes_to_the_one_it_mostly_covers() {
        let origin = Point {
            x: 1500.0,
            y: 300.0,
        };
        assert_eq!(
            detached_frame(&screens(), origin, SIZE),
            Some(Rect::new(1600.0, 300.0, 720.0, 430.0))
        );
    }

    #[test]
    fn a_panel_on_a_second_screen_stays_there() {
        let origin = Point {
            x: 2000.0,
            y: 300.0,
        };
        assert_eq!(
            detached_frame(&screens(), origin, SIZE),
            Some(Rect::new(2000.0, 300.0, 720.0, 430.0))
        );
    }

    #[test]
    fn a_panel_larger_than_its_screen_shrinks_to_fit() {
        let big = Size {
            width: 2000.0,
            height: 1200.0,
        };
        assert_eq!(
            detached_frame(&screens(), Point { x: 10.0, y: 10.0 }, big),
            Some(Rect::new(0.0, 0.0, 1600.0, 1000.0))
        );
    }

    #[test]
    fn a_panel_saved_on_a_screen_that_is_gone_falls_back_to_the_anchor() {
        let origin = Point {
            x: 5000.0,
            y: 300.0,
        };
        assert_eq!(detached_frame(&screens(), origin, SIZE), None);
        assert_eq!(detached_frame(&[], origin, SIZE), None);
    }
}
