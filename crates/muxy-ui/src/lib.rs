pub mod accessibility;
pub mod activity;
#[cfg(target_os = "macos")]
pub mod app_icon;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) mod appkit;
pub mod assets;
pub mod bars;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod bitmap;
pub mod color;
pub mod command_palette;
pub mod components;
pub mod composer;
pub mod controls;
#[cfg(target_os = "linux")]
mod dbus;
#[cfg_attr(not(target_os = "macos"), path = "dialog/portable.rs")]
pub mod dialog;
#[path = "dialog/types.rs"]
mod dialog_types;
pub mod drag;
mod drawing;
pub use drawing::{DrawingContext, Gradient, Segment, Shadow};
mod element;
pub mod empty_state;
pub mod field;
mod fills;
pub mod find;
mod fit;
mod unseen;
pub use fit::fit;
pub use unseen::unseen;
pub mod floating;
pub mod font;
pub mod form;
pub mod grouped_list;
#[cfg(target_os = "linux")]
mod hex;
pub mod icon;
pub mod identity;
#[cfg(target_os = "macos")]
pub mod keyboard;
pub mod l10n;
pub mod menu;
pub mod menu_bar;
pub mod motion;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub mod native_scroll;
pub mod navigation;
pub mod panel;
pub mod picker;
pub mod popover;
#[cfg(target_os = "macos")]
pub mod press_area;
mod profile;
pub use profile::{RenderPhase, profile};
mod region;
pub mod runtime;
pub mod screen;
pub mod scrollbar;
pub mod services;
pub mod setup;
pub mod shortcuts;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub mod spinner;
mod split;
pub use split::{SplitAxis, SplitPane};
mod stack;
mod style;
mod sync;
pub mod tabs;
pub mod task;
pub mod terminal;
#[cfg(feature = "test-support")]
pub mod testing;
pub mod text_input;
pub mod theme;
pub mod toast;
mod truncation;
pub use truncation::Truncation;
#[cfg(target_os = "macos")]
pub mod traffic_lights;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "Main-thread native sidebar background view")]
pub mod vibrancy;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub mod window_drag;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod worker;

#[allow(unsafe_code)]
pub mod drop_down_panel;

#[cfg(windows)]
#[allow(unsafe_code, reason = "Writing the app's per-user registry keys")]
pub mod registry;

#[allow(
    unsafe_code,
    reason = "Native notification delegate and Objective-C initialization"
)]
pub mod notifications;

#[allow(unsafe_code, reason = "Native clipboard item preservation")]
pub mod pasteboard;

#[allow(unsafe_code, reason = "Main-thread WebKit and native view integration")]
pub mod webview;

#[allow(
    unsafe_code,
    reason = "The browser view is built inside a native container"
)]
pub mod browser;

pub use element::empty;
pub use identity::AppIdentity;
pub use muxy_ui_macros::Action;
#[cfg(feature = "test-support")]
pub use muxy_ui_macros::test;
pub use region::{KeystrokeRecorder, ListOffset, VirtualListState};
pub use runtime::{Color, CursorStyle as Cursor, FontWeight, TextAlign};
pub use stack::{
    Align, Anchor, AnchorPosition, Anchored, Bitmap, CachedRegion, ClickInfo, Corner, Direction,
    Drawing, EdgeEvent, Grid, Identified, Image, ImageFit, Justify, Layer, LiveRegion, Measure,
    PanState, Plain, PressInfo, Responsive, Scroll, ScrollAxis, ScrollInfo, ScrollState,
    SidebarEdge, Spacer, Span, Stack, StackState, StateStyle, TabPlacement, Text, VirtualList,
};
pub use style::{BorderWidth, FontFamily, Length, Paint, Radius, Sides, Space, Style, TextStyle};
pub use theme::Elevation;

#[macro_export]
macro_rules! actions {
    ($namespace:path, [$( $(#[$attr:meta])* $name:ident ),* $(,)?]) => {
        $crate::actions!([$( #[action(namespace = $namespace)] $(#[$attr])* $name ),*]);
    };
    ([$( $(#[$attr:meta])* $name:ident ),* $(,)?]) => {
        $(
            #[derive(
                ::std::clone::Clone,
                ::std::cmp::PartialEq,
                ::std::default::Default,
                ::std::fmt::Debug,
                ::muxy_ui::Action,
            )]
            $(#[$attr])*
            pub struct $name;
        )*
    };
}

pub type Support<E = String> = Result<(), ServiceError<E>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceError<E = String> {
    Unsupported,
    Unavailable(E),
}

impl<E> From<E> for ServiceError<E> {
    fn from(error: E) -> Self {
        Self::Unavailable(error)
    }
}

impl From<&str> for ServiceError {
    fn from(error: &str) -> Self {
        Self::Unavailable(error.to_owned())
    }
}

#[cfg(test)]
extern crate self as muxy_ui;
