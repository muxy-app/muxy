use std::sync::mpsc;

#[derive(Debug)]
pub struct Call {
    pub request: String,
    pub reply: mpsc::SyncSender<String>,
}

#[derive(Debug)]
pub enum Event {
    Call(Call),
    Error(String),
}

#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", path = "javascript/macos.rs")]
#[cfg_attr(target_os = "linux", path = "javascript/linux.rs")]
mod api;
#[cfg(not(windows))]
mod jsc;
#[cfg(windows)]
mod webview2;
#[cfg(not(windows))]
pub use jsc::{CAPABILITY, Script, is_async_function_body, probe};
#[cfg(windows)]
pub use webview2::{CAPABILITY, Script, is_async_function_body, probe, set_data_directory};

#[cfg(not(windows))]
pub fn set_data_directory(_directory: &std::path::Path) {}
