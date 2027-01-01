use super::PanelFailure;
use crate::ServiceError;
use crate::drop_down_panel::{DropDownPanelConfiguration, PanelPlacement};
use gpui::Window;
use std::time::Duration;

#[cfg(target_os = "linux")]
use super::linux as backend;
#[cfg(target_os = "macos")]
use super::macos as backend;
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
use super::unsupported as backend;

#[derive(Debug)]
pub struct DropDownPanel(backend::PanelAdapter);

impl DropDownPanel {
    pub fn configure(window: &Window) -> Result<Self, ServiceError<PanelFailure>> {
        backend::PanelAdapter::configure(window).map(Self)
    }

    pub fn prepare(
        &mut self,
        configuration: DropDownPanelConfiguration,
        window: &mut Window,
    ) -> Result<(), String> {
        self.0.prepare(configuration, window)
    }

    pub fn sync_bounds(&self, visible: bool) {
        self.0.sync_bounds(visible);
    }

    pub fn is_active(&self, window: &Window) -> bool {
        self.0.is_active(window.is_window_active())
    }

    pub fn show(&mut self, duration: Duration) {
        self.0.show(duration);
    }

    pub fn begin_hide(&mut self, duration: Duration) {
        self.0.begin_hide(duration);
    }

    pub fn finish_hide(&mut self, restores_focus: bool) {
        self.0.finish_hide(restores_focus);
    }

    pub fn set_pinned(&self, pinned: bool) {
        self.0.set_pinned(pinned);
    }

    pub fn forget_previous_focus(&mut self) {
        self.0.forget_previous_focus();
    }

    pub const DETACHABLE: bool = cfg!(target_os = "macos");

    pub fn placement(&self) -> Option<PanelPlacement> {
        #[cfg(target_os = "macos")]
        {
            Some(self.0.placement())
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    pub fn is_detached(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.0.is_detached()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    pub fn begin_drag(&self) {
        #[cfg(target_os = "macos")]
        self.0.begin_drag();
    }
}
