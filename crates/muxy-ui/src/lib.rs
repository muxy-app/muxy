pub mod accessibility;
#[cfg(target_os = "macos")]
pub mod app_icon;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) mod appkit;
pub mod assets;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod bitmap;
pub mod command_palette;
pub mod components;
pub mod controls;
#[cfg(target_os = "linux")]
mod dbus;
#[cfg_attr(not(target_os = "macos"), path = "dialog/portable.rs")]
pub mod dialog;
#[path = "dialog/types.rs"]
mod dialog_types;
pub mod drag;
pub mod field;
pub mod floating;
pub mod font;
pub mod form;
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
pub mod screen;
pub mod scrollbar;
pub mod shortcuts;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub mod spinner;
mod sync;
pub mod task;
pub mod text_input;
pub mod theme;
pub mod toast;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "Main-thread native sidebar background view")]
pub mod vibrancy;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub mod window_drag;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod worker;

#[allow(unsafe_code)]
pub mod quick_terminal;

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

pub use identity::AppIdentity;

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
fn bind_test_keys(cx: &mut gpui::App) {
    let mut registry = shortcuts::Registry::new(&muxy_core::shortcuts::Defaults, cx);
    text_input::register_shortcuts(&mut registry);
    picker::register_shortcuts(&mut registry);
    let bindings = registry.into_bindings();
    cx.bind_keys(bindings);
}
