use crate::components::{IconGlyph, h_flex, v_flex};
use crate::controls::{DISABLED, emphasis, focus_ring, pressed};
use crate::icon::Icon;
use crate::theme::{Metrics, Theme};
use crate::{Length, Scroll, ScrollState, Stack, Style};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Size, StatefulInteractiveElement, Styled, Window,
    canvas, div, point, px, size,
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

    pub fn scroll_body(&self, id: impl Into<ElementId>) -> Scroll {
        let body = v_flex().flex_shrink(1.0).min_h(px(0.0));
        Scroll::region(self.style, id.into(), body, self.state.clone()).indicator()
    }

    pub fn modal(
        &self,
        viewport: Size<Pixels>,
        id: impl Into<ElementId>,
        label: impl Into<gpui::SharedString>,
        width: impl Into<Length>,
    ) -> Scroll {
        let width = self.modal_width(viewport, width);
        let panel = modal_surface(&self.style.theme, self.style.metrics, viewport, width);
        Scroll::region(self.style, id.into(), panel, self.state.clone())
            .role(gpui::Role::Dialog)
            .label(label)
    }

    pub fn modal_frame(
        &self,
        viewport: Size<Pixels>,
        id: impl Into<ElementId>,
        label: impl Into<gpui::SharedString>,
        width: impl Into<Length>,
    ) -> Stack<crate::Identified> {
        let width = self.modal_width(viewport, width);
        Stack::from_element(
            self.style,
            frame_surface(&self.style.theme, self.style.metrics, viewport, width),
        )
        .id(id)
        .role(gpui::Role::Dialog)
        .label(label)
        .clip(true)
    }

    pub fn modal_body(&self, id: impl Into<ElementId>) -> Scroll {
        let metrics = self.style.metrics;
        let body = v_flex()
            .flex_shrink(1.0)
            .min_h(px(0.0))
            .px(metrics.spacing8())
            .pt(metrics.scaled(15.0))
            .pb(metrics.scaled(14.0))
            .gap(metrics.scaled(14.0));
        Scroll::region(self.style, id.into(), body, self.state.clone()).indicator()
    }

    pub fn pinned_header(&self) -> Stack {
        Stack::from_element(self.style, dialog_header(self.style))
    }

    pub fn pinned_footer(&self) -> Stack {
        Stack::from_element(self.style, dialog_footer(self.style))
    }

    fn modal_width(&self, viewport: Size<Pixels>, width: impl Into<Length>) -> Pixels {
        match self.style.length(width) {
            gpui::Length::Definite(value) => {
                value.to_pixels(viewport.width.into(), self.style.metrics.rem_size())
            }
            gpui::Length::Auto => viewport.width,
        }
    }

    pub fn modal_title(&self, title: impl Into<gpui::SharedString>) -> Stack {
        Stack::from_element(self.style, dialog_title(self.style, title.into()))
    }

    pub fn modal_footer(&self) -> Stack {
        let footer = dialog_footer(self.style).mx(-self.style.metrics.spacing8());
        Stack::from_element(self.style, footer)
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
        self.focusable_row(
            row(
                &self.style.theme,
                self.style.metrics,
                id,
                enabled,
                highlighted,
            ),
            enabled,
        )
    }

    pub fn menu_row(
        &self,
        id: impl Into<ElementId>,
        enabled: bool,
        highlighted: bool,
    ) -> Stack<crate::Identified> {
        self.focusable_row(
            menu_row(
                &self.style.theme,
                self.style.metrics,
                id,
                enabled,
                highlighted,
            ),
            enabled,
        )
    }

    pub fn current_mark(&self, current: bool, highlighted: bool) -> Stack {
        let Style { theme, metrics } = self.style;
        Stack::block(self.style)
            .fixed()
            .width(metrics.icon_md())
            .when(current, |slot| {
                slot.child(current_mark(theme, *metrics, row_fill(theme, highlighted)))
            })
    }

    fn focusable_row(
        &self,
        row: gpui::Stateful<gpui::Div>,
        enabled: bool,
    ) -> Stack<crate::Identified> {
        Stack::from_element(
            self.style,
            row.when(enabled, |row| {
                row.focus_visible(|focus| focus.shadow(focus_ring(self.style, true)))
            }),
        )
    }

    pub fn backdrop(&self, content: impl IntoElement) -> Stack {
        Stack::new(self.style)
            .direction(crate::Direction::Column)
            .absolute()
            .inset(crate::Sides::ALL, Length::ZERO)
            .align(crate::Align::Center)
            .background(modal_backdrop(&self.style.theme))
            .padding_on(crate::Sides::TOP, crate::Space::scaled(MODAL_TOP))
            .child(content)
    }

    pub fn header(&self) -> Stack {
        Stack::from_element(self.style, header(&self.style.theme, self.style.metrics))
    }

    pub fn title(&self) -> Stack {
        let Style { theme, metrics } = self.style;
        let title = h_flex()
            .flex_none()
            .justify_between()
            .min_h(metrics.control_small())
            .px(metrics.scaled(ROW_PADDING))
            .pb(metrics.spacing2())
            .gap(metrics.spacing3())
            .text_size(metrics.font_emphasis())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.fg);
        Stack::from_element(self.style, title)
    }

    pub fn body(&self) -> Stack {
        Stack::new(self.style)
            .direction(crate::Direction::Column)
            .fixed()
            .padding_on(crate::Sides::HORIZONTAL, crate::Space::scaled(ROW_PADDING))
            .padding_on(crate::Sides::VERTICAL, crate::Space::S2)
            .gap(crate::Space::S4)
    }

    pub fn footer(&self) -> Stack {
        Stack::from_element(self.style, footer(&self.style.theme, self.style.metrics))
    }

    pub fn divider(&self) -> Stack {
        Stack::from_element(self.style, divider(&self.style.theme, self.style.metrics))
    }
}

