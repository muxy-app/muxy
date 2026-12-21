use muxy_ui::RenderPhase;
use muxy_ui::runtime::{AnyElement, IntoElement};

use super::{Metric, span};

pub(crate) fn workspace(child: impl IntoElement) -> AnyElement {
    if !muxy_desktop_core::profiler::is_active() {
        return child.into_any_element();
    }
    muxy_ui::profile(child, |phase| {
        span(match phase {
            RenderPhase::Layout => Metric::WorkspaceLayout,
            RenderPhase::Prepaint => Metric::WorkspacePrepaint,
            RenderPhase::Paint => Metric::WorkspacePaint,
        })
    })
}
