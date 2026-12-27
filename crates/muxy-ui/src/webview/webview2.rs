mod capture;
mod input;
mod page;
#[cfg(test)]
mod tests;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use async_channel::Receiver;
use gpui::{Bounds, CursorStyle, Keystroke, Pixels, Rgba, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
use webview2_com::take_pwstr;
use windows::Graphics::Capture::GraphicsCaptureSession;
use windows::Win32::Foundation::HWND;
use windows::core::{PCWSTR, PWSTR};

use super::{AssetResult, Event, Failure, Pointer, assets::Source, gate::Gate};
use crate::sync::Unpoison;
use crate::{ServiceError, Support, tr};

pub const CAPABILITY: Support<Failure> = Ok(());
pub(super) const DRAWN_BY_APP: bool = true;

pub(super) fn probe() -> Support<Failure> {
    let mut version = PWSTR::null();
    let found =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &raw mut version) };
    if found.is_err() || take_pwstr(version).is_empty() {
        return Err(ServiceError::Unavailable(Failure::Native(
            tr!("Extension pages need the Microsoft Edge WebView2 Runtime. Install it from https://developer.microsoft.com/microsoft-edge/webview2/ and restart Muxy.")
                .to_string(),
        )));
    }
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        return Err(ServiceError::Unavailable(Failure::Native(
            tr!("Extension pages need Windows screen capture, which this computer does not offer.")
                .to_string(),
        )));
    }
    Ok(())
}

static DATA_DIRECTORY: Mutex<Option<PathBuf>> = Mutex::new(None);

pub(super) fn set_data_directory(directory: &Path) {
    *DATA_DIRECTORY.lock().unpoison() = Some(directory.join("pages"));
}

fn data_directory() -> PathBuf {
    DATA_DIRECTORY
        .lock()
        .unpoison()
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("muxy-extension-pages"))
}

#[derive(Debug)]
pub(super) enum Spare {}

impl Spare {
    pub(super) fn new() -> Result<Self, ServiceError> {
        Err(ServiceError::Unsupported)
    }
    pub(super) fn ready(&self) -> bool {
        match *self {}
    }
}

#[derive(Debug)]
pub(super) struct NativeWebview {
    page: Rc<page::Page>,
    gate: Gate,
}

impl NativeWebview {
    pub(super) fn new(
        window: &Window,
        _spare: Option<Spare>,
        source: Source,
        script: &str,
        background: Rgba,
    ) -> Result<(Self, Receiver<Event>), ServiceError> {
        Self::open(handle(window)?, source, script, background)
    }

    fn open(
        parent: HWND,
        source: Source,
        script: &str,
        background: Rgba,
    ) -> Result<(Self, Receiver<Event>), ServiceError> {
        let (page, events) = page::Page::open(parent, source, script, background)
            .map_err(ServiceError::Unavailable)?;
        Ok((
            Self {
                page,
                gate: Gate::default(),
            },
            events,
        ))
    }

    pub(super) fn set_shortcuts(&self, modal: bool, shortcuts: Rc<Vec<Keystroke>>) {
        self.page.set_shortcuts(modal, shortcuts);
    }

    pub(super) fn set_focused(&self, focused: bool) {
        self.page.set_focused(focused);
    }

    pub(super) fn take_click(&self) -> bool {
        self.gate.take_click()
    }

    #[allow(clippy::unused_self)]
    pub(super) fn set_grips(&self, _grips: &[(Bounds<Pixels>, CursorStyle)]) {}

    #[allow(clippy::unused_self)]
    pub(super) fn occlude(&self, _occlusions: &[super::Cover], _window: &mut Window) {}

    #[allow(clippy::unused_self)]
    pub(super) fn occlude_also(&self, _cover: super::Cover) {}

    pub(super) fn set_mouse_passthrough(&self, enabled: bool) {
        self.gate.set_passthrough(enabled);
    }

    pub(super) fn set_hit_regions(&self, regions: Option<&[Bounds<Pixels>]>) {
        self.gate.set_regions(regions);
    }

    pub(super) fn move_to_window(&self, window: &Window) -> Result<(), String> {
        self.page.move_to(handle(window)?)
    }

    pub(super) fn order_front(_views: &[&Self]) {}

    pub(super) fn generation(&self) -> u64 {
        self.page.generation()
    }

    pub(super) fn install_script(&self, script: &str) {
        self.page.install_script(script);
    }

    pub(super) fn evaluate(&self, script: &str) {
        self.page.evaluate(script);
    }

    pub(super) fn reply(&self, id: u64, generation: u64, json: &str) {
        self.page.reply(id, generation, json);
    }

    pub(super) fn complete_asset(&self, id: u64, result: AssetResult) {
        self.page.complete_asset(id, result);
    }

    pub(super) fn sync(
        &self,
        bounds: Bounds<Pixels>,
        _clip: Bounds<Pixels>,
        background: Rgba,
        _radius: f64,
        scale: f32,
    ) {
        self.page.set_background(background);
        self.page.place(bounds, scale);
    }

    pub(super) fn set_visible(&self, visible: bool) {
        self.page.set_visible(visible);
    }

    pub(super) fn focus(&self) {
        self.page.focus();
    }

    pub(super) fn blur(&self) {
        self.page.blur();
    }

    pub(super) fn snapshot(&self) {
        self.page.snapshot();
    }

    pub(super) fn accept_snapshot(&self, id: u64, generation: u64) -> bool {
        self.page.accept_snapshot(id, generation)
    }

    pub(super) fn pointer(&self, event: Pointer) {
        let pressed = matches!(event, Pointer::Pressed { .. });
        match self.gate.admit(event) {
            Some(event) => self.page.pointer(event),
            None if pressed => self.page.release_keyboard(),
            None => {}
        }
    }

    pub(super) fn pressed_outside(&self) {
        self.page.release_keyboard();
    }

    #[allow(clippy::unused_self)]
    pub(super) fn key(
        &self,
        _keystroke: &Keystroke,
        _pressed: bool,
        _clipboard: impl FnOnce() -> Option<String>,
    ) {
    }

    #[allow(clippy::unused_self)]
    pub(super) fn choose(&self, _option: Option<usize>) {}
}

impl Drop for NativeWebview {
    fn drop(&mut self) {
        self.page.close();
    }
}

fn handle(window: &Window) -> Result<HWND, String> {
    let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("the window has no Win32 handle".to_owned());
    };
    Ok(HWND(handle.hwnd.get() as *mut c_void))
}
