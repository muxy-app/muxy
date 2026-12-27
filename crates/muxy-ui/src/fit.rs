use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Style, Window, px, relative, size,
};

pub fn fit(candidates: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    Fit {
        candidates: candidates.into_iter().collect(),
    }
    .into_any_element()
}

struct Fit {
    candidates: Vec<AnyElement>,
}

impl Element for Fit {
    type RequestLayoutState = ();
    type PrepaintState = Option<usize>;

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
        let mut style = Style {
            flex_grow: 1.0,
            ..Style::default()
        };
        style.min_size.width = px(0.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        let height = AvailableSpace::Definite(bounds.size.height);
        let last = self.candidates.len().checked_sub(1)?;
        let chosen = self
            .candidates
            .iter_mut()
            .position(|candidate| {
                let natural = size(AvailableSpace::MaxContent, height);
                candidate.layout_as_root(natural, window, cx).width <= bounds.size.width + px(0.5)
            })
            .unwrap_or(last);
        let candidate = self.candidates.get_mut(chosen)?;
        let given = size(AvailableSpace::Definite(bounds.size.width), height);
        candidate.layout_as_root(given, window, cx);
        candidate.prepaint_at(bounds.origin, window, cx);
        Some(chosen)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        chosen: &mut Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(candidate) = chosen.and_then(|chosen| self.candidates.get_mut(chosen)) {
            candidate.paint(window, cx);
        }
    }
}
