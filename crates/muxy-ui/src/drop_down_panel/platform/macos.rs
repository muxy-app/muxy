use crate::drop_down_panel::geometry::{
    Point, Rect, collapsed_rect, cutout_rect, detached_frame, panel_frame, preferred_screen_index,
};
use crate::drop_down_panel::keys::{COMMAND, CONTROL, KeyCombo, OPTION, SHIFT, canonical_key};
use crate::drop_down_panel::platform::{PanelFailure, SystemMutation};
use crate::drop_down_panel::presentation::{should_capture_focus, should_restore_focus};
use crate::drop_down_panel::shortcut::RegistrationIdentity;
use crate::drop_down_panel::shortcut_service::{
    ShortcutBackend, ShortcutBackendFactory, ShortcutState,
};
use crate::drop_down_panel::{
    AccessibilityPreferences, DropDownPanelConfiguration, DropDownPanelShortcut, PanelPlacement,
    ShortcutRecordingEvent, panel_name,
};
use crate::{ServiceError, Support, tr};
use block2::RcBlock;
use gpui::{Window, px, size};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions,
    NSApplicationDidChangeScreenParametersNotification, NSColor, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSRunningApplication, NSScreen, NSStatusWindowLevel,
    NSTextInputContextKeyboardSelectionDidChangeNotification, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_core_graphics::CGEvent;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSNotificationCenter, NSObjectProtocol,
    NSOperationQueue, NSPoint, NSRect, NSSize,
};
use objc2_quartz_core::{CACornerMask, CALayer, CATransaction, kCACornerCurveContinuous};
use std::cell::Cell;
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

pub const CAPABILITY: Support<PanelFailure> = Ok(());

