use super::{
    Settings,
    shortcut_service::{ShortcutBackend, ShortcutBackendFactory, ShortcutState},
};
use muxy_core::quick_terminal::{
    geometry::{Size, collapsed_rect, cutout_rect, panel_frame},
    presentation::{should_capture_focus, should_restore_focus},
};
use objc2::{MainThreadOnly, Message, define_class, msg_send};
#[derive(Clone, Copy)]
pub(super) enum SystemMutation {
    Accessibility,
    KeyboardLayout,
    Screens,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct AccessibilityPreferences {
    pub(super) reduce_motion: bool,
    pub(super) reduce_transparency: bool,
    pub(super) increase_contrast: bool,
}
use crate::tr;
use block2::RcBlock;
use muxy_core::quick_terminal::QuickTerminalShortcut;
use muxy_core::quick_terminal::geometry::{Point, Rect};
use muxy_core::quick_terminal::keys::{COMMAND, CONTROL, OPTION, SHIFT};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions,
    NSApplicationDidChangeScreenParametersNotification, NSAutoresizingMaskOptions, NSColor,
    NSEvent, NSRunningApplication, NSScreen, NSStatusWindowLevel,
    NSTextInputContextKeyboardSelectionDidChangeNotification, NSView, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowCollectionBehavior,
    NSWindowOrderingMode, NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_core_graphics::CGEvent;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSNotificationCenter, NSObjectProtocol,
    NSOperationQueue, NSPoint, NSRect, NSSize,
};
use objc2_quartz_core::{CACornerMask, CALayer, CATransaction, kCACornerCurveContinuous};
use rune::WindowHandle as Window;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;

#[derive(Debug)]
struct SystemObserver {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for SystemObserver {
    fn drop(&mut self) {
        unsafe {
            let _: () = objc2::msg_send![&*self.center, removeObserver: &*self.token];
        }
    }
}

#[derive(Debug)]
pub(super) struct SystemObservers {
    _observers: Vec<SystemObserver>,
}

impl SystemObservers {
    pub(super) fn start(sender: async_channel::Sender<SystemMutation>) -> Self {
        let default_center = NSNotificationCenter::defaultCenter();
        let workspace_center = NSWorkspace::sharedWorkspace().notificationCenter();
        let observers = unsafe {
            vec![
                system_observer(
                    workspace_center,
                    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                    sender.clone(),
                    SystemMutation::Accessibility,
                ),
                system_observer(
                    default_center.clone(),
                    NSTextInputContextKeyboardSelectionDidChangeNotification,
                    sender.clone(),
                    SystemMutation::KeyboardLayout,
                ),
                system_observer(
                    default_center,
                    NSApplicationDidChangeScreenParametersNotification,
                    sender,
                    SystemMutation::Screens,
                ),
            ]
        };
        Self {
            _observers: observers,
        }
    }
}

fn system_observer(
    center: Retained<NSNotificationCenter>,
    name: &objc2_foundation::NSNotificationName,
    sender: async_channel::Sender<SystemMutation>,
    mutation: SystemMutation,
) -> SystemObserver {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = sender.try_send(mutation);
    });
    let queue = NSOperationQueue::mainQueue();
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(&queue), &block)
    };
    SystemObserver { center, token }
}

#[derive(Debug)]
pub(super) struct MacShortcutBackendFactory {
    next_identifier: u32,
}

impl Default for MacShortcutBackendFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl MacShortcutBackendFactory {
    pub(super) fn new() -> Self {
        Self { next_identifier: 1 }
    }

    fn take_identifier(&mut self) -> u32 {
        let identifier = self.next_identifier;
        self.next_identifier = self.next_identifier.wrapping_add(1).max(1);
        identifier
    }
}

impl ShortcutBackendFactory for MacShortcutBackendFactory {
    fn create(&mut self, shortcut: &QuickTerminalShortcut) -> Option<Box<dyn ShortcutBackend>> {
        match shortcut {
            QuickTerminalShortcut::Unassigned => None,
            QuickTerminalShortcut::KeyCombo { .. } => {
                shortcut.registration_identity().map(|identity| {
                    Box::new(CarbonHotKeyBackend::new(identity, self.take_identifier())) as Box<_>
                })
            }
        }
    }
}

