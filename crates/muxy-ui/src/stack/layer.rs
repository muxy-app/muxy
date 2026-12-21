use super::{Layer, Options, Stack, StackState};
use crate::Style;
use gpui::{IntoElement, ParentElement, Styled, div};

impl Layer {
    #[track_caller]
    pub fn new(style: &Style) -> Self {
        Self {
            style: style.clone(),
            element: div().grid().grid_cols(1).grid_rows(1),
            options: Options::default(),
            children: Vec::new(),
        }
    }
}

impl<S: StackState> Layer<S> {
    pub fn child_at(mut self, order: i32, child: impl IntoElement) -> Self {
        self.children.push((order, child.into_any_element()));
        self
    }

    pub fn child(self, child: impl IntoElement) -> Self {
        self.child_at(0, child)
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children.extend(
            children
                .into_iter()
                .map(|child| (0, child.into_any_element())),
        );
        self
    }
}

impl<S: StackState> IntoElement for Layer<S> {
    type Element = Stack<S>;

    fn into_element(mut self) -> Self::Element {
        self.children.sort_by_key(|(order, _)| *order);
        let layout = self.element.style();
        let align = layout.align_items.take();
        let justify = layout.justify_content.take();
        let direction = layout.flex_direction;
        let wrap = layout.flex_wrap;
        let children = self.children.into_iter().map(|(_, child)| {
            let mut slot = div().col_start(1).row_start(1).flex();
            let layout = slot.style();
            layout.align_items = align;
            layout.justify_content = justify;
            layout.flex_direction = direction;
            layout.flex_wrap = wrap;
            slot.child(child)
        });
        Stack {
            style: self.style,
            element: self.element.children(children),
            options: self.options,
        }
    }
}
