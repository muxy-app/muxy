mod element;

pub(crate) use element::workspace;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use muxy_desktop_core::profiler::{Metrics, Session};
use serde_json::{Value, json};

static PROFILE: OnceLock<Profile> = OnceLock::new();

macro_rules! metrics {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(crate) enum Metric { $($variant),+ }
        const METRICS: &[(Metric, &str)] = &[$((Metric::$variant, $name)),+];
    };
}

metrics! {
    BootLoad => "boot.load",
    WorkspaceRender => "workspace.render",
    TerminalRender => "terminal.render",
    TerminalPrepaint => "terminal.prepaint",
    TerminalPrepare => "terminal.prepare",
    TerminalPaint => "terminal.paint",
    PaintQuads => "terminal.paint_quads",
    PaintDots => "terminal.paint_dots",
    WorkspaceLayout => "workspace.request_layout",
    WorkspacePrepaint => "workspace.prepaint",
    WorkspacePaint => "workspace.paint",
    WorkspaceSyncWebviews => "workspace.sync_webviews",
    WorkspacePrepare => "workspace.prepare",
    PaintPaths => "terminal.paint_paths",
    PaintLayers => "terminal.paint_layers",
    NativeScrollSync => "terminal.native_scroll_sync",
    FrameApply => "terminal.frame_apply",
    FrameRows => "terminal.received_rows",
    RowCacheHit => "terminal.row_cache_hit",
    RowCacheMiss => "terminal.row_cache_miss",
    CursorBlink => "terminal.cursor_blink",
}

struct Profile {
    active: AtomicBool,
    bypass_row_cache: bool,
    stats: [Stat; METRICS.len()],
}

#[derive(Default)]
struct Stat {
    calls: AtomicU64,
    total_ns: AtomicU64,
    max_ns: AtomicU64,
}

impl Stat {
    fn record(&self, duration: Duration) {
        let ns = u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.total_ns.fetch_add(ns, Ordering::Relaxed);
        self.max_ns.fetch_max(ns, Ordering::Relaxed);
    }

    fn take(&self) -> Value {
        json!({
            "calls": self.calls.swap(0, Ordering::Relaxed),
            "total_ms": Duration::from_nanos(self.total_ns.swap(0, Ordering::Relaxed)).as_secs_f64() * 1000.0,
            "max_ms": Duration::from_nanos(self.max_ns.swap(0, Ordering::Relaxed)).as_secs_f64() * 1000.0,
        })
    }
}

impl Metrics for Profile {
    fn new(bypass_row_cache: bool) -> Self {
        Self {
            active: AtomicBool::new(true),
            bypass_row_cache,
            stats: std::array::from_fn(|_| Stat::default()),
        }
    }

    fn take(&self) -> Value {
        METRICS
            .iter()
            .map(|&(metric, name)| (name.to_owned(), self.stats[metric as usize].take()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    fn stop(&self) {
        self.active.store(false, Ordering::Relaxed);
    }
}

pub(crate) fn init() -> Option<Session> {
    muxy_desktop_core::profiler::init(&PROFILE)
}

pub(crate) fn finish_on_quit(session: Session, cx: &gpui::App) {
    let mut session = Some(session);
    cx.on_app_quit(move |_| {
        drop(session.take());
        async {}
    })
    .detach();
}

pub(crate) fn bypass_row_cache() -> bool {
    PROFILE
        .get()
        .is_some_and(|profile| profile.active.load(Ordering::Relaxed) && profile.bypass_row_cache)
}

pub(crate) fn count(metric: Metric, amount: usize) {
    if let Some(profile) = PROFILE.get().filter(|p| p.active.load(Ordering::Relaxed)) {
        profile.stats[metric as usize]
            .calls
            .fetch_add(u64::try_from(amount).unwrap_or(u64::MAX), Ordering::Relaxed);
    }
}

pub(crate) fn span(metric: Metric) -> Span<'static> {
    Span(
        PROFILE
            .get()
            .filter(|p| p.active.load(Ordering::Relaxed))
            .map(|profile| (&profile.stats[metric as usize], Instant::now())),
    )
}

pub(crate) struct Span<'a>(Option<(&'a Stat, Instant)>);

impl Drop for Span<'_> {
    fn drop(&mut self) {
        if let Some((stat, started)) = self.0 {
            stat.record(started.elapsed());
        }
    }
}