pub(super) fn resolve_key(virtual_key_code: u16) -> Option<String> {
    if virtual_key_code > 127 {
        return None;
    }
    if let Some(name) = special_key_name(virtual_key_code) {
        return Some(name.to_owned());
    }
    let event = CGEvent::new_keyboard_event(None, virtual_key_code, true)?;
    let event = NSEvent::eventWithCGEvent(&event)?;
    let key = event.charactersIgnoringModifiers()?.to_string();
    let key = muxy_core::quick_terminal::keys::canonical_key(&key);
    (!key.is_empty()).then_some(key)
}

fn special_key_name(virtual_key_code: u16) -> Option<&'static str> {
    match virtual_key_code {
        36 | 76 => Some("return"),
        48 => Some("tab"),
        49 => Some("space"),
        123 => Some("leftarrow"),
        124 => Some("rightarrow"),
        125 => Some("downarrow"),
        126 => Some("uparrow"),
        _ => None,
    }
}

#[derive(Debug)]
struct FocusSnapshot {
    window: Option<Retained<NSWindow>>,
    application: Option<Retained<NSRunningApplication>>,
}

define_class!(
    #[unsafe(super(NSVisualEffectView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MuxyQuickBlur"]
    #[derive(Debug)]
    struct QuickBlur;

    impl QuickBlur {
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let _: () = unsafe { msg_send![super(self), updateLayer] };
            if let Some(layer) = self.layer() {
                remove_tint(&layer);
            }
        }
    }
);

fn remove_tint(layer: &CALayer) {
    layer.setBackgroundColor(None);
    if layer.class().name().to_bytes() == b"CAChameleonLayer" {
        layer.setHidden(true);
        return;
    }
    if let Some(filters) = layer.filters() {
        let retained: Vec<_> = filters
            .iter()
            .filter(|filter| {
                let description: Retained<objc2_foundation::NSString> =
                    unsafe { msg_send![&**filter, description] };
                !description.to_string().contains("Saturat")
            })
            .collect();
        if retained.len() != filters.len() {
            unsafe { layer.setFilters(Some(&NSArray::from_retained_slice(&retained))) };
        }
    }
    if let Some(children) = unsafe { layer.sublayers() } {
        for child in &children {
            remove_tint(&child);
        }
    }
}

impl QuickBlur {
    fn install(host: &NSView) -> Retained<Self> {
        let view: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(host.mtm()).set_ivars(())), initWithFrame: host.bounds()]
        };
        view.setMaterial(NSVisualEffectMaterial::Selection);
        view.setState(NSVisualEffectState::Active);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view.setHidden(true);
        host.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
        view
    }
}

#[derive(Debug)]
pub(super) struct PanelAdapter {
    window: Retained<NSWindow>,
    mask_host: Retained<NSView>,
    blur: Retained<QuickBlur>,
    reveal_mask: Retained<CALayer>,
    target_frame: Option<NSRect>,
    collapsed_mask_frame: Option<NSRect>,
    collapsed_mask_radius: f64,
    focus_snapshot: Option<FocusSnapshot>,
}

