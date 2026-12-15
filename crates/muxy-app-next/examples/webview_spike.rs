#[cfg(target_os = "linux")]
use muxy_core::tr;

#[cfg(any(target_os = "linux", target_os = "macos"))]
const PAGE: &str = include_str!("webview_spike/page.html");

#[cfg(target_os = "macos")]
#[path = "webview_spike/macos.rs"]
#[allow(unsafe_code, reason = "Attach WKWebView to Rune's AppKit container")]
mod platform;

#[cfg(target_os = "linux")]
#[path = "webview_spike/linux.rs"]
#[allow(
    unsafe_code,
    reason = "Call the existing GTK and Cairo C bindings on the GTK thread"
)]
mod platform;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> Result<(), String> {
    platform::run()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {}
