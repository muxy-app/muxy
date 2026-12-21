use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenderPhase {
    Layout,
    Prepaint,
    Paint,
}

pub fn profile<G>(
    child: impl IntoElement,
    begin: impl Fn(RenderPhase) -> G + 'static,
) -> AnyElement {
    Measured {
        child: child.into_any_element(),
        begin,
    }
    .into_any_element()
}

struct Measured<F> {
    child: AnyElement,
    begin: F,
}

impl<G, F: Fn(RenderPhase) -> G + 'static> Element for Measured<F> {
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
        let _span = (self.begin)(RenderPhase::Layout);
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
        let _span = (self.begin)(RenderPhase::Prepaint);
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
        let _span = (self.begin)(RenderPhase::Paint);
        self.child.paint(window, cx);
    }
}