impl PanelAdapter {
    pub(super) fn configure(window: &Window) -> Result<Self, String> {
        MainThreadMarker::new().ok_or_else(|| {
            tr!("Quick Terminal panel must be configured on the main thread").into_owned()
        })?;
        let view = window
            .with_raw_handle(|h| {
                let raw_window_handle::RawWindowHandle::AppKit(raw) = h.as_raw() else {
                    return None;
                };
                Some(unsafe { raw.ns_view.cast::<NSView>().as_ref() }.retain())
            })?
            .ok_or_else(|| tr!("Expected AppKit panel").into_owned())?;
        let native_window = view
            .window()
            .ok_or_else(|| tr!("Quick Terminal view is detached").into_owned())?;
        native_window.setCollectionBehavior(collection_behavior(false));
        native_window.setHidesOnDeactivate(false);
        native_window.setMovable(false);
        native_window.setOpaque(false);
        native_window.setBackgroundColor(Some(&NSColor::clearColor()));
        native_window.setHasShadow(true);
        native_window.setExcludedFromWindowsMenu(true);
        let _: () = unsafe { objc2::msg_send![&native_window, setFloatingPanel: true] };
        native_window.setLevel(NSStatusWindowLevel);
        native_window.makeFirstResponder(Some(&view));
        let mask_host = unsafe { view.superview() }.unwrap_or(view);
        mask_host.setWantsLayer(true);
        let layer = mask_host.layer().ok_or_else(|| {
            tr!("Rune Quick Terminal content view has no Core Animation layer").into_owned()
        })?;
        let reveal_mask = CALayer::layer();
        reveal_mask.setBackgroundColor(Some(&NSColor::whiteColor().CGColor()));
        reveal_mask.setCornerCurve(unsafe { kCACornerCurveContinuous });
        reveal_mask.setMaskedCorners(all_mask_corners());
        set_mask_frame(
            &reveal_mask,
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
            14.0,
            false,
            std::time::Duration::ZERO,
        );
        unsafe {
            layer.setMask(Some(&reveal_mask));
        }
        Ok(Self {
            window: native_window,
            blur: QuickBlur::install(&mask_host),
            mask_host,
            reveal_mask,
            target_frame: None,
            collapsed_mask_frame: None,
            collapsed_mask_radius: 14.0,
            focus_snapshot: None,
        })
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Native screen coordinates convert to Rune pixels after screen clamping"
    )]
    pub(super) fn prepare(
        &mut self,
        configuration: &Settings,
        window: &Window,
    ) -> Result<(), String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| tr!("Quick Terminal geometry requires the main thread").into_owned())?;
        let prefs = accessibility_preferences();
        self.blur.setHidden(
            configuration.blur == 0 || prefs.reduce_transparency || prefs.increase_contrast,
        );
        let screens = NSScreen::screens(mtm);
        let frames = screens
            .iter()
            .map(|screen| rect_from_ns(screen.frame()))
            .collect::<Vec<_>>();
        let visible_frames = screens
            .iter()
            .map(|screen| rect_from_ns(screen.visibleFrame()))
            .collect::<Vec<_>>();
        let application = NSApplication::sharedApplication(mtm);
        let key_window = application
            .keyWindow()
            .and_then(|window| window.screen())
            .and_then(|screen| screen_index(&screens, &screen));
        let main_window = application
            .mainWindow()
            .and_then(|window| window.screen())
            .and_then(|screen| screen_index(&screens, &screen));
        let main_screen =
            NSScreen::mainScreen(mtm).and_then(|screen| screen_index(&screens, &screen));
        let mouse = NSEvent::mouseLocation();
        let selected_index = muxy_core::quick_terminal::geometry::preferred_screen_index(
            Point {
                x: mouse.x,
                y: mouse.y,
            },
            &frames,
            key_window,
            main_window,
            main_screen,
        )
        .ok_or_else(|| tr!("no display is available for Quick Terminal").to_string())?;
        if selected_index >= screens.len() {
            return Err(tr!("selected Quick Terminal display disappeared").to_string());
        }
        let selected = screens.objectAtIndex(selected_index);
        let insets = selected.safeAreaInsets();
        let left = selected.auxiliaryTopLeftArea().size.width;
        let right = selected.auxiliaryTopRightArea().size.width;
        let frame = panel_frame(
            frames[selected_index],
            visible_frames[selected_index],
            Size {
                width: f64::from(configuration.width),
                height: f64::from(configuration.height),
            },
        );
        let screen = frames[selected_index];
        let collapsed_cutout = (insets.top > 0.
            && (frame.origin.y + frame.size.height - screen.origin.y - screen.size.height).abs()
                < f64::EPSILON)
            .then(|| cutout_rect(screen, insets.top, Some(left), Some(right)))
            .flatten()
            .map(|cutout| collapsed_rect(cutout, frame));
        let (collapsed, collapsed_radius) = collapsed_cutout.map_or_else(
            || {
                let width = frame.size.width.min(180.0);
                (
                    Rect::new(
                        (frame.size.width - width) / 2.0,
                        (frame.size.height - 34.0).max(0.0),
                        width,
                        frame.size.height.min(34.0),
                    ),
                    14.0,
                )
            },
            |collapsed| {
                let radius = 12.0_f64.min(collapsed.size.height / 2.0);
                (collapsed, radius)
            },
        );
        let target_frame = rect_to_ns(frame);
        self.target_frame = Some(target_frame);
        self.collapsed_mask_frame = Some(rect_to_ns(collapsed));
        self.collapsed_mask_radius = collapsed_radius;
        window.resize_instant((frame.size.width as f32, frame.size.height as f32));
        self.apply_target_origin();
        if !self.window.isVisible() {
            set_mask_frame(
                &self.reveal_mask,
                rect_to_ns(collapsed),
                collapsed_radius,
                false,
                std::time::Duration::ZERO,
            );
        }
        Ok(())
    }

    pub(super) fn sync_bounds(&self, revealed: bool) {
        self.apply_target_origin();
        if sync_reveal_mask(&self.reveal_mask, self.mask_host.bounds(), revealed) {
            self.window.invalidateShadow();
        }
    }

    fn apply_target_origin(&self) {
        if let Some(frame) = self.target_frame {
            self.window.setFrameOrigin(frame.origin);
        }
    }

    pub(super) fn show(&mut self, duration: std::time::Duration) {
        if should_capture_focus(self.focus_snapshot.is_some(), self.window.isKeyWindow()) {
            self.focus_snapshot = FocusSnapshot::capture(&self.window);
        }
        if !self.window.isVisible()
            && let Some(frame) = self.collapsed_mask_frame
        {
            set_mask_frame(
                &self.reveal_mask,
                frame,
                self.collapsed_mask_radius,
                false,
                std::time::Duration::ZERO,
            );
            CATransaction::flush();
        }
        self.window.orderFrontRegardless();
        self.window.makeKeyAndOrderFront(None);
        self.mask_host.layoutSubtreeIfNeeded();
        self.mask_host.displayIfNeeded();
        CATransaction::flush();
        if self.target_frame.is_some() {
            self.reveal_mask.setMaskedCorners(all_mask_corners());
            set_mask_frame(
                &self.reveal_mask,
                self.mask_host.bounds(),
                20.0,
                true,
                duration,
            );
            self.window.invalidateShadow();
        }
    }

    pub(super) fn begin_hide(&self, duration: std::time::Duration) {
        if let Some(frame) = self.collapsed_mask_frame {
            set_mask_frame(
                &self.reveal_mask,
                frame,
                self.collapsed_mask_radius,
                false,
                duration,
            );
        }
    }

    pub(super) fn finish_hide(&mut self, restores_focus: bool) {
        let should_restore = should_restore_focus(restores_focus, self.window.isKeyWindow());
        self.window.orderOut(None);
        self.reveal_mask.setMaskedCorners(all_mask_corners());
        if should_restore {
            if let Some(snapshot) = self.focus_snapshot.take() {
                snapshot.restore();
            }
        } else {
            self.focus_snapshot = None;
        }
    }

    pub(super) fn forget_previous_focus(&mut self) {
        self.focus_snapshot = None;
    }

    pub(super) fn set_pinned(&self, pinned: bool) {
        self.window
            .setCollectionBehavior(collection_behavior(pinned));
    }

    #[allow(clippy::unused_self, reason = "Shared panel backend interface")]
    pub(super) fn is_active(&self, active: bool) -> bool {
        active
    }
}

