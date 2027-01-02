use gpui::WindowBackgroundAppearance;
use std::time::Duration;

const SHOW_DURATION: Duration = Duration::from_millis(340);
const HIDE_DURATION: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AccessibilityPreferences {
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DropDownPanelConfiguration {
    pub width: u16,
    pub height: u16,
    pub transparency: u8,
    pub blur: u8,
    pub origin: Option<(i32, i32)>,
    pub min_size: (u16, u16),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
}

#[cfg(target_os = "macos")]
impl DropDownPanelConfiguration {
    pub(super) fn preferred_size(self) -> super::geometry::Size {
        super::geometry::Size {
            width: f64::from(self.width.max(1)),
            height: f64::from(self.height.max(1)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectiveAppearance {
    pub background: WindowBackgroundAppearance,
    pub tint_alpha_percent: u8,
}

pub fn effective_appearance(
    configuration: DropDownPanelConfiguration,
    accessibility: AccessibilityPreferences,
) -> EffectiveAppearance {
    let forced_opaque = accessibility.reduce_transparency || accessibility.increase_contrast;
    let effective_transparency = if forced_opaque {
        0
    } else {
        configuration.transparency
    };
    let background = if effective_transparency == 0 {
        WindowBackgroundAppearance::Opaque
    } else if configuration.blur == 0 {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Blurred
    };
    EffectiveAppearance {
        background,
        tint_alpha_percent: 100_u8.saturating_sub(effective_transparency),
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
