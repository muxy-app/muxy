use muxy_ui::runtime::{
    self, AnyElement, Bounds, Color, CursorStyle, Decorations, FluentBuilder, IntoElement,
    MouseButton, Pixels, ResizeEdge, Size, Tiling, Window, point, px, size,
};
use muxy_ui::{BorderWidth, Corner, Radius, Shadow, StackState, Style};
use muxy_ui::{Length, Paint, Sides, Space, Stack};

const INSET: f32 = 10.0;
const BORDER: f32 = 1.0;
const CONTENT_PADDING: f32 = 2.0;
const CORNER_RADIUS: f32 = 8.0;

fn tiling(window: &Window) -> Option<Tiling> {
    match window.window_decorations() {
        Decorations::Client { tiling } => {
            Some(if window.is_fullscreen() || window.is_maximized() {
                Tiling::tiled()
            } else {
                tiling
            })
        }
        Decorations::Server => None,
    }
}

fn content_bounds(size: Size<Pixels>, tiling: Tiling) -> Bounds<Pixels> {
    let rim = INSET + BORDER + CONTENT_PADDING;
    let left = px(if tiling.left { 0.0 } else { rim });
    let top = px(if tiling.top { 0.0 } else { INSET + BORDER });
    let right = px(if tiling.right { 0.0 } else { rim });
    let bottom = px(if tiling.bottom { 0.0 } else { rim });
    Bounds::new(
        point(left, top),
        runtime::size(
            (size.width - left - right).max(px(0.0)),
            (size.height - top - bottom).max(px(0.0)),
        ),
    )
}

pub(super) fn bounds(window: &Window) -> Bounds<Pixels> {
    content_bounds(
        window.viewport_size(),
        tiling(window).unwrap_or(Tiling::tiled()),
    )
}

pub(super) fn top_corners<S: StackState>(
    mut element: Stack<S>,
    window: &Window,
    left: bool,
    right: bool,
) -> Stack<S> {
    let Some(tiling) = tiling(window) else {
        return element;
    };
    let radius = px(CORNER_RADIUS - BORDER - CONTENT_PADDING);
    if left && !(tiling.top || tiling.left) {
        element = element.corner(Corner::TopLeft, Radius::px(f32::from(radius)));
    }
    if right && !(tiling.top || tiling.right) {
        element = element.corner(Corner::TopRight, Radius::px(f32::from(radius)));
    }
    element
}

pub(super) fn overlay(style: &Style, element: impl IntoElement, window: &Window) -> AnyElement {
    let bounds = bounds(window);
    Stack::block(style)
        .absolute()
        .left(-bounds.origin.x)
        .top(-bounds.origin.y)
        .width(window.viewport_size().width)
        .height(window.viewport_size().height)
        .child(element)
        .into_any_element()
}