impl FocusSnapshot {
    fn capture(panel: &NSWindow) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let application = NSApplication::sharedApplication(mtm);
        let window = application
            .keyWindow()
            .filter(|window| !std::ptr::eq(&raw const **window, panel));
        Some(Self {
            window,
            application: NSWorkspace::sharedWorkspace().frontmostApplication(),
        })
    }

    fn restore(self) {
        let Some(application) = self
            .application
            .filter(|application| !application.isTerminated())
        else {
            return;
        };
        if u32::try_from(application.processIdentifier()).ok() == Some(std::process::id()) {
            if let Some(window) = self.window.filter(|window| window.isVisible()) {
                window.makeKeyAndOrderFront(None);
            }
        } else {
            application.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }
}

pub(super) fn accessibility_preferences() -> AccessibilityPreferences {
    let workspace = NSWorkspace::sharedWorkspace();
    AccessibilityPreferences {
        reduce_motion: workspace.accessibilityDisplayShouldReduceMotion(),
        reduce_transparency: workspace.accessibilityDisplayShouldReduceTransparency(),
        increase_contrast: workspace.accessibilityDisplayShouldIncreaseContrast(),
    }
}

fn collection_behavior(pinned: bool) -> NSWindowCollectionBehavior {
    let spaces = if pinned {
        NSWindowCollectionBehavior::CanJoinAllSpaces
    } else {
        NSWindowCollectionBehavior::MoveToActiveSpace
    };
    spaces
        | NSWindowCollectionBehavior::CanJoinAllApplications
        | NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::IgnoresCycle
}

fn screen_index(screens: &NSArray<NSScreen>, candidate: &NSScreen) -> Option<usize> {
    screens
        .iter()
        .position(|screen| std::ptr::eq(&raw const *screen, candidate))
}

fn rect_from_ns(rect: NSRect) -> Rect {
    Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}

