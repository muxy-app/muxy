#[cfg(target_os = "macos")]
use crate::spinner::{MotionObserver, NativeSpinner};
use crate::theme::contrast_ratio;
use crate::{
    Align, Justify, Length, Paint, Radius, Sides, Space, Stack, Style, controls::emphasis, runtime,
};
use gpui::{Bounds, ElementId, Hsla, PathBuilder, Pixels, Styled, canvas, point, px};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const LAMP_SIZE: f32 = 7.0;
pub const STATE_MARK_SIZE: f32 = 10.0;

pub fn lamp(style: &Style, color: impl Into<Paint>) -> Stack {
    let fill = emphasis(&style.theme, style.paint(color), style.theme.raised());
    Stack::block(style)
        .fixed()
        .relative()
        .size(Length::scaled(LAMP_SIZE))
        .radius(Radius::FULL)
        .background(fill)
        .child(
            Stack::block(style)
                .absolute()
                .inset(Sides::ALL, -Space::S1)
                .radius(Radius::FULL)
                .background(fill.opacity(0.15)),
        )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateMark {
    Waiting,
    Finished,
    Failed,
    Unread,
    Idle,
}

impl StateMark {
    pub fn paint(self) -> Paint {
        match self {
            Self::Waiting => Paint::Warning,
            Self::Finished | Self::Unread => Paint::Accent,
            Self::Failed => Paint::Danger,
            Self::Idle => Paint::FgDim,
        }
    }
}

pub fn state_mark(style: &Style, mark: StateMark) -> Stack {
    outlined_mark(style, mark, None)
}

pub fn badge_mark(style: &Style, mark: StateMark) -> Stack {
    outlined_mark(style, mark, Some(style.theme.bg))
}

fn outlined_mark(style: &Style, mark: StateMark, outline: Option<Hsla>) -> Stack {
    let slot = Stack::new(style)
        .align(Align::Center)
        .justify(Justify::Center)
        .fixed()
        .size(Length::scaled(STATE_MARK_SIZE));
    if mark == StateMark::Unread {
        return slot.child(lamp(style, mark.paint()));
    }
    let color = emphasis(
        &style.theme,
        style.paint(mark.paint()),
        style.theme.raised(),
    );
    let (black, white) = (gpui::black(), gpui::white());
    let cut = if contrast_ratio(black, color) > contrast_ratio(white, color) {
        black
    } else {
        white
    };
    let shape = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| paint_state_mark(mark, bounds, color, cut, outline, window),
    )
    .size_full();
    slot.child(shape)
}