pub(crate) fn render(
    element: impl IntoElement,
    style: &Style,
    sidebar: Option<(Pixels, Color)>,
    dim: Option<f32>,
    window: &mut Window,
) -> AnyElement {
    let Some(tiling) = tiling(window) else {
        window.set_client_inset(px(0.0));
        return element.into_any_element();
    };
    window.set_client_inset(px(INSET));
    let rounding = Radius::px(CORNER_RADIUS);
    let surface = Stack::block(style)
        .relative()
        .fill()
        .background(Paint::Bg)
        .border_paint(dim.map_or(style.theme.border, |alpha| {
            style
                .theme
                .border
                .blend(muxy_ui::color::hsla(0.0, 0.0, 0.0, alpha))
        }))
        .when(!tiling.top, |surface| {
            surface.border_width(Sides::TOP, BorderWidth::px(BORDER))
        })
        .when(!tiling.bottom, |surface| {
            surface.border_width(Sides::BOTTOM, BorderWidth::px(BORDER))
        })
        .when(!tiling.left, |surface| {
            surface.border_width(Sides::LEFT, BorderWidth::px(BORDER))
        })
        .when(!tiling.right, |surface| {
            surface.border_width(Sides::RIGHT, BorderWidth::px(BORDER))
        })
        .when(!tiling.bottom, |surface| {
            surface.padding_on(Sides::BOTTOM, Space::px(CONTENT_PADDING))
        })
        .when(!tiling.left, |surface| {
            surface.padding_on(Sides::LEFT, Space::px(CONTENT_PADDING))
        })
        .when(!tiling.right, |surface| {
            surface.padding_on(Sides::RIGHT, Space::px(CONTENT_PADDING))
        })
        .when(!(tiling.top || tiling.left), |surface| {
            surface.corner(Corner::TopLeft, rounding)
        })
        .when(!(tiling.top || tiling.right), |surface| {
            surface.corner(Corner::TopRight, rounding)
        })
        .when(!(tiling.bottom || tiling.left), |surface| {
            surface.corner(Corner::BottomLeft, rounding)
        })
        .when(!(tiling.bottom || tiling.right), |surface| {
            surface.corner(Corner::BottomRight, rounding)
        })
        .when(!tiling.is_tiled(), |surface| {
            surface.shadows([Shadow {
                color: muxy_ui::color::black().opacity(0.35),
                offset: point(px(0.0), px(2.0)),
                blur: px(INSET / 2.0),
                spread: px(0.0),
            }])
        })
        .clip(true)
        .when_some(sidebar, |surface, (width, color)| {
            surface.child(sidebar_background(style, width, color, tiling))
        })
        .child(Stack::block(style).fill().clip(true).child(element))
        .when_some(dim, |surface, alpha| {
            surface.child(dimmed_rim(style, alpha, tiling))
        });
    Stack::block(style)
        .relative()
        .fill()
        .when(!tiling.top, |frame| {
            frame.padding_on(Sides::TOP, Space::px(INSET))
        })
        .when(!tiling.bottom, |frame| {
            frame.padding_on(Sides::BOTTOM, Space::px(INSET))
        })
        .when(!tiling.left, |frame| {
            frame.padding_on(Sides::LEFT, Space::px(INSET))
        })
        .when(!tiling.right, |frame| {
            frame.padding_on(Sides::RIGHT, Space::px(INSET))
        })
        .child(surface)
        .children(
            resize_regions(window.viewport_size(), tiling)
                .into_iter()
                .map(|(edge, bounds)| {
                    Stack::block(style)
                        .absolute()
                        .left(bounds.origin.x)
                        .top(bounds.origin.y)
                        .width(bounds.size.width)
                        .height(bounds.size.height)
                        .cursor(resize_cursor(edge))
                        .on_press(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            window.start_window_resize(edge);
                        })
                }),
        )
        .into_any_element()
}

fn resize_cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn dimmed_rim(style: &Style, alpha: f32, tiling: Tiling) -> Stack {
    let radius = px(CORNER_RADIUS - BORDER);
    Stack::block(style)
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .border_paint(muxy_ui::color::hsla(0.0, 0.0, 0.0, alpha))
        .when(!tiling.bottom, |rim| {
            rim.border_width(Sides::BOTTOM, BorderWidth::px(CONTENT_PADDING))
        })
        .when(!tiling.left, |rim| {
            rim.border_width(Sides::LEFT, BorderWidth::px(CONTENT_PADDING))
        })
        .when(!tiling.right, |rim| {
            rim.border_width(Sides::RIGHT, BorderWidth::px(CONTENT_PADDING))
        })
        .when(!(tiling.top || tiling.left), |rim| {
            rim.corner(Corner::TopLeft, Radius::px(f32::from(radius)))
        })
        .when(!(tiling.top || tiling.right), |rim| {
            rim.corner(Corner::TopRight, Radius::px(f32::from(radius)))
        })
        .when(!(tiling.bottom || tiling.left), |rim| {
            rim.corner(Corner::BottomLeft, Radius::px(f32::from(radius)))
        })
        .when(!(tiling.bottom || tiling.right), |rim| {
            rim.corner(Corner::BottomRight, Radius::px(f32::from(radius)))
        })
}

