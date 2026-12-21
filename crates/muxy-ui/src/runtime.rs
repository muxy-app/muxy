pub use gpui::accesskit::ActionData;
pub use gpui::prelude::FluentBuilder;
pub use gpui::{
    AccessibleAction, Action, AnyElement, AnyView, AnyWindowHandle, App, AppContext, AssetSource,
    AsyncApp, BackgroundExecutor, Bounds, ClipboardEntry, ClipboardItem, Context, Corners,
    CursorStyle, Decorations, DragMoveEvent, Edges, ElementId, Entity, EntityId, EventEmitter,
    ExternalPaths, FocusHandle, Focusable, FontWeight, Global, Hsla as Color, Image, ImageFormat,
    IntoElement, KeyBinding, KeyBindingContextPredicate, KeyContext, KeyDownEvent, KeyUpEvent,
    Keystroke, Menu, MenuItem, Modifiers, ModifiersChangedEvent, MouseButton, NavigationDirection,
    NoAction, OperatingSystem, OsAction, PathPromptOptions, Pixels, Point, Render, RenderImage,
    ResizeEdge, Result, Role, ScrollDelta, ScrollSource, SharedString, Size, Subscription,
    SystemMenuType, Task, TextAlign, Tiling, TitlebarOptions, Toggled, TouchPhase, WeakEntity,
    WeakFocusHandle, Window, WindowAppearance, WindowBackgroundAppearance, WindowBounds,
    WindowControlArea, WindowDecorations, WindowHandle, WindowId, WindowKind, WindowOptions, point,
    px, relative, size,
};
pub use gpui_platform::application;

#[doc(hidden)]
pub use gpui::{MacroActionBuilder, MacroActionData, private};

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use gpui::{ForegroundExecutor, run_test};

#[cfg(feature = "test-support")]
pub use gpui::{
    ClickEvent, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent,
    TestAppContext, VisualTestContext,
};

#[cfg(all(feature = "test-support", target_os = "macos"))]
pub use gpui::HeadlessAppContext;
#[cfg(all(feature = "test-support", target_os = "macos"))]
pub use gpui_platform::current_headless_renderer;

#[cfg(all(feature = "test-support", target_os = "macos"))]
pub fn headless_app(assets: std::sync::Arc<dyn AssetSource>) -> HeadlessAppContext {
    HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new()),
        assets,
        current_headless_renderer,
    )
}
