#[cfg(target_os = "macos")]
mod geometry;
pub mod keys;
mod panel;
pub mod platform;
mod presentation;
mod shortcut;
pub mod shortcut_service;

use async_channel::Receiver;

pub use panel::{
    AccessibilityPreferences, DropDownPanelConfiguration, EffectiveAppearance, PanelPlacement,
    effective_appearance, transition_duration,
};
pub use platform::DropDownPanel;
pub use presentation::{PresentationPhase, PresentationState, PresentationTransition};
pub use shortcut::{ConflictCandidate, DropDownPanelShortcut};
pub use shortcut_service::DropDownPanelShortcutService;

fn panel_name() -> &'static str {
    &crate::identity::current().drop_down_panel_name
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShortcutRecordingEvent {
    Captured(DropDownPanelShortcut),
    Cancelled,
    Rejected(String),
}

#[derive(Debug)]
pub struct ShortcutRecording {
    native: platform::ShortcutRecorder,
}

impl ShortcutRecording {
    pub fn record(&self, keystroke: &gpui::Keystroke) -> bool {
        platform::record(&self.native, keystroke)
    }
}

pub fn start_shortcut_recording()
-> Result<(ShortcutRecording, Receiver<ShortcutRecordingEvent>), crate::ServiceError> {
    let (sender, receiver) = async_channel::bounded(1);
    let native = platform::start_shortcut_recorder(sender)?;
    Ok((ShortcutRecording { native }, receiver))
}
