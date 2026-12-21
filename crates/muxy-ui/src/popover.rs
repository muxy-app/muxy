use crate::components::{h_flex, v_flex};
use crate::theme::{Metrics, Theme};
use crate::{Length, Scroll, ScrollState, Stack, Style};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, RenderOnce, Size, StatefulInteractiveElement,
    Styled, Window, canvas, div, point, px, size,
};
use std::{cell::Cell, rc::Rc};

pub type PopoverAnchor = Rc<Cell<Option<Bounds<Pixels>>>>;

pub const PADDING: f32 = 4.0;
pub const ROW_HEIGHT: f32 = 24.0;
pub const ROW_GAP: f32 = 1.0;
pub const ROW_PADDING: f32 = 6.0;

#[must_use]
pub struct Popover<'a> {
    style: &'a Style,
    state: Option<ScrollState>,
}

impl std::fmt::Debug for Popover<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover")
            .field("metrics", &self.style.metrics)
            .finish_non_exhaustive()
    }
}

impl<'a> Popover<'a> {
    pub fn new(style: &'a Style) -> Self {
        Self { style, state: None }
    }

    pub fn scroll_state(mut self, state: &ScrollState) -> Self {
        self.state = Some(state.clone());
        self
    }

    pub fn surface(&self) -> Stack {
        Stack::from_element(self.style, surface(&self.style.theme, self.style.metrics))
    }

    pub fn scroll(&self, id: impl Into<ElementId>) -> Scroll {
        let panel = surface(&self.style.theme, self.style.metrics);
        Scroll::region(self.style, id.into(), panel, self.state.clone())
    }

    pub fn modal(
        &self,
        viewport: Size<Pixels>,
        id: impl Into<ElementId>,
        label: impl Into<gpui::SharedString>,
        width: impl Into<Length>,
    ) -> Scroll {
        let width = match self.style.length(width) {
            gpui::Length::Definite(value) => {
                value.to_pixels(viewport.width.into(), self.style.metrics.rem_size())
            }
            gpui::Length::Auto => viewport.width,
        };
        let panel = modal_surface(&self.style.theme, self.style.metrics, viewport, width);
        Scroll::region(self.style, id.into(), panel, self.state.clone())
            .role(gpui::Role::Dialog)
            .label(label)
    }

    pub fn dialog(
        &self,
        viewport: Size<Pixels>,
        id: impl Into<ElementId>,
        label: impl Into<gpui::SharedString>,
        width: impl Into<Length>,
    ) -> Stack<crate::Identified> {
        self.modal(viewport, id, label, width)
            .into_element()
            .clip(true)
    }

    pub fn row(
        &self,
        id: impl Into<ElementId>,
        enabled: bool,
        highlighted: bool,
    ) -> Stack<crate::Identified> {
        Stack::from_element(
            self.style,
            row(
                &self.style.theme,
                self.style.metrics,
                id,
                enabled,
                highlighted,
            ),
        )
    }

    pub fn backdrop(&self, content: impl IntoElement) -> Stack {
        Stack::new(self.style)
            .direction(crate::Direction::Column)
            .absolute()
            .inset(crate::Sides::ALL, Length::ZERO)
            .align(crate::Align::Center)
            .background(crate::Paint::Backdrop)
            .padding_on(crate::Sides::TOP, crate::Space::scaled(MODAL_TOP))
            .child(content)
    }

    pub fn header(&self) -> Stack {
        Stack::from_element(self.style, header(&self.style.theme, self.style.metrics))
    }

    pub fn body(&self) -> Stack {
        Stack::from_element(self.style, body(self.style.metrics))
    }

    pub fn footer(&self) -> Stack {
        Stack::from_element(self.style, footer(&self.style.theme, self.style.metrics))
    }

    pub fn divider(&self) -> Stack {
        Stack::from_element(self.style, divider(&self.style.theme, self.style.metrics))
    }
}

pub fn surface(theme: &Theme, metrics: Metrics) -> gpui::Div {
    v_flex()
        .occlude()
        .rounded(metrics.radius_lg())
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg)
        .p(metrics.scaled(PADDING))
        .gap(metrics.scaled(ROW_GAP))
        .shadow(crate::theme::Elevation::Elevated.shadow(theme.bg))
        .text_color(theme.fg)
        .text_size(metrics.font_body())
}

pub const MODAL_TOP: f32 = 48.0;

pub fn modal(theme: &Theme, metrics: Metrics, content: impl IntoElement) -> AnyElement {
    v_flex()
        .absolute()
        .inset_0()
        .items_center()
        .bg(theme.backdrop)
        .pt(metrics.scaled(MODAL_TOP))
        .child(content)
        .into_any_element()
}