fn paint_state_mark(
    mark: StateMark,
    bounds: Bounds<Pixels>,
    color: Hsla,
    cut: Hsla,
    outline: Option<Hsla>,
    window: &mut gpui::Window,
) {
    let unit = bounds.size.width / STATE_MARK_SIZE;
    let at = |x: f32, y: f32| bounds.origin + point(unit * x, unit * y);
    let pill = |left: f32, top: f32, right: f32, bottom: f32, color: Hsla| {
        gpui::fill(
            Bounds::from_corners(at(left, top), at(right, bottom)),
            color,
        )
        .corner_radii(unit * ((right - left).min(bottom - top) / 2.0))
    };
    let line = |points: &[(f32, f32)], width: f32, color: Hsla, window: &mut gpui::Window| {
        let mut builder = PathBuilder::stroke(unit * width);
        for (index, (x, y)) in points.iter().enumerate() {
            if index == 0 {
                builder.move_to(at(*x, *y));
            } else {
                builder.line_to(at(*x, *y));
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };
    let stroke = |points: &[(f32, f32)], window: &mut gpui::Window| {
        if let Some(outline) = outline {
            line(points, 4.0, outline, window);
        }
        line(points, 2.0, color, window);
    };
    match mark {
        StateMark::Waiting => {
            if let Some(outline) = outline {
                let edge = STATE_MARK_SIZE + 1.0;
                window.paint_quad(pill(-1.0, -1.0, edge, edge, outline));
            }
            window.paint_quad(pill(0.0, 0.0, STATE_MARK_SIZE, STATE_MARK_SIZE, color));
            window.paint_quad(pill(4.0, 1.8, 6.0, 6.0, cut));
            window.paint_quad(pill(4.0, 6.9, 6.0, 8.9, cut));
        }
        StateMark::Finished => stroke(&[(1.0, 5.2), (3.8, 8.0), (9.0, 2.4)], window),
        StateMark::Failed => {
            stroke(&[(2.0, 2.0), (8.0, 8.0)], window);
            stroke(&[(8.0, 2.0), (2.0, 8.0)], window);
        }
        StateMark::Idle => {
            let ring = Bounds::from_corners(at(1.5, 1.5), at(8.5, 8.5));
            if let Some(path) = ring_path(ring, 1.0, unit * 1.5) {
                window.paint_path(path, color);
            }
        }
        StateMark::Unread => {}
    }
}

pub fn corner_badge(style: &Style, inset: Pixels, size: Pixels, surface: Paint) -> Stack {
    Stack::block(style)
        .absolute()
        .inset(Sides::TOP | Sides::RIGHT, inset - size * 0.5)
        .size(size)
        .radius(Radius::FULL)
        .background(surface)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct RingColors {
    pub track: Hsla,
    pub arc: Hsla,
}

impl RingColors {
    fn new(style: &Style, color: impl Into<Paint>) -> Self {
        let theme = &style.theme;
        let track = theme.fg_alpha(0.2);
        let arc = emphasis(theme, style.paint(color), theme.bg.blend(track));
        Self { track, arc }
    }
}

#[cfg(target_os = "macos")]
#[derive(Clone, Default)]
pub struct Spinners<const HEADLESS: bool = false>(Rc<RefCell<Registry>>);

#[cfg(target_os = "macos")]
#[derive(Default)]
struct Registry {
    blocked: bool,
    natives: Vec<Weak<Native>>,
    motion: Option<MotionObserver>,
}

#[cfg(target_os = "macos")]
struct Native {
    spinner: Option<NativeSpinner>,
    bounds: Cell<Option<Bounds<Pixels>>>,
    owner: Cell<Option<runtime::EntityId>>,
    in_bounds: Cell<bool>,
    visible: Cell<bool>,
}

#[cfg(target_os = "macos")]
impl<const HEADLESS: bool> Spinners<HEADLESS> {
    pub fn set_blocked(&self, blocked: bool) {
        self.0.borrow_mut().blocked = blocked;
    }

    fn sync_motion(registry: &RefCell<Registry>) {
        let Ok(registry) = registry.try_borrow() else {
            return;
        };
        for native in registry.natives.iter().filter_map(Weak::upgrade) {
            if let Some(spinner) = &native.spinner {
                spinner.sync_motion();
            }
        }
    }

    pub fn present(&self, covers: &[(Option<runtime::EntityId>, crate::webview::Cover)]) {
        let mut registry = self.0.borrow_mut();
        let blocked = registry.blocked;
        registry.natives.retain(|native| {
            let Some(native) = native.upgrade() else {
                return false;
            };
            let visible = !blocked
                && native.in_bounds.get()
                && native.bounds.get().is_some_and(|bounds| {
                    let owner = native.owner.get();
                    !covers.iter().any(|(cover_owner, cover)| {
                        !cover.pointer_only
                            && (owner.is_none() || *cover_owner != owner)
                            && cover.bounds.intersects(&bounds)
                    })
                });
            native.visible.set(visible);
            if let Some(spinner) = &native.spinner {
                spinner.set_visible(visible);
            }
            true
        });
    }

    pub fn glyph(
        &self,
        style: &Style,
        id: impl Into<ElementId>,
        size: impl Into<Length>,
        color: impl Into<Paint>,
    ) -> Stack {
        self.glyph_in(style, id, size, color, None)
    }

    pub fn glyph_in(
        &self,
        style: &Style,
        id: impl Into<ElementId>,
        size: impl Into<Length>,
        color: impl Into<Paint>,
        owner: Option<runtime::EntityId>,
    ) -> Stack {
        let id = id.into();
        let registry = self.0.clone();
        let colors = RingColors::new(style, color);
        let glyph = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window.with_global_id(id, |id, window| {
                    window.with_element_state(id, |state: Option<Rc<Native>>, window| {
                        let shared = registry.clone();
                        let mut registry = registry.borrow_mut();
                        let native = state.unwrap_or_else(|| {
                            let native = Rc::new(Native {
                                spinner: if HEADLESS {
                                    None
                                } else {
                                    NativeSpinner::new(window).ok()
                                },
                                bounds: Cell::new(None),
                                owner: Cell::new(None),
                                in_bounds: Cell::new(false),
                                visible: Cell::new(false),
                            });
                            registry.natives.retain(|native| native.strong_count() > 0);
                            registry.natives.push(Rc::downgrade(&native));
                            if registry.motion.is_none() && !HEADLESS {
                                let weak = Rc::downgrade(&shared);
                                registry.motion = Some(MotionObserver::new(move || {
                                    if let Some(shared) = weak.upgrade() {
                                        Self::sync_motion(&shared);
                                    }
                                }));
                            }
                            native
                        });
                        let mask = window.content_mask().bounds;
                        native.bounds.set(Some(bounds));
                        native.owner.set(owner);
                        native.in_bounds.set(
                            mask.contains(&bounds.origin) && mask.contains(&bounds.bottom_right()),
                        );
                        if let Some(spinner) = &native.spinner {
                            spinner.show(
                                bounds,
                                colors,
                                native.visible.get(),
                                window.scale_factor(),
                            );
                        }
                        ((), native)
                    });
                });
            },
        )
        .size_full();
        Stack::block(style).size(size).child(glyph)
    }
}

#[cfg(not(target_os = "macos"))]
#[derive(Clone, Default)]
pub struct Spinners<const HEADLESS: bool = false>(
    Rc<RefCell<std::collections::HashMap<runtime::WindowId, Weak<Cell<bool>>>>>,
);

#[cfg(not(target_os = "macos"))]
impl<const HEADLESS: bool> Spinners<HEADLESS> {
    #[allow(
        clippy::unused_self,
        reason = "GPUI clips its own overlays; only AppKit needs this hook"
    )]
    pub fn set_blocked(&self, _blocked: bool) {}
    #[allow(
        clippy::unused_self,
        reason = "GPUI clips its own overlays; only AppKit needs this hook"
    )]
    pub fn present(&self, _covers: &[(Option<runtime::EntityId>, crate::webview::Cover)]) {}

    pub fn glyph_in(
        &self,
        style: &Style,
        id: impl Into<ElementId>,
        size: impl Into<Length>,
        color: impl Into<Paint>,
        _owner: Option<runtime::EntityId>,
    ) -> Stack {
        self.glyph(style, id, size, color)
    }

    pub fn glyph(
        &self,
        style: &Style,
        id: impl Into<ElementId>,
        size: impl Into<Length>,
        color: impl Into<Paint>,
    ) -> Stack {
        let id = id.into();
        let registry = self.0.clone();
        let colors = RingColors::new(style, color);
        let size = size.into();
        let logical_size = absolute_size(style, size);
        let glyph = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                if !window.content_mask().bounds.intersects(&bounds) {
                    return;
                }
                window.with_global_id(id, |id, window| {
                    window.with_element_state(
                        id,
                        |state: Option<(std::time::Instant, Rc<Cell<bool>>)>, window| {
                            let (start, pending) = state.unwrap_or_else(|| {
                                let mut registry = registry.borrow_mut();
                                registry.retain(|_, pending| pending.strong_count() > 0);
                                let id = window.window_handle().window_id();
                                let pending = registry
                                    .get(&id)
                                    .and_then(Weak::upgrade)
                                    .unwrap_or_else(|| {
                                        let pending = Rc::new(Cell::new(false));
                                        registry.insert(id, Rc::downgrade(&pending));
                                        pending
                                    });
                                (std::time::Instant::now(), pending)
                            });
                            let angle =
                                (start.elapsed().as_secs_f32() % 0.8) / 0.8 * std::f32::consts::TAU;
                            let (track, arc) = spinner_paths(bounds, logical_size, angle);
                            if let Some(track) = track {
                                window.paint_path(track, colors.track);
                            }
                            if let Some(arc) = arc {
                                window.paint_path(arc, colors.arc);
                            }
                            let handle = window.window_handle();
                            if !HEADLESS && !pending.replace(true) {
                                let pending = pending.clone();
                                cx.spawn(async move |cx| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(50))
                                        .await;
                                    pending.set(false);
                                    let _ = handle.update(cx, |_, window, _| window.refresh());
                                })
                                .detach();
                            }
                            ((), (start, pending))
                        },
                    );
                });
            },
        )
        .size_full();
        Stack::block(style).size(size).child(glyph)
    }
}