fn rect_to_ns(rect: Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(rect.origin.x, rect.origin.y),
        NSSize::new(rect.size.width, rect.size.height),
    )
}

fn all_mask_corners() -> CACornerMask {
    CACornerMask::LayerMinXMinYCorner
        | CACornerMask::LayerMaxXMinYCorner
        | CACornerMask::LayerMinXMaxYCorner
        | CACornerMask::LayerMaxXMaxYCorner
}

fn sync_reveal_mask(layer: &CALayer, bounds: NSRect, revealed: bool) -> bool {
    if !revealed || layer.frame() == bounds {
        return false;
    }
    set_mask_frame(layer, bounds, 20.0, true, std::time::Duration::ZERO);
    true
}

fn set_mask_frame(
    layer: &CALayer,
    frame: NSRect,
    corner_radius: f64,
    visible: bool,
    duration: std::time::Duration,
) {
    CATransaction::begin();
    CATransaction::setDisableActions(duration.is_zero());
    CATransaction::setAnimationDuration(duration.as_secs_f64());
    layer.setFrame(frame);
    layer.setCornerRadius(corner_radius);
    layer.setOpacity(if visible { 1.0 } else { 0.0 });
    CATransaction::commit();
}

struct CarbonHotKeyBackend {
    identity: muxy_core::quick_terminal::RegistrationIdentity,
    identifier: u32,
    event_handler: EventHandlerRef,
    hot_key: EventHotKeyRef,
    trigger: Option<Rc<dyn Fn()>>,
}

impl CarbonHotKeyBackend {
    fn new(identity: muxy_core::quick_terminal::RegistrationIdentity, identifier: u32) -> Self {
        Self {
            identity,
            identifier,
            event_handler: std::ptr::null_mut(),
            hot_key: std::ptr::null_mut(),
            trigger: None,
        }
    }

    fn handle(&self, signature: u32, identifier: u32) -> i32 {
        if signature != CARBON_SIGNATURE || identifier != self.identifier {
            return EVENT_NOT_HANDLED;
        }
        if let Some(trigger) = &self.trigger {
            trigger();
        }
        0
    }
}

impl ShortcutBackend for CarbonHotKeyBackend {
    fn start(&mut self, trigger: Rc<dyn Fn()>) -> Result<(), String> {
        if !self.hot_key.is_null() {
            return Ok(());
        }
        let event_type = EventTypeSpec {
            event_class: fourcc(*b"keyb"),
            event_kind: 5,
        };
        let target = unsafe { get_application_event_target() };
        let pointer = std::ptr::from_mut(self).cast::<c_void>();
        let mut event_handler = std::ptr::null_mut();
        let status = unsafe {
            install_event_handler(
                target,
                Some(carbon_event_handler),
                1,
                &raw const event_type,
                pointer,
                &raw mut event_handler,
            )
        };
        if status != 0 {
            return Err(tr!("failed to install Carbon event handler (%lld)", status).to_string());
        }
        let hot_key_id = EventHotKeyId {
            signature: CARBON_SIGNATURE,
            id: self.identifier,
        };
        let mut hot_key = std::ptr::null_mut();
        let status = unsafe {
            register_event_hot_key(
                u32::from(self.identity.virtual_key_code),
                carbon_modifiers(self.identity.modifiers),
                hot_key_id,
                target,
                0,
                &raw mut hot_key,
            )
        };
        if status != 0 {
            unsafe { remove_event_handler(event_handler) };
            return Err(tr!("failed to register Carbon hotkey (%lld)", status).to_string());
        }
        self.event_handler = event_handler;
        self.hot_key = hot_key;
        self.trigger = Some(trigger);
        Ok(())
    }

    fn stop(&mut self) {
        if !self.hot_key.is_null() {
            unsafe { unregister_event_hot_key(self.hot_key) };
        }
        if !self.event_handler.is_null() {
            unsafe { remove_event_handler(self.event_handler) };
        }
        self.hot_key = std::ptr::null_mut();
        self.event_handler = std::ptr::null_mut();
        self.trigger = None;
    }

    fn state(&self) -> ShortcutState {
        if self.hot_key.is_null() {
            ShortcutState::Stopped
        } else {
            ShortcutState::Registered
        }
    }
}

impl Drop for CarbonHotKeyBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

