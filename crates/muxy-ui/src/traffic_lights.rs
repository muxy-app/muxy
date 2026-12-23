use std::sync::OnceLock;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSWindow, NSWindowButton, NSWindowStyleMask};

const DEFAULT_HEIGHT: f32 = 14.0;

#[allow(
    clippy::cast_possible_truncation,
    reason = "Window buttons are a few points high"
)]
pub fn button_height() -> f32 {
    static HEIGHT: OnceLock<f32> = OnceLock::new();
    if let Some(height) = HEIGHT.get() {
        return *height;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return DEFAULT_HEIGHT;
    };
    *HEIGHT.get_or_init(|| {
        NSWindow::standardWindowButton_forStyleMask(
            NSWindowButton::CloseButton,
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable
                | NSWindowStyleMask::FullSizeContentView,
            mtm,
        )
        .map(|button| button.frame().size.height as f32)
        .filter(|height| *height > 0.0)
        .unwrap_or(DEFAULT_HEIGHT)
    })
}