fn sidebar_background(style: &Style, width: Pixels, color: Color, tiling: Tiling) -> Stack {
    let padding = if tiling.left { 0.0 } else { CONTENT_PADDING };
    Stack::block(style)
        .absolute()
        .left(Length::ZERO)
        .top(Length::ZERO)
        .bottom(Length::ZERO)
        .width(width + px(padding))
        .background(color)
        .when(!(tiling.top || tiling.left), |background| {
            background.corner(Corner::TopLeft, Radius::px(CORNER_RADIUS - BORDER))
        })
        .when(!(tiling.bottom || tiling.left), |background| {
            background.corner(Corner::BottomLeft, Radius::px(CORNER_RADIUS - BORDER))
        })
}

fn resize_regions(viewport: Size<Pixels>, tiling: Tiling) -> Vec<(ResizeEdge, Bounds<Pixels>)> {
    let inset = px(INSET);
    let left = if tiling.left { px(0.0) } else { inset };
    let right = if tiling.right { px(0.0) } else { inset };
    let top = if tiling.top { px(0.0) } else { inset };
    let bottom = if tiling.bottom { px(0.0) } else { inset };
    let mut regions = Vec::with_capacity(8);
    for (enabled, edge, x, y, width, height) in [
        (
            !tiling.top,
            ResizeEdge::Top,
            left,
            px(0.0),
            viewport.width - left - right,
            inset,
        ),
        (
            !tiling.bottom,
            ResizeEdge::Bottom,
            left,
            viewport.height - inset,
            viewport.width - left - right,
            inset,
        ),
        (
            !tiling.left,
            ResizeEdge::Left,
            px(0.0),
            top,
            inset,
            viewport.height - top - bottom,
        ),
        (
            !tiling.right,
            ResizeEdge::Right,
            viewport.width - inset,
            top,
            inset,
            viewport.height - top - bottom,
        ),
        (
            !(tiling.top || tiling.left),
            ResizeEdge::TopLeft,
            px(0.0),
            px(0.0),
            inset,
            inset,
        ),
        (
            !(tiling.top || tiling.right),
            ResizeEdge::TopRight,
            viewport.width - inset,
            px(0.0),
            inset,
            inset,
        ),
        (
            !(tiling.bottom || tiling.left),
            ResizeEdge::BottomLeft,
            px(0.0),
            viewport.height - inset,
            inset,
            inset,
        ),
        (
            !(tiling.bottom || tiling.right),
            ResizeEdge::BottomRight,
            viewport.width - inset,
            viewport.height - inset,
            inset,
            inset,
        ),
    ] {
        if enabled {
            regions.push((edge, Bounds::new(point(x, y), size(width, height))));
        }
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_targets_stay_outside_content_and_cover_each_free_edge() {
        use ResizeEdge::{Bottom, BottomLeft, BottomRight, Left, Right, Top, TopLeft, TopRight};
        let viewport = size(px(800.0), px(600.0));
        let snapped = Tiling {
            left: true,
            top: true,
            bottom: true,
            right: false,
        };
        for (tiling, expected) in [
            (
                Tiling::default(),
                &[
                    Top,
                    Bottom,
                    Left,
                    Right,
                    TopLeft,
                    TopRight,
                    BottomLeft,
                    BottomRight,
                ][..],
            ),
            (
                Tiling {
                    top: true,
                    left: true,
                    ..Tiling::default()
                },
                &[Bottom, Right, BottomRight],
            ),
            (snapped, &[Right]),
            (Tiling::tiled(), &[]),
        ] {
            let content = content_bounds(viewport, tiling);
            let regions = resize_regions(viewport, tiling);
            assert_eq!(regions.len(), expected.len());
            for edge in expected {
                let (_, bounds) = regions
                    .iter()
                    .find(|(actual, _)| actual == edge)
                    .unwrap_or_else(|| panic!("missing {edge:?}"));
                assert!(!content.contains(&bounds.center()), "{edge:?}");
            }
        }
        assert_eq!(content_bounds(viewport, Tiling::tiled()).size, viewport);
        let content = content_bounds(viewport, snapped);
        assert_eq!(content.origin, point(px(0.0), px(0.0)));
        assert_eq!(content.size.height, viewport.height);
        assert!(content.size.width < viewport.width);
    }
}