pub fn surface_color(theme: &Theme) -> gpui::Hsla {
    theme.popover()
}

pub fn edge_color(theme: &Theme) -> gpui::Hsla {
    theme.border_solid().blend(theme.fg_alpha(0.1))
}

pub(crate) fn surface(theme: &Theme, metrics: Metrics) -> gpui::Div {
    v_flex()
        .occlude()
        .rounded(metrics.radius_lg())
        .border_1()
        .border_color(edge_color(theme))
        .bg(surface_color(theme))
        .p(metrics.scaled(PADDING))
        .gap(metrics.scaled(ROW_GAP))
        .shadow(crate::theme::Elevation::Elevated.shadow(theme.bg))
        .text_color(theme.fg)
        .text_size(metrics.font_body())
}

pub const MODAL_TOP: f32 = 48.0;
pub const DIALOG_RADIUS: f32 = 12.0;

pub fn modal_backdrop(theme: &Theme) -> gpui::Hsla {
    gpui::Hsla {
        a: if theme.bg.l >= 0.5 { 0.3 } else { 0.5 },
        ..theme.backdrop
    }
}

pub(crate) fn dialog_frame(theme: &Theme, metrics: Metrics) -> gpui::Div {
    surface(theme, metrics)
        .p_0()
        .gap_0()
        .rounded(metrics.scaled(DIALOG_RADIUS))
        .shadow(crate::theme::Elevation::Modal.shadow(theme.bg))
}

