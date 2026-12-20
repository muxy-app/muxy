use gpui::{Element, GlobalElementId, InspectorElementId, LayoutId};
use muxy_ui::runtime::{AnyElement, App, Bounds, ElementId, IntoElement, Pixels, Window};

use super::{Metric, span};

pub(crate) fn workspace(child: impl IntoElement) -> AnyElement {
    let child = child.into_any_element();
    if muxy_desktop_core::profiler::is_active() {
        Measured { child }.into_any_element()
    } else {
        child
    }
}

struct Measured {
    child: AnyElement,
}

impl Element for Measured {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let _span = span(Metric::WorkspaceLayout);
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let _span = span(Metric::WorkspacePrepaint);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let _span = span(Metric::WorkspacePaint);
        self.child.paint(window, cx);
    }
}