#[cfg(any(test, not(target_os = "macos")))]
fn spinner_paths(
    bounds: Bounds<Pixels>,
    logical_size: Option<Pixels>,
    angle: f32,
) -> (Option<gpui::Path>, Option<gpui::Path>) {
    let size = logical_size.unwrap_or_else(|| bounds.size.width.min(bounds.size.height));
    let line = px((f32::from(size) / 8.0).max(1.0));
    let center = bounds.center();
    let radius = (size - line) / 2.0;
    let mut arc = PathBuilder::stroke(line);
    for step in 0..=24_u16 {
        let theta = angle + std::f32::consts::TAU * 0.28 * f32::from(step) / 24.0;
        let p = point(
            center.x + radius * theta.cos(),
            center.y + radius * theta.sin(),
        );
        if step == 0 {
            arc.move_to(p);
        } else {
            arc.line_to(p);
        }
    }
    (ring_path(bounds, 1.0, line), arc.build().ok())
}

fn absolute_size(style: &Style, size: Length) -> Option<Pixels> {
    match style.length(size) {
        gpui::Length::Definite(gpui::DefiniteLength::Absolute(value)) => {
            Some(value.to_pixels(style.metrics.rem_size()))
        }
        _ => None,
    }
}

pub fn progress_ring(
    style: &Style,
    size: impl Into<Length>,
    fraction: f32,
    color: impl Into<Paint>,
) -> Stack {
    let colors = RingColors::new(style, color);
    let size = size.into();
    let logical_size = absolute_size(style, size);
    let glyph = canvas(
        move |bounds, _, _| {
            let size = logical_size.unwrap_or_else(|| bounds.size.width.min(bounds.size.height));
            let line_width = px((f32::from(size) / 8.0).max(1.0));
            (
                ring_path(bounds, 1.0, line_width),
                ring_path(bounds, fraction.max(0.001), line_width),
            )
        },
        move |_, paths, window, _| {
            if let Some(path) = paths.0 {
                window.paint_path(path, colors.track);
            }
            if let Some(path) = paths.1 {
                window.paint_path(path, colors.arc);
            }
        },
    )
    .size_full();
    Stack::block(style).size(size).child(glyph)
}

