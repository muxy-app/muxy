macro_rules! forward_element {
    ($inner:ty $(, $prepare:ident, $before_paint:ident, $after_paint:ident)?) => {
        type RequestLayoutState = <$inner as gpui::Element>::RequestLayoutState;
        type PrepaintState = <$inner as gpui::Element>::PrepaintState;

        fn id(&self) -> Option<gpui::ElementId> {
            gpui::Element::id(&self.element)
        }

        fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
            self.element.source_location()
        }

        fn a11y_role(&self) -> Option<gpui::Role> {
            self.element.a11y_role()
        }

        fn a11y_synthetic_children(
            &mut self,
            prepaint: &mut Self::PrepaintState,
            builder: &mut gpui::A11ySubtreeBuilder,
        ) {
            gpui::Element::a11y_synthetic_children(&mut self.element, prepaint, builder);
        }

        fn request_layout(
            &mut self,
            id: Option<&gpui::GlobalElementId>,
            inspector_id: Option<&gpui::InspectorElementId>,
            window: &mut gpui::Window,
            cx: &mut gpui::App,
        ) -> (gpui::LayoutId, Self::RequestLayoutState) {
            $(self.$prepare();)?
            self.element.request_layout(id, inspector_id, window, cx)
        }

        fn prepaint(
            &mut self,
            id: Option<&gpui::GlobalElementId>,
            inspector_id: Option<&gpui::InspectorElementId>,
            bounds: gpui::Bounds<gpui::Pixels>,
            state: &mut Self::RequestLayoutState,
            window: &mut gpui::Window,
            cx: &mut gpui::App,
        ) -> Self::PrepaintState {
            self.element
                .prepaint(id, inspector_id, bounds, state, window, cx)
        }

        fn paint(
            &mut self,
            id: Option<&gpui::GlobalElementId>,
            inspector_id: Option<&gpui::InspectorElementId>,
            bounds: gpui::Bounds<gpui::Pixels>,
            state: &mut Self::RequestLayoutState,
            prepaint: &mut Self::PrepaintState,
            window: &mut gpui::Window,
            cx: &mut gpui::App,
        ) {
            $(self.$before_paint(id, bounds, window);)?
            self.element
                .paint(id, inspector_id, bounds, state, prepaint, window, cx);
            $(self.$after_paint(window);)?
        }
    };
}

pub(crate) use forward_element;

pub fn empty() -> gpui::AnyElement {
    use gpui::IntoElement;
    gpui::div().into_any_element()
}
