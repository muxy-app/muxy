use std::cell::Cell;
use std::fmt;

use gpui::{Bounds, Pixels, WindowId};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSBorderType, NSClipView, NSEventType, NSScrollElasticity, NSScrollView,
    NSScroller, NSScrollerStyle, NSView, NSWindow,
};
use objc2_foundation::{
    NSArgumentDomain, NSDictionary, NSMutableDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize,
    NSString, NSUserDefaults, ns_string,
};

#[derive(Clone, Copy, Debug)]
pub struct ScrollPosition {
    pub revision: u64,
    pub sequence: u64,
    pub from_bottom: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollGeometry {
    pub bounds: Bounds<Pixels>,
    pub content_height: f64,
    pub from_bottom: f64,
    pub line_height: f64,
    pub revision: u64,
    pub dark: bool,
}

struct ScrollState {
    callback: Box<dyn Fn(ScrollPosition)>,
    window: Cell<Option<WindowId>>,
    updating: Cell<bool>,
    revision: Cell<u64>,
    sequence: Cell<u64>,
    document_height: Cell<f64>,
}

impl fmt::Debug for ScrollState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScrollState").finish_non_exhaustive()
    }
}

define_class!(
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[derive(Debug)]
    #[name = "MuxyUIScrollDocument"]
    struct Document;

    unsafe impl NSObjectProtocol for Document {}

    impl Document {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }
    }
);

define_class!(
    #[unsafe(super = NSScrollView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = ScrollState]
    #[derive(Debug)]
    #[name = "MuxyUIScrollView"]
    struct ScrollView;

    unsafe impl NSObjectProtocol for ScrollView {}

    impl ScrollView {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.filter(|view| view.isKindOfClass(NSScroller::class()) && !self.yields(point))
        }

        #[unsafe(method(reflectScrolledClipView:))]
        fn reflected(&self, clip: &NSClipView) {
            unsafe { let _: () = msg_send![super(self), reflectScrolledClipView: clip]; }
            let state = self.ivars();
            if !state.updating.get() {
                state.sequence.set(state.sequence.get().wrapping_add(1));
                (state.callback)(self.position());
            }
        }
    }
);

impl ScrollView {
    fn yields(&self, point: NSPoint) -> bool {
        self.ivars().window.get().is_some_and(|window| {
            unsafe { self.superview() }.is_some_and(|parent| {
                crate::press_area::takes_press(window, crate::appkit::point_in(&parent, point))
            })
        })
    }

    fn position(&self) -> ScrollPosition {
        let bounds = self.contentView().bounds();
        ScrollPosition {
            revision: self.ivars().revision.get(),
            sequence: self.ivars().sequence.get(),
            from_bottom: (self.ivars().document_height.get() - bounds.size.height).max(0.0)
                - bounds.origin.y,
        }
    }
}

#[derive(Debug)]
pub struct NativeScrollView {
    view: Retained<ScrollView>,
    document: Retained<Document>,
    parent: Retained<NSView>,
}