pub(crate) fn dialog_title(style: &Style, title: gpui::SharedString) -> gpui::Div {
    div()
        .flex_none()
        .text_size(style.metrics.font_title_large())
        .line_height(style.metrics.scaled(22.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.theme.fg)
        .child(title)
}

fn dialog_header(style: &Style) -> gpui::Div {
    let Style { theme, metrics } = style;
    h_flex()
        .flex_none()
        .gap(metrics.spacing4())
        .h(metrics.header_height())
        .pl(metrics.spacing8())
        .pr(metrics.spacing7())
        .border_b_1()
        .border_color(divider_color(theme))
}

pub(crate) fn dialog_footer(style: &Style) -> gpui::Div {
    let Style { theme, metrics } = style;
    h_flex()
        .flex_none()
        .flex_wrap()
        .justify_end()
        .gap(metrics.spacing4())
        .px(metrics.spacing8())
        .py(metrics.spacing5())
        .border_t_1()
        .border_color(divider_color(theme))
        .rounded_b(metrics.scaled(DIALOG_RADIUS))
        .bg(theme.footer())
}

fn frame_surface(
    theme: &Theme,
    metrics: Metrics,
    window: Size<Pixels>,
    width: Pixels,
) -> gpui::Div {
    dialog_frame(theme, metrics)
        .w(width.min((window.width - px(16.0)).max(px(0.0))))
        .max_h((window.height - metrics.scaled(80.0)).max(px(0.0)))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn modal_surface(
    theme: &Theme,
    metrics: Metrics,
    window: Size<Pixels>,
    width: Pixels,
) -> gpui::Div {
    dialog_frame(theme, metrics)
        .w(width.min((window.width - px(16.0)).max(px(0.0))))
        .max_h((window.height - metrics.scaled(80.0)).max(px(0.0)))
        .px(metrics.spacing8())
        .pt(metrics.scaled(15.0))
        .gap(metrics.scaled(14.0))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

pub(crate) fn row(
    theme: &Theme,
    metrics: Metrics,
    id: impl Into<ElementId>,
    enabled: bool,
    highlighted: bool,
) -> gpui::Stateful<gpui::Div> {
    menu_row(theme, metrics, id, enabled, highlighted).when(enabled && !highlighted, |row| {
        row.hover(|style| style.bg(theme.hover))
    })
}

pub(crate) fn menu_row(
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
        .text_color(theme.fg)
        .when(!enabled, |row| row.opacity(DISABLED))
        .when(enabled, |row| {
            row.cursor_pointer()
                .when(highlighted, |row| row.bg(theme.hover))
                .active(|active| active.bg(pressed(theme)))
        })
}

pub(crate) fn current_mark(theme: &Theme, metrics: Metrics, fill: gpui::Hsla) -> IconGlyph {
    IconGlyph::new(
        Icon::Check,
        metrics.icon_md(),
        emphasis(theme, theme.accent, fill),
    )
}

pub(crate) fn row_fill(theme: &Theme, highlighted: bool) -> gpui::Hsla {
    let surface = surface_color(theme);
    if highlighted {
        surface.blend(theme.hover)
    } else {
        surface
    }
}

pub(crate) fn header(theme: &Theme, metrics: Metrics) -> gpui::Div {
    h_flex()
        .flex_none()
        .px(metrics.scaled(ROW_PADDING))
        .pb(metrics.spacing2())
        .gap(metrics.spacing3())
        .text_size(metrics.font_footnote())
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.fg_at_least(0.75))
}

pub fn divider_color(theme: &Theme) -> gpui::Hsla {
    theme.border_solid().blend(theme.hover)
}

pub(crate) fn footer(theme: &Theme, metrics: Metrics) -> gpui::Div {
    h_flex()
        .flex_none()
        .justify_end()
        .px(metrics.scaled(ROW_PADDING))
        .pt(metrics.spacing2())
        .gap(metrics.spacing3())
        .border_t_1()
        .border_color(divider_color(theme))
}

pub(crate) fn divider(theme: &Theme, metrics: Metrics) -> gpui::Div {
    div()
        .flex_none()
        .h(px(1.0))
        .my(metrics.spacing2())
        .bg(divider_color(theme))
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
        point(anchor.left(), anchor.top() - panel.height - DROPDOWN_GAP),
        panel,
        viewport,
    )
}

pub(crate) fn rising_bounds(
    anchor: Bounds<Pixels>,
    mut panel: Size<Pixels>,
    viewport: Size<Pixels>,
    top: Pixels,
) -> Bounds<Pixels> {
    if panel.height <= anchor.top() - DROPDOWN_GAP - top {
        return Bounds::new(above_origin(anchor, panel, viewport), panel);
    }
    panel.height = panel
        .height
        .min((viewport.height - top - VIEWPORT_MARGIN).max(px(0.0)));
    let right = anchor.right() + DROPDOWN_GAP;
    let left = if right + panel.width <= viewport.width - VIEWPORT_MARGIN {
        right
    } else {
        anchor.left() - panel.width - DROPDOWN_GAP
    };
    let beside = point(left, (anchor.bottom() - panel.height).max(top));
    Bounds::new(clamp_to_viewport(beside, panel, viewport), panel)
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

const DROPDOWN_GAP: Pixels = px(4.0);
const VIEWPORT_MARGIN: Pixels = px(8.0);

pub(crate) fn dropdown_max_height(
    anchor: Bounds<Pixels>,
    viewport: Size<Pixels>,
    minimum: Pixels,
) -> Pixels {
    let below = viewport.height - VIEWPORT_MARGIN - anchor.bottom() - DROPDOWN_GAP;
    if below >= minimum {
        return below;
    }
    let above = anchor.top() - DROPDOWN_GAP - VIEWPORT_MARGIN;
    above.max(below).max(px(0.0))
}

pub fn dropdown_origin(
    anchor: Bounds<Pixels>,
    panel: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    let left = if anchor.left() + panel.width > viewport.width - VIEWPORT_MARGIN {
        anchor.right() - panel.width
    } else {
        anchor.left()
    };
    let below = anchor.bottom() + DROPDOWN_GAP;
    let above = anchor.top() - panel.height - DROPDOWN_GAP;
    let top =
        if below + panel.height > viewport.height - VIEWPORT_MARGIN && above >= VIEWPORT_MARGIN {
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
            .max(VIEWPORT_MARGIN)
            .min((viewport.width - panel.width - VIEWPORT_MARGIN).max(VIEWPORT_MARGIN)),
        origin
            .y
            .max(VIEWPORT_MARGIN)
            .min((viewport.height - panel.height - VIEWPORT_MARGIN).max(VIEWPORT_MARGIN)),
    )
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