fn carbon_modifiers(modifiers: u64) -> u32 {
    let mut carbon = 0;
    if modifiers & COMMAND != 0 {
        carbon |= 1 << 8;
    }
    if modifiers & SHIFT != 0 {
        carbon |= 1 << 9;
    }
    if modifiers & OPTION != 0 {
        carbon |= 1 << 11;
    }
    if modifiers & CONTROL != 0 {
        carbon |= 1 << 12;
    }
    carbon
}

const fn fourcc(bytes: [u8; 4]) -> u32 {
    u32::from_be_bytes(bytes)
}

const CARBON_SIGNATURE: u32 = fourcc(*b"MXNT");
const EVENT_NOT_HANDLED: i32 = -9874;

#[repr(C)]
struct OpaqueEventTarget {
    _private: [u8; 0],
}

#[repr(C)]
struct OpaqueEventHandler {
    _private: [u8; 0],
}

#[repr(C)]
struct OpaqueEventHandlerCall {
    _private: [u8; 0],
}

#[repr(C)]
struct OpaqueEvent {
    _private: [u8; 0],
}

#[repr(C)]
struct OpaqueEventHotKey {
    _private: [u8; 0],
}

type EventTargetRef = *mut OpaqueEventTarget;
type EventHandlerRef = *mut OpaqueEventHandler;
type EventHandlerCallRef = *mut OpaqueEventHandlerCall;
type EventRef = *mut OpaqueEvent;
type EventHotKeyRef = *mut OpaqueEventHotKey;
type EventHandler = unsafe extern "C-unwind" fn(EventHandlerCallRef, EventRef, *mut c_void) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

unsafe extern "C-unwind" fn carbon_event_handler(
    _call: EventHandlerCallRef,
    event: EventRef,
    user_data: *mut c_void,
) -> i32 {
    let Some(mut backend) = NonNull::new(user_data.cast::<CarbonHotKeyBackend>()) else {
        return EVENT_NOT_HANDLED;
    };
    if event.is_null() {
        return EVENT_NOT_HANDLED;
    }
    let mut hot_key_id = EventHotKeyId {
        signature: 0,
        id: 0,
    };
    let status = unsafe {
        get_event_parameter(
            event,
            fourcc(*b"----"),
            fourcc(*b"hkid"),
            std::ptr::null_mut(),
            size_of::<EventHotKeyId>(),
            std::ptr::null_mut(),
            std::ptr::from_mut(&mut hot_key_id).cast::<c_void>(),
        )
    };
    if status != 0 {
        return EVENT_NOT_HANDLED;
    }
    unsafe { backend.as_mut() }.handle(hot_key_id.signature, hot_key_id.id)
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C-unwind" {
    #[link_name = "GetApplicationEventTarget"]
    fn get_application_event_target() -> EventTargetRef;
    #[link_name = "InstallEventHandler"]
    fn install_event_handler(
        target: EventTargetRef,
        handler: Option<EventHandler>,
        event_type_count: usize,
        event_types: *const EventTypeSpec,
        user_data: *mut c_void,
        event_handler: *mut EventHandlerRef,
    ) -> i32;
    #[link_name = "RemoveEventHandler"]
    fn remove_event_handler(event_handler: EventHandlerRef) -> i32;
    #[link_name = "GetEventParameter"]
    fn get_event_parameter(
        event: EventRef,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        buffer_size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> i32;
    #[link_name = "RegisterEventHotKey"]
    fn register_event_hot_key(
        key_code: u32,
        modifiers: u32,
        identifier: EventHotKeyId,
        target: EventTargetRef,
        options: u32,
        hot_key: *mut EventHotKeyRef,
    ) -> i32;
    #[link_name = "UnregisterEventHotKey"]
    fn unregister_event_hot_key(hot_key: EventHotKeyRef) -> i32;
}

#[cfg(test)]
mod tests {
    use super::collection_behavior;
    use objc2_app_kit::NSWindowCollectionBehavior;

    #[test]
    fn pinned_panel_joins_every_space_instead_of_moving_to_the_active_one() {
        let pinned = collection_behavior(true);
        assert!(pinned.contains(NSWindowCollectionBehavior::CanJoinAllSpaces));
        assert!(!pinned.contains(NSWindowCollectionBehavior::MoveToActiveSpace));
        let unpinned = collection_behavior(false);
        assert!(unpinned.contains(NSWindowCollectionBehavior::MoveToActiveSpace));
        assert!(!unpinned.contains(NSWindowCollectionBehavior::CanJoinAllSpaces));
    }
}