impl NativeScrollView {
    pub fn new(window: &gpui::Window, callback: impl Fn(ScrollPosition) + 'static) -> Option<Self> {
        MainThreadMarker::new()?;
        let native = Self::in_window(crate::appkit::ns_window(window).ok()?, callback)?;
        native.set_window(window.window_handle().window_id());
        Some(native)
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "Accepts the retained window returned by handle lookup"
    )]
    pub fn in_window(
        window: Retained<NSWindow>,
        callback: impl Fn(ScrollPosition) + 'static,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let parent = window.contentView()?;
        let allocated = ScrollView::alloc(mtm).set_ivars(ScrollState {
            callback: Box::new(callback),
            window: Cell::default(),
            updating: Cell::new(true),
            revision: Cell::new(u64::MAX),
            sequence: Cell::new(0),
            document_height: Cell::new(0.0),
        });
        let view: Retained<ScrollView> =
            unsafe { msg_send![super(allocated), initWithFrame: NSRect::ZERO] };
        let allocated = Document::alloc(mtm).set_ivars(());
        let document: Retained<Document> =
            unsafe { msg_send![super(allocated), initWithFrame: NSRect::ZERO] };
        view.setBorderType(NSBorderType::NoBorder);
        view.setDrawsBackground(false);
        view.contentView().setDrawsBackground(false);
        view.setHasVerticalScroller(true);
        view.setHasHorizontalScroller(false);
        view.setAutohidesScrollers(true);
        view.setScrollerStyle(NSScrollerStyle::Overlay);
        view.setHorizontalScrollElasticity(NSScrollElasticity::None);
        view.setVerticalScrollElasticity(NSScrollElasticity::Automatic);
        view.setUsesPredominantAxisScrolling(true);
        view.setDocumentView(Some(&document));
        view.setWantsLayer(true);
        view.setHidden(true);
        parent.addSubview(&view);
        view.ivars().updating.set(false);
        Some(Self {
            view,
            document,
            parent,
        })
    }

    fn set_window(&self, window: WindowId) {
        self.view.ivars().window.set(Some(window));
    }

    pub fn move_to_window(&mut self, window: &gpui::Window) -> Result<(), String> {
        let parent = crate::appkit::ns_window(window)?
            .contentView()
            .ok_or("native window has no content view")?;
        self.set_window(window.window_handle().window_id());
        if std::ptr::eq(Retained::as_ptr(&parent), Retained::as_ptr(&self.parent)) {
            return Ok(());
        }
        let hidden = self.view.isHidden();
        self.view.setHidden(true);
        self.view.removeFromSuperview();
        parent.addSubview(&self.view);
        self.view.setHidden(hidden);
        self.parent = parent;
        Ok(())
    }

    pub fn set_visible(&self, visible: bool) {
        self.view.setHidden(!visible);
    }

    pub fn sync(&self, geometry: ScrollGeometry) {
        let state = self.view.ivars();
        state.updating.set(true);
        let old_offset = self.view.position().from_bottom;
        let old_frame = self.view.frame();
        let old_height = state.document_height.get();
        let frame = crate::appkit::frame_in(&self.parent, geometry.bounds);
        let changed = state.revision.replace(geometry.revision) != geometry.revision;
        self.view.setFrame(frame);
        let appearance = NSAppearance::appearanceNamed(unsafe {
            if geometry.dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        });
        self.view.setAppearance(appearance.as_deref());
        self.view.setVerticalLineScroll(geometry.line_height);
        let content_height = geometry.content_height.max(self.view.contentSize().height);
        state.document_height.set(content_height);
        self.document
            .setFrameSize(NSSize::new(self.view.contentSize().width, content_height));
        if changed || old_frame != frame || (old_height - content_height).abs() > 0.01 {
            let from_bottom = if changed {
                geometry.from_bottom
            } else {
                old_offset
            };
            let maximum = (content_height - self.view.contentSize().height).max(0.0);
            self.view.contentView().scrollToPoint(NSPoint::new(
                0.0,
                (maximum - from_bottom).clamp(0.0, maximum),
            ));
            self.view.reflectScrolledClipView(&self.view.contentView());
        }
        state.updating.set(false);
    }

    #[allow(clippy::cast_possible_truncation)]
    pub fn reserved_width(&self) -> f32 {
        (self.view.frame().size.width - self.view.contentSize().width).max(0.0) as f32
    }

    pub fn forward_wheel(&self) -> Option<ScrollPosition> {
        let event = NSApplication::sharedApplication(self.view.mtm()).currentEvent()?;
        if event.r#type() != NSEventType::ScrollWheel || self.view.isHidden() {
            return None;
        }
        self.view.scrollWheel(&event);
        Some(self.view.position())
    }
}

impl Drop for NativeScrollView {
    fn drop(&mut self) {
        self.view.ivars().updating.set(true);
        self.view.removeFromSuperview();
    }
}

pub fn use_overlay_scrollers() {
    let defaults = NSUserDefaults::standardUserDefaults();
    let domain = unsafe { NSArgumentDomain };
    let current: Option<Retained<NSDictionary<NSString, AnyObject>>> =
        unsafe { msg_send![&*defaults, volatileDomainForName: domain] };
    let arguments = current.map_or_else(NSMutableDictionary::new, |current| {
        NSMutableDictionary::dictionaryWithDictionary(&current)
    });
    arguments.insert(
        ns_string!("AppleShowScrollBars"),
        ns_string!("WhenScrolling"),
    );
    unsafe { defaults.setVolatileDomain_forName(&arguments, domain) };
}