pub fn modal_card(
    theme: &Theme,
    metrics: Metrics,
    window: Size<Pixels>,
    id: impl Into<ElementId>,
    title: impl Into<gpui::SharedString>,
    width: Pixels,
) -> gpui::Stateful<gpui::Div> {
    modal_surface(theme, metrics, window, width)
        .id(id)
        .role(gpui::Role::Dialog)
        .aria_label(title)
        .overflow_y_scroll()
}

fn modal_surface(
    theme: &Theme,
    metrics: Metrics,
    window: Size<Pixels>,
    width: Pixels,
) -> gpui::Div {
    surface(theme, metrics)
        .shadow(crate::theme::Elevation::Modal.shadow(theme.bg))
        .w(width.min((window.width - px(16.0)).max(px(0.0))))
        .max_h((window.height - metrics.scaled(80.0)).max(px(0.0)))
        .p(metrics.spacing8())
        .gap(metrics.scaled(14.0))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

pub fn row(
    theme: &Theme,
    metrics: Metrics,
    id: impl Into<ElementId>,
    enabled: bool,
    highlighted: bool,
) -> gpui::Stateful<gpui::Div> {
    menu_row(theme, metrics, id, enabled, highlighted)
        .when(enabled, |row| row.hover(|style| style.bg(theme.hover)))
}

pub fn menu_row(
    theme: &Theme,
    metrics: Metrics,
    id: impl Into<ElementId>,
    enabled: bool,
    highlighted: bool,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .flex_none()
        .gap(metrics.scaled(ROW_PADDING))
        .px(metrics.scaled(ROW_PADDING))
        .h(metrics.scaled(ROW_HEIGHT))
        .rounded(metrics.radius_sm())
        .text_size(metrics.font_body())
        .text_color(if enabled { theme.fg } else { theme.fg_dim })
        .when(enabled, Styled::cursor_pointer)
        .when(enabled && highlighted, |row| row.bg(theme.hover))
}

pub fn header(theme: &Theme, metrics: Metrics) -> gpui::Div {
    h_flex()
        .flex_none()
        .px(metrics.scaled(ROW_PADDING))
        .pb(metrics.spacing2())
        .gap(metrics.spacing3())
        .text_size(metrics.font_footnote())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.fg_muted)
}

pub fn body(metrics: Metrics) -> gpui::Div {
    v_flex()
        .flex_none()
        .px(metrics.scaled(ROW_PADDING))
        .py(metrics.spacing2())
        .gap(metrics.spacing4())
}

pub fn footer(theme: &Theme, metrics: Metrics) -> gpui::Div {
    h_flex()
        .flex_none()
        .justify_end()
        .px(metrics.scaled(ROW_PADDING))
        .pt(metrics.spacing2())
        .gap(metrics.spacing3())
        .border_t_1()
        .border_color(theme.border)
}

pub fn divider(theme: &Theme, metrics: Metrics) -> gpui::Div {
    div()
        .flex_none()
        .h(px(1.0))
        .my(metrics.spacing2())
        .bg(theme.border)
}

pub fn anchored_popover(
    anchor: PopoverAnchor,
    content: AnyElement,
    on_anchor_lost: impl FnOnce(&mut Window, &mut App) + 'static,
) -> AnyElement {
    positioned_popover(anchor, content, dropdown_origin, on_anchor_lost)
}

pub fn anchored_popover_above(
    anchor: PopoverAnchor,
    content: AnyElement,
    on_anchor_lost: impl FnOnce(&mut Window, &mut App) + 'static,
) -> AnyElement {
    positioned_popover(anchor, content, above_origin, on_anchor_lost)
}

pub fn anchored_popover_left(
    anchor: PopoverAnchor,
    content: AnyElement,
    on_anchor_lost: impl FnOnce(&mut Window, &mut App) + 'static,
) -> AnyElement {
    positioned_popover(anchor, content, left_origin, on_anchor_lost)
}

