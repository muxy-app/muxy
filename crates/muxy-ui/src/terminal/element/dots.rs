use crate::runtime::{Bounds, Color, Pixels, point, size};

use super::layers::Paths;

pub(super) fn prepare(
    mask: u32,
    bounds: Bounds<Pixels>,
    pixel: Pixels,
    color: Color,
    paths: &mut Paths,
) {
    let radius = (bounds.size.width / 8.0).max(pixel / 2.0);
    let disjoint =
        radius * 2.0 < bounds.size.width / 2.0 && radius * 2.0 < bounds.size.height / 4.0;
    let dots = [
        (0, 0_u8, 0_u8),
        (1, 0, 1),
        (2, 0, 2),
        (3, 1, 0),
        (4, 1, 1),
        (5, 1, 2),
        (6, 0, 3),
        (7, 1, 3),
    ]
    .into_iter()
    .filter_map(|(bit, col, row)| {
        if mask & (1 << bit) == 0 {
            return None;
        }
        let center = point(
            bounds.left() + bounds.size.width * (0.25 + 0.5 * f32::from(col)),
            bounds.top() + bounds.size.height * (0.125 + 0.25 * f32::from(row)),
        );
        let dot = Bounds::new(
            center - point(radius, radius),
            size(radius * 2.0, radius * 2.0),
        );
        Some((dot, color))
    });
    if disjoint {
        paths.dots(Some(bounds), dots);
    } else {
        for dot in dots {
            paths.dots(None, [dot]);
        }
    }
}