#[derive(Debug)]
pub struct SystemObservers {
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
    fn create(&mut self, shortcut: &DropDownPanelShortcut) -> Option<Box<dyn ShortcutBackend>> {
        match shortcut {
            DropDownPanelShortcut::Unassigned => None,
            DropDownPanelShortcut::KeyCombo { .. } => {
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
    let key = canonical_key(&key);
    (!key.is_empty()).then_some(key)
}

#[derive(Debug)]
pub struct ShortcutRecorder {
    monitor: Option<Retained<AnyObject>>,
}

impl ShortcutRecorder {
    pub fn start(
        sender: async_channel::Sender<ShortcutRecordingEvent>,
    ) -> Result<Self, ServiceError> {
        let block = RcBlock::new(move |event_pointer: NonNull<NSEvent>| -> *mut NSEvent {
            let event = unsafe { event_pointer.as_ref() };
            let virtual_key_code = event.keyCode();
            if virtual_key_code == 53 {
                let _ = sender.try_send(ShortcutRecordingEvent::Cancelled);
                return std::ptr::null_mut();
            }
            let flags = NSEventModifierFlags(
                event.modifierFlags().0 & NSEventModifierFlags::DeviceIndependentFlagsMask.0,
            );
            let mut modifiers = 0;
            if flags.contains(NSEventModifierFlags::Control) {
                modifiers |= CONTROL;
            }
            if flags.contains(NSEventModifierFlags::Option) {
                modifiers |= OPTION;
            }
            if flags.contains(NSEventModifierFlags::Shift) {
                modifiers |= SHIFT;
            }
            if flags.contains(NSEventModifierFlags::Command) {
                modifiers |= COMMAND;
            }
            let Some(key) = resolve_key(virtual_key_code) else {
                let _ = sender.try_send(ShortcutRecordingEvent::Rejected(
                    tr!("Unsupported physical key").to_string(),
                ));
                return std::ptr::null_mut();
            };
            let combo = KeyCombo::new(&key, modifiers);
            if !combo.is_supported_shortcut() {
                let _ = sender.try_send(ShortcutRecordingEvent::Rejected(
                    tr!("Use Command, Control, or Option with a supported key").to_string(),
                ));
                return std::ptr::null_mut();
            }
            let _ = sender.try_send(ShortcutRecordingEvent::Captured(
                DropDownPanelShortcut::KeyCombo {
                    key_combo: combo,
                    virtual_key_code,
                },
            ));
            std::ptr::null_mut()
        });
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
        }
        .ok_or_else(|| tr!("failed to install %@ shortcut recorder", panel_name()).to_string())?;
        Ok(Self {
            monitor: Some(monitor),
        })
    }
}

impl Drop for ShortcutRecorder {
    fn drop(&mut self) {
        if let Some(monitor) = self.monitor.take() {
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }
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

#[derive(Debug)]
pub(super) struct PanelAdapter {
    window: Retained<NSWindow>,
    mask_host: Retained<NSView>,
    reveal_mask: Retained<CALayer>,
    target_frame: Option<NSRect>,
    detached: bool,
    applied_size: Cell<Option<(u16, u16)>>,
    collapsed_mask_frame: Option<NSRect>,
    collapsed_mask_radius: f64,
    focus_snapshot: Option<FocusSnapshot>,
}

impl PanelAdapter {
    pub(super) fn configure(window: &Window) -> Result<Self, ServiceError<PanelFailure>> {
        let name = panel_name();
        MainThreadMarker::new()
            .ok_or_else(|| format!("{name} panel must be configured on the main thread"))?;
        let view = crate::appkit::gpui_view(window).map_err(|error| match error.as_str() {
            "expected AppKit window" => {
                format!("GPUI {name} window is not backed by AppKit")
            }
            "missing native view" => format!("GPUI {name} view is unavailable"),
            _ => format!("GPUI did not provide a native panel handle: {error}"),
        })?;
        let native_window = view
            .window()
            .ok_or_else(|| format!("GPUI {name} view is detached"))?;
        native_window.setStyleMask(NSWindowStyleMask::NonactivatingPanel);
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
        let mask_host = unsafe { view.superview() }
            .ok_or_else(|| format!("GPUI {name} content view is detached"))?;
        mask_host.setWantsLayer(true);
        let layer = mask_host
            .layer()
            .ok_or_else(|| format!("GPUI {name} content view has no Core Animation layer"))?;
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
            mask_host,
            reveal_mask,
            target_frame: None,
            detached: false,
            applied_size: Cell::new(None),
            collapsed_mask_frame: None,
            collapsed_mask_radius: 14.0,
            focus_snapshot: None,
        })
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Native screen coordinates convert to GPUI pixels after screen clamping"
    )]
    pub(super) fn prepare(
        &mut self,
        configuration: DropDownPanelConfiguration,
        window: &mut Window,
    ) -> Result<(), String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| format!("{} geometry requires the main thread", panel_name()))?;
        let screens = NSScreen::screens(mtm);
        let frames = screens
            .iter()
            .map(|screen| rect_from_ns(screen.frame()))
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
        let selected_index = preferred_screen_index(
            Point {
                x: mouse.x,
                y: mouse.y,
            },
            &frames,
            key_window,
            main_window,
            main_screen,
        )
        .ok_or_else(|| tr!("no display is available for %@", panel_name()).to_string())?;
        if selected_index >= screens.len() {
            return Err(tr!("selected %@ display disappeared", panel_name()).to_string());
        }
        let selected = screens.objectAtIndex(selected_index);
        let screen = frames[selected_index];
        let anchored = panel_frame(
            screen,
            rect_from_ns(selected.visibleFrame()),
            configuration.preferred_size(),
        );
        let placed = self.detached_target(configuration, &screens);
        self.applied_size
            .set(Some((configuration.width, configuration.height)));
        self.set_detached(placed.is_some(), configuration, &screens);
        let frame = placed.unwrap_or(anchored);
        let panel_top = frame.origin.y + frame.size.height;
        let screen_top = screen.origin.y + screen.size.height;
        let collapsed_cutout = if placed.is_none() && (panel_top - screen_top).abs() < f64::EPSILON
        {
            cutout_rect(
                screen,
                selected.safeAreaInsets().top,
                Some(selected.auxiliaryTopLeftArea().size.width),
                Some(selected.auxiliaryTopRightArea().size.width),
            )
            .map(|cutout| collapsed_rect(cutout, frame))
        } else {
            None
        };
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
        let target_size = size(px(frame.size.width as f32), px(frame.size.height as f32));
        if window.viewport_size() != target_size {
            window.resize(target_size);
        }
        self.place_origin(placed.is_some(), frame);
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

