mod capture;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use serde_json::Value;

pub trait Metrics: Send + Sync {
    fn new(bypass_row_cache: bool) -> Self;
    fn take(&self) -> Value;
    fn stop(&self);
}

#[derive(Debug)]
pub struct Session {
    stop: Sender<()>,
    done: Receiver<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        let _ = self.done.recv_timeout(Duration::from_millis(250));
    }
}

fn output_parent(value: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let value = value?;
    if value.is_empty() || value == "0" {
        None
    } else if value == "1" {
        Some(std::env::temp_dir())
    } else {
        Some(value.into())
    }
}

pub fn init<M: Metrics>(metrics: &'static OnceLock<M>) -> Option<Session> {
    let parent = output_parent(std::env::var_os("MUXY_PROFILE"))?;
    match start(&parent, metrics) {
        Ok(session) => Some(session),
        Err(error) => {
            let _ = writeln!(io::stderr(), "Muxy profiler could not start: {error}");
            None
        }
    }
}

fn start<M: Metrics>(parent: &Path, metrics: &'static OnceLock<M>) -> io::Result<Session> {
    let bypass = std::env::var_os("MUXY_PROFILE_ROW_CACHE").is_some_and(|value| value == "0");
    let mode = capture::StackMode::parse(std::env::var_os("MUXY_PROFILE_STACKS").as_deref())?;
    let capture = capture::Capture::new(parent, bypass, mode)?;
    metrics
        .set(M::new(bypass))
        .map_err(|_| io::Error::other("profiler already initialized"))?;
    let (stop, receiver) = std::sync::mpsc::channel();
    let (finished, done) = std::sync::mpsc::channel();
    let directory = capture.directory.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("muxy-profiler".into())
        .spawn(move || {
            if let Some(profile) = metrics.get() {
                collect(capture, profile, &receiver, &finished);
            }
        })
    {
        if let Some(profile) = metrics.get() {
            profile.stop();
        }
        return Err(error);
    }
    let _ = writeln!(io::stderr(), "Muxy profiler: {}", directory.display());
    Ok(Session { stop, done })
}

fn collect(
    mut capture: capture::Capture,
    profile: &impl Metrics,
    stop: &Receiver<()>,
    finished: &Sender<()>,
) {
    if let Err(error) = capture.run(profile, stop) {
        let _ = writeln!(io::stderr(), "Muxy profiler stopped: {error}");
    }
    profile.stop();
    drop(capture);
    let _ = finished.send(());
}
