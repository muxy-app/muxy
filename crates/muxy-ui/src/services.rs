#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "The Services menu calls an Objective-C provider of the application"
)]
mod macos;

use std::path::PathBuf;

use async_channel::Receiver;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub folders: Vec<PathBuf>,
    pub own_window: bool,
}

#[must_use]
pub fn requests() -> Receiver<Request> {
    let (sender, receiver) = async_channel::unbounded();
    #[cfg(target_os = "macos")]
    macos::provide(sender);
    #[cfg(not(target_os = "macos"))]
    drop(sender);
    receiver
}