fn ring_path(bounds: Bounds<Pixels>, fraction: f32, line_width: Pixels) -> Option<gpui::Path> {
    let center = bounds.center();
    let radius = (bounds.size.width.min(bounds.size.height) - line_width) / 2.0;
    let mut builder = PathBuilder::stroke(line_width);
    for step in 0..=48_u16 {
        let angle = -std::f32::consts::FRAC_PI_2
            + std::f32::consts::TAU * fraction.clamp(0.0, 1.0) * f32::from(step) / 48.0;
        let point = point(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        );
        if step == 0 {
            builder.move_to(point);
        } else {
            builder.line_to(point);
        }
    }
    builder.build().ok()
}

impl<const HEADLESS: bool> std::fmt::Debug for Spinners<HEADLESS> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spinners").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn portable_spinner_keeps_its_fractional_stroke_and_arc_when_layout_snaps() {
        use crate::theme::{ColorScheme, Metrics, Theme};
        use gpui::{ContentMask, PaintedPath};

        let style = Style::new(
            Rc::new(Theme::from_scheme(&ColorScheme::default())),
            Metrics::new(1.4),
        );
        let logical = style.metrics.scaled(14.);
        let center = point(px(16.), px(16.));
        let exact = Bounds::centered_at(center, size(logical, logical));
        let snapped = Bounds::centered_at(center, size(logical.round(), logical.round()));
        let angle = std::f32::consts::FRAC_PI_4;
        let (track, arc) =
            spinner_paths(snapped, absolute_size(&style, Length::scaled(14.)), angle);
        let (_, reference) = spinner_paths(exact, None, angle);
        let curves = |path: Option<gpui::Path>| {
            let mask = ContentMask { bounds: snapped };
            let path =
                PaintedPath::new(path.expect("spinner path"), 1., mask, gpui::black().into());
            let mut curves = Vec::new();
            path.append_to(&mut Vec::new(), &mut curves, &mut Vec::new());
            curves.first().expect("visible spinner curves");
            curves
        };
        assert_eq!(curves(arc), curves(reference));
        assert_eq!(curves(track), curves(ring_path(snapped, 1., logical / 8.)));
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn present_distinguishes_the_owner_and_ignores_pointer_only_covers(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::webview::Cover;
        use gpui::AppContext;

        let owner = cx.new(|_| ()).entity_id();
        let other = cx.new(|_| ()).entity_id();
        let bounds = Bounds::new(point(px(12.), px(32.)), size(px(16.), px(16.)));
        let registry = Spinners::<true>::default();
        let native = Rc::new(Native {
            spinner: None,
            bounds: Cell::new(Some(bounds)),
            owner: Cell::new(Some(owner)),
            in_bounds: Cell::new(true),
            visible: Cell::new(false),
        });
        registry.0.borrow_mut().natives.push(Rc::downgrade(&native));
        let own = (Some(owner), Cover::from(bounds));
        let pointer = (
            None,
            Cover {
                pointer_only: true,
                ..bounds.into()
            },
        );
        registry.present(&[own, pointer]);
        assert!(native.visible.get());
        registry.present(&[(Some(other), bounds.into())]);
        assert!(!native.visible.get());
        registry.present(&[]);
        assert!(native.visible.get());
        native.owner.set(None);
        registry.present(&[(None, bounds.into())]);
        assert!(!native.visible.get());
        registry.set_blocked(true);
        registry.present(&[]);
        assert!(!native.visible.get());
    }
}