    fn detached_target(
        &self,
        configuration: DropDownPanelConfiguration,
        screens: &NSArray<NSScreen>,
    ) -> Option<Rect> {
        let (x, y) = configuration.origin?;
        let visible_frames = screens
            .iter()
            .map(|screen| rect_from_ns(screen.visibleFrame()))
            .collect::<Vec<_>>();
        let current = rect_from_ns(self.window.frame());
        let configured = configuration.preferred_size();
        let resized = self.applied_size.get() != Some((configuration.width, configuration.height));
        let (origin, size) = if !(self.detached && self.window.isVisible()) {
            (
                Point {
                    x: f64::from(x),
                    y: f64::from(y),
                },
                configured,
            )
        } else if resized {
            (
                Point {
                    x: current.origin.x,
                    y: current.origin.y + current.size.height - configured.height,
                },
                configured,
            )
        } else {
            (current.origin, current.size)
        };
        detached_frame(&visible_frames, origin, size)
    }

    fn set_detached(
        &mut self,
        detached: bool,
        configuration: DropDownPanelConfiguration,
        screens: &NSArray<NSScreen>,
    ) {
        self.detached = detached;
        let mut style = NSWindowStyleMask::NonactivatingPanel;
        if detached {
            style |= NSWindowStyleMask::Resizable;
        }
        if self.window.styleMask() != style {
            self.window.setStyleMask(style);
        }
        let (minimum, maximum) = if detached {
            (
                NSSize::new(
                    f64::from(configuration.min_size.0),
                    f64::from(configuration.min_size.1),
                ),
                largest_visible_size(screens),
            )
        } else {
            (NSSize::new(0.0, 0.0), NSSize::new(f64::MAX, f64::MAX))
        };
        self.window.setMinSize(minimum);
        self.window.setMaxSize(maximum);
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Panel geometry is clamped to screen and limit ranges before conversion"
    )]
    pub(super) fn placement(&self) -> PanelPlacement {
        let frame = rect_from_ns(self.window.frame());
        PanelPlacement {
            x: frame.origin.x.round() as i32,
            y: frame.origin.y.round() as i32,
            width: frame.size.width.round().max(0.0) as u16,
            height: frame.size.height.round().max(0.0) as u16,
        }
    }

    pub(super) fn is_detached(&self) -> bool {
        self.detached
    }

    pub(super) fn begin_drag(&self) {
        if !self.detached {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if let Some(event) = NSApplication::sharedApplication(mtm).currentEvent()
            && event.r#type() == NSEventType::LeftMouseDown
        {
            self.window.performWindowDragWithEvent(&event);
        }
    }

    pub(super) fn sync_bounds(&self, revealed: bool) {
        if self.detached {
            if self.window.isVisible() {
                let placement = self.placement();
                self.applied_size
                    .set(Some((placement.width, placement.height)));
            }
        } else {
            self.apply_target_origin();
        }
        if sync_reveal_mask(&self.reveal_mask, self.mask_host.bounds(), revealed) {
            self.window.invalidateShadow();
        }
    }

    fn place_origin(&self, detached: bool, frame: Rect) {
        if detached {
            let held_top = frame.origin.y + frame.size.height;
            self.window.setFrameOrigin(NSPoint::new(
                frame.origin.x,
                held_top - self.window.frame().size.height,
            ));
        } else {
            self.apply_target_origin();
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

fn largest_visible_size(screens: &NSArray<NSScreen>) -> NSSize {
    screens
        .iter()
        .map(|screen| screen.visibleFrame().size)
        .fold(NSSize::new(0.0, 0.0), |largest, size| {
            NSSize::new(
                largest.width.max(size.width),
                largest.height.max(size.height),
            )
        })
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
    identity: RegistrationIdentity,
    identifier: u32,
    event_handler: EventHandlerRef,
    hot_key: EventHotKeyRef,
    trigger: Option<Rc<dyn Fn()>>,
}

impl CarbonHotKeyBackend {
    fn new(identity: RegistrationIdentity, identifier: u32) -> Self {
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
