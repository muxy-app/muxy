mod element;

pub(crate) use element::workspace;

use muxy_desktop_core::profiler::Session;
pub(crate) use muxy_desktop_core::profiler::{Metric, bypass_row_cache, count, init, span};
use muxy_ui::runtime;

pub(crate) fn finish_on_quit(session: Session, cx: &runtime::App) {
    let mut session = Some(session);
    cx.on_app_quit(move |_| {
        drop(session.take());
        async {}
    })
    .detach();
}
