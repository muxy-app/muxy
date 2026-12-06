use std::cell::Cell;
use std::ptr::{self, NonNull};
use std::rc::Rc;

use block2::RcBlock;
use gpui::{Bounds, Pixels, Rgba, Window};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSView, NSWindowDidChangeOcclusionStateNotification, NSWindowOcclusionState, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_core_graphics::{CGColor, CGPath};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSNumber, NSObjectProtocol,
    NSOperationQueue, NSPoint, NSRect, NSSize, ns_string,
};
use objc2_quartz_core::{
    CABasicAnimation, CAFrameRateRange, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer,
    CATransaction, kCALineCapRound, kCAMediaTimingFunctionLinear,
};

const LINE_FRACTION: f64 = 1.0 / 8.0;
const ARC_FRACTION: f64 = 0.28;
const TRACK_ALPHA: f32 = 0.25;
const FRAMES_PER_SECOND: f32 = 30.0;

pub struct NativeSpinner {
    view: Retained<NSView>,
    parent: Retained<NSView>,
    track: Retained<CAShapeLayer>,
    arc: Retained<CAShapeLayer>,
    frame: Cell<Option<NSRect>>,
    color: Cell<Option<Rgba>>,
    scale_factor: Cell<Option<f32>>,
    visible: Cell<bool>,
    turning: Cell<bool>,
}

impl std::fmt::Debug for NativeSpinner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeSpinner")
            .field("visible", &self.visible.get())
            .finish_non_exhaustive()
    }
}

impl NativeSpinner {
    pub fn new(window: &Window) -> Result<Self, String> {
        let mtm = MainThreadMarker::new().ok_or("spinner must be created on the main thread")?;
        let parent = crate::appkit::gpui_view(window)?;
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        view.setWantsLayer(true);
        view.setHidden(true);
        let layer = view.layer().ok_or("spinner view has no layer")?;
        let track = CAShapeLayer::new();
        let arc = CAShapeLayer::new();
        for shape in [&track, &arc] {
            shape.setFillColor(None);
            layer.addSublayer(shape);
        }
        unsafe { arc.setLineCap(kCALineCapRound) };
        arc.setStrokeEnd(ARC_FRACTION);
        parent.addSubview(&view);
        Ok(Self {
            view,
            parent,
            track,
            arc,
            frame: Cell::new(None),
            color: Cell::new(None),
            scale_factor: Cell::new(None),
            visible: Cell::new(false),
            turning: Cell::new(false),
        })
    }

    pub fn show(&self, bounds: Bounds<Pixels>, color: Rgba, visible: bool, scale_factor: f32) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let frame = crate::appkit::frame_in(&self.parent, bounds);
        if self.frame.get() != Some(frame) {
            self.view.setFrame(frame);
            if self
                .frame
                .get()
                .is_none_or(|previous| previous.size != frame.size)
            {
                self.layout(frame.size);
            }
            self.frame.set(Some(frame));
        }
        if self.scale_factor.replace(Some(scale_factor)) != Some(scale_factor) {
            for shape in [&self.track, &self.arc] {
                shape.setContentsScale(f64::from(scale_factor));
            }
        }
        if self.color.get() != Some(color) {
            let track = Rgba {
                a: color.a * TRACK_ALPHA,
                ..color
            };
            stroke(&self.track, track);
            stroke(&self.arc, color);
            self.color.set(Some(color));
        }
        CATransaction::commit();
        self.set_visible(visible);
    }

    pub fn set_visible(&self, visible: bool) {
        if self.visible.replace(visible) != visible {
            self.view.setHidden(!visible);
        }
        self.sync_motion();
    }

    pub fn sync_motion(&self) {
        let turning = self.visible.get() && !self.motion_paused();
        if self.turning.replace(turning) != turning {
            if turning {
                self.turn();
            } else {
                self.arc.removeAllAnimations();
            }
        }
    }

    fn motion_paused(&self) -> bool {
        if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
            return true;
        }
        self.parent.window().is_none_or(|window| {
            !window.isVisible()
                || window.isMiniaturized()
                || !window
                    .occlusionState()
                    .contains(NSWindowOcclusionState::Visible)
        })
    }

    fn layout(&self, size: NSSize) {
        let diameter = size.width.min(size.height);
        let line = (diameter * LINE_FRACTION).max(1.0);
        let inset = NSRect::new(
            NSPoint::new(
                f64::midpoint(size.width - diameter, line),
                f64::midpoint(size.height - diameter, line),
            ),
            NSSize::new(diameter - line, diameter - line),
        );
        let path = unsafe { CGPath::with_ellipse_in_rect(inset, ptr::null()) };
        for shape in [&self.track, &self.arc] {
            shape.setFrame(NSRect::new(NSPoint::ZERO, size));
            shape.setPath(Some(&path));
            shape.setLineWidth(line);
        }
    }

    fn turn(&self) {
        let animation =
            CABasicAnimation::animationWithKeyPath(Some(ns_string!("transform.rotation.z")));
        let from = NSNumber::new_f64(0.0);
        let to = NSNumber::new_f64(-std::f64::consts::TAU);
        unsafe {
            animation.setFromValue(Some(&from));
            animation.setToValue(Some(&to));
        }
        let timing =
            unsafe { CAMediaTimingFunction::functionWithName(kCAMediaTimingFunctionLinear) };
        animation.setTimingFunction(Some(&timing));
        animation.setDuration(0.8);
        animation.setRepeatCount(f32::INFINITY);
        animation.setPreferredFrameRateRange(CAFrameRateRange {
            minimum: FRAMES_PER_SECOND,
            maximum: FRAMES_PER_SECOND,
            preferred: FRAMES_PER_SECOND,
        });
        self.arc
            .addAnimation_forKey(&animation, Some(ns_string!("turn")));
    }
}

type ObserverToken = Retained<ProtocolObject<dyn NSObjectProtocol>>;

pub struct MotionObserver {
    observers: Vec<(Retained<NSNotificationCenter>, ObserverToken)>,
}

impl std::fmt::Debug for MotionObserver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MotionObserver")
            .field("observers", &self.observers.len())
            .finish()
    }
}

impl MotionObserver {
    pub fn new(changed: impl Fn() + 'static) -> Self {
        let changed = Rc::new(changed);
        let observe = |center: Retained<NSNotificationCenter>, name: &NSNotificationName| {
            let changed = Rc::clone(&changed);
            let block = RcBlock::new(move |_: NonNull<NSNotification>| changed());
            let queue = NSOperationQueue::mainQueue();
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    None,
                    Some(&queue),
                    &block,
                )
            };
            (center, token)
        };
        let observers = vec![
            observe(NSNotificationCenter::defaultCenter(), unsafe {
                NSWindowDidChangeOcclusionStateNotification
            }),
            observe(
                NSWorkspace::sharedWorkspace().notificationCenter(),
                unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification },
            ),
        ];
        Self { observers }
    }
}

impl Drop for MotionObserver {
    fn drop(&mut self) {
        for (center, token) in &self.observers {
            unsafe {
                let _: () = objc2::msg_send![&**center, removeObserver: &**token];
            }
        }
    }
}

impl Drop for NativeSpinner {
    fn drop(&mut self) {
        self.arc.removeAllAnimations();
        self.view.removeFromSuperview();
    }
}

fn stroke(shape: &CAShapeLayer, color: Rgba) {
    let color = CGColor::new_srgb(
        f64::from(color.r),
        f64::from(color.g),
        f64::from(color.b),
        f64::from(color.a),
    );
    shape.setStrokeColor(Some(&color));
}