fn positioned_popover(
    anchor: PopoverAnchor,
    mut content: AnyElement,
    position: fn(Bounds<Pixels>, Size<Pixels>, Size<Pixels>) -> Point<Pixels>,
    on_anchor_lost: impl FnOnce(&mut Window, &mut App) + 'static,
) -> AnyElement {
    canvas(
        move |_, window, cx| {
            let Some(anchor) = anchor.get() else {
                window.defer(cx, on_anchor_lost);
                return None;
            };
            let size = content.layout_as_root(
                size(AvailableSpace::MinContent, AvailableSpace::MinContent),
                window,
                cx,
            );
            let origin = position(anchor, size, window.viewport_size());
            content.prepaint_at(origin, window, cx);
            Some(content)
        },
        |_, content, window, cx| {
            if let Some(mut content) = content {
                content.paint(window, cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

pub fn below_field(
    style: &Style,
    anchor: Rc<Cell<Bounds<Pixels>>>,
    gap: crate::Space,
    menu: Stack<crate::Identified>,
    cover: impl FnOnce(Bounds<Pixels>) + 'static,
) -> AnyElement {
    let gap = style.space(gap);
    canvas(
        move |pane, window, cx| {
            let field = anchor.get();
            let origin = field.bottom_left() + point(px(0.0), gap);
            let mut menu = menu
                .width(field.size.width)
                .max_height((pane.bottom() - origin.y).max(px(0.0)))
                .into_any_element();
            let size = menu.layout_as_root(
                size(field.size.width.into(), AvailableSpace::MinContent),
                window,
                cx,
            );
            menu.prepaint_at(origin, window, cx);
            let bounds = Bounds::new(origin, size).intersect(&window.content_mask().bounds);
            (menu, bounds)
        },
        move |_, (mut menu, bounds), window, cx| {
            cover(bounds);
            menu.paint(window, cx);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub fn contained_dropdown(
    anchor: Bounds<Pixels>,
    max_height: Pixels,
    content: Stack<crate::Identified>,
) -> AnyElement {
    canvas(
        move |bounds, window, cx| {
            let width = (bounds.size.width - px(16.0)).max(px(0.0));
            let height = (bounds.size.height - px(16.0)).max(px(0.0));
            let mut content = content
                .min_width(anchor.size.width.min(width))
                .max_width(width)
                .max_height(max_height.min(height))
                .into_any_element();
            let panel = content.layout_as_root(
                size(AvailableSpace::MinContent, AvailableSpace::MinContent),
                window,
                cx,
            );
            let origin = bounds.origin + dropdown_origin(anchor, panel, bounds.size);
            content.prepaint_at(origin, window, cx);
            content
        },
        |_, mut content, window, cx| content.paint(window, cx),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

pub fn above_origin(
    anchor: Bounds<Pixels>,
    panel: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    clamp_to_viewport(
        point(anchor.left(), anchor.top() - panel.height - px(4.0)),
        panel,
        viewport,
    )
}

pub fn left_origin(
    anchor: Bounds<Pixels>,
    panel: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    clamp_to_viewport(
        point(anchor.left() - panel.width - px(4.0), anchor.top()),
        panel,
        viewport,
    )
}

pub fn dropdown_origin(
    anchor: Bounds<Pixels>,
    panel: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    let left = if anchor.left() + panel.width > viewport.width - px(8.0) {
        anchor.right() - panel.width
    } else {
        anchor.left()
    };
    let below = anchor.bottom() + px(4.0);
    let above = anchor.top() - panel.height - px(4.0);
    let top = if below + panel.height > viewport.height - px(8.0) && above >= px(8.0) {
        above
    } else {
        below
    };
    clamp_to_viewport(point(left, top), panel, viewport)
}

pub fn clamp_to_viewport(
    origin: Point<Pixels>,
    panel: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    point(
        origin
            .x
            .max(px(8.0))
            .min((viewport.width - panel.width - px(8.0)).max(px(8.0))),
        origin
            .y
            .max(px(8.0))
            .min((viewport.height - panel.height - px(8.0)).max(px(8.0))),
    )
}

#[derive(IntoElement)]
pub struct PopoverSurface {
    theme: Theme,
    metrics: Metrics,
    width: f32,
    height: f32,
    content: AnyElement,
}

impl PopoverSurface {
    pub fn new(
        theme: Theme,
        metrics: Metrics,
        width: f32,
        height: f32,
        content: impl IntoElement,
    ) -> Self {
        Self {
            theme,
            metrics,
            width,
            height,
            content: content.into_any_element(),
        }
    }
}

impl RenderOnce for PopoverSurface {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        surface(&self.theme, self.metrics)
            .p_0()
            .gap_0()
            .w(self.metrics.scaled(self.width))
            .h(self.metrics.scaled(self.height))
            .overflow_hidden()
            .child(self.content)
    }
}

impl std::fmt::Debug for PopoverSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopoverSurface")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

pub fn defer(popover: AnyElement, priority: usize) -> AnyElement {
    gpui::deferred(popover)
        .with_priority(priority)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Bounds, size};

    #[test]
    fn a_left_popover_opens_beside_its_anchor_and_stays_on_screen() {
        let viewport = size(px(1000.0), px(600.0));
        let panel = size(px(200.0), px(300.0));
        let anchor = Bounds::new(point(px(960.0), px(100.0)), size(px(28.0), px(28.0)));
        assert_eq!(
            left_origin(anchor, panel, viewport),
            point(px(756.0), px(100.0))
        );
        let low = Bounds::new(point(px(960.0), px(500.0)), size(px(28.0), px(28.0)));
        assert_eq!(
            left_origin(low, panel, viewport),
            point(px(756.0), px(292.0))
        );
    }
}
