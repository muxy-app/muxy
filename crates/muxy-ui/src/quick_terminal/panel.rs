use gpui::WindowBackgroundAppearance;
use muxy_core::quick_terminal::geometry::Size;
use muxy_core::quick_terminal::limits;
use muxy_core::quick_terminal::presentation::{should_capture_focus, should_restore_focus};
use std::time::Duration;

pub const SHOW_DURATION: Duration = Duration::from_millis(340);
pub const HIDE_DURATION: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AccessibilityPreferences {
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuickTerminalConfiguration {
    pub enabled: bool,
    pub width: i64,
    pub height: i64,
    pub transparency: i64,
    pub blur: i64,
}

impl Default for QuickTerminalConfiguration {
    fn default() -> Self {
        Self {
            enabled: true,
            width: i64::from(limits::DEFAULT_WIDTH),
            height: i64::from(limits::DEFAULT_HEIGHT),
            transparency: i64::from(limits::DEFAULT_TRANSPARENCY),
            blur: i64::from(limits::DEFAULT_BLUR),
        }
    }
}

impl QuickTerminalConfiguration {
    #[must_use]
    pub fn normalized(self) -> Self {
        Self {
            enabled: self.enabled,
            width: self.width.clamp(
                i64::from(*limits::WIDTH.start()),
                i64::from(*limits::WIDTH.end()),
            ),
            height: self.height.clamp(
                i64::from(*limits::HEIGHT.start()),
                i64::from(*limits::HEIGHT.end()),
            ),
            transparency: self.transparency.clamp(
                i64::from(*limits::TRANSPARENCY.start()),
                i64::from(*limits::TRANSPARENCY.end()),
            ),
            blur: self.blur.clamp(
                i64::from(*limits::BLUR.start()),
                i64::from(*limits::BLUR.end()),
            ),
        }
    }

    #[allow(
        clippy::cast_precision_loss,
        reason = "Dimensions are clamped to at most 1200 pixels"
    )]
    pub fn preferred_size(self) -> Size {
        let configuration = self.normalized();
        Size {
            width: configuration.width as f64,
            height: configuration.height as f64,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectiveAppearance {
    pub background: WindowBackgroundAppearance,
    pub tint_alpha_percent: u8,
}

pub fn effective_appearance(
    configuration: QuickTerminalConfiguration,
    accessibility: AccessibilityPreferences,
) -> EffectiveAppearance {
    let configuration = configuration.normalized();
    let forced_opaque = accessibility.reduce_transparency || accessibility.increase_contrast;
    let effective_transparency = if forced_opaque {
        0
    } else {
        configuration.transparency
    };
    let effective_blur = if forced_opaque { 0 } else { configuration.blur };
    let background = if effective_transparency == 0 {
        WindowBackgroundAppearance::Opaque
    } else if effective_blur == 0 {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Blurred
    };
    EffectiveAppearance {
        background,
        tint_alpha_percent: u8::try_from(100 - effective_transparency).unwrap_or(100),
    }
}

pub fn transition_duration(shows_panel: bool, reduce_motion: bool) -> Duration {
    if reduce_motion {
        Duration::ZERO
    } else if shows_panel {
        SHOW_DURATION
    } else {
        HIDE_DURATION
    }
}

pub fn capture_focus(has_snapshot: bool, panel_is_key: bool) -> bool {
    should_capture_focus(has_snapshot, panel_is_key)
}

pub fn restore_focus(requested: bool, panel_is_key: bool) -> bool {
    should_restore_focus(requested, panel_is_key)
}
