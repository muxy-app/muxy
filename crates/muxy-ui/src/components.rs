use crate::accessibility::OnPress;
use crate::icon::Icon;
use crate::theme::{Metrics, Theme};
use gpui::{
    App, AppContext, ClickEvent, Context, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Window, div, px,
};

gpui::actions!(button, [ActivateButton]);

pub const BUTTON_CONTEXT: &str = "Button";
pub(crate) const BUTTON_TAB_INDEX: isize = 0;

pub(crate) fn h_flex() -> gpui::Div {
    div().flex().items_center()
}

pub(crate) fn v_flex() -> gpui::Div {
    div().flex().flex_col()
}

pub(crate) trait ButtonInteraction: Sized {
    #[must_use]
    fn button_interaction(
        self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self;
}

impl ButtonInteraction for gpui::Stateful<gpui::Div> {
    fn button_interaction(
        self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        activate(
            self.key_context(BUTTON_CONTEXT).tab_index(BUTTON_TAB_INDEX),
            on_click,
        )
    }
}

pub(crate) fn activate(
    button: gpui::Stateful<gpui::Div>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let on_click = std::rc::Rc::new(on_click);
    let on_key = on_click.clone();
    button
        .on_action(move |_: &ActivateButton, window, cx| {
            on_key(&ClickEvent::default(), window, cx);
            cx.stop_propagation();
        })
        .on_press(move |event, window, cx| on_click(event, window, cx))
}

#[derive(IntoElement, Debug)]
#[must_use]
pub struct IconGlyph {
    icon: Icon,
    size: gpui::Length,
    color: Hsla,
    hover: Option<(SharedString, Hsla)>,
}

impl IconGlyph {
    pub fn new(icon: Icon, size: impl Into<gpui::Length>, color: Hsla) -> Self {
        Self {
            icon,
            size: size.into(),
            color,
            hover: None,
        }
    }

    pub fn hover_in_group(mut self, group: impl Into<SharedString>, color: Hsla) -> Self {
        self.hover = Some((group.into(), color));
        self
    }
}

impl RenderOnce for IconGlyph {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        match self.hover {
            None => svg_layer(self.icon, self.size, self.color).into_any_element(),
            Some((group, hover_color)) => div()
                .relative()
                .flex()
                .flex_none()
                .size(self.size)
                .child(
                    svg_layer(self.icon, gpui::relative(1.).into(), self.color)
                        .absolute()
                        .group_hover(group.clone(), |style| style.opacity(0.0)),
                )
                .child(
                    svg_layer(self.icon, gpui::relative(1.).into(), hover_color)
                        .absolute()
                        .opacity(0.0)
                        .group_hover(group, |style| style.opacity(1.0)),
                )
                .into_any_element(),
        }
    }
}

fn svg_layer(icon: Icon, size: gpui::Length, color: Hsla) -> gpui::Div {
    svg_path_layer(icon.path(), size, color)
}

fn svg_path_layer(path: SharedString, size: gpui::Length, color: Hsla) -> gpui::Div {
    div().flex_none().size(size).child(
        gpui::svg()
            .path(path)
            .size_full()
            .flex_none()
            .text_color(color),
    )
}

#[must_use]
pub(crate) struct IconButton<S: Into<gpui::Length> + 'static = Pixels> {
    id: ElementId,
    name: SharedString,
    icon: Icon,
    glyph_size: S,
    box_size: S,
    color: Hsla,
    hover_color: Hsla,
    tooltip: Option<Tooltip>,
    shortcut: Option<SharedString>,
}

impl<S: Into<gpui::Length> + 'static> IconButton<S> {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        icon: Icon,
        glyph_size: S,
        box_size: S,
        color: Hsla,
        hover_color: Hsla,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon,
            glyph_size,
            box_size,
            color,
            hover_color,
            tooltip: None,
            shortcut: None,
        }
    }

    pub(crate) fn tooltip(mut self, theme: &Theme) -> Self {
        self.tooltip = Some(Tooltip::themed(self.name.clone(), theme));
        self
    }

    pub(crate) fn shortcut(mut self, key: Option<SharedString>) -> Self {
        self.shortcut = key;
        self
    }

    pub(crate) fn into_button(
        self,
        style: &crate::Style,
        radius: crate::Radius,
        enabled: bool,
        selected: Option<Hsla>,
    ) -> gpui::Stateful<gpui::Div> {
        let group = SharedString::from(format!("icon-button-{}", self.id));
        let accessibility_id = self.id.to_string();
        let mut button = h_flex()
            .id(self.id)
            .role(Role::Button)
            .accessibility_id(accessibility_id)
            .aria_label(self.name)
            .group(group.clone())
            .flex_none()
            .justify_center()
            .size(self.box_size.into());
        let icon = IconGlyph::new(self.icon, self.glyph_size, self.color);
        button = if enabled {
            crate::controls::ghost_surface(style, button, radius, selected)
                .child(icon.hover_in_group(group, self.hover_color))
        } else {
            button
                .aria_disabled(true)
                .opacity(crate::controls::DISABLED)
                .child(icon)
        };
        if let Some(mut tooltip) = self.tooltip {
            if let Some(key) = self.shortcut {
                tooltip.text = crate::shortcuts::with_key(&tooltip.text, &key);
            }
            button = button.tooltip(move |_, cx| cx.new(|_| tooltip.clone()).into());
        }
        button
    }
}

#[derive(Clone, Debug)]
pub struct Tooltip {
    text: SharedString,
    background: Hsla,
    foreground: Hsla,
    border: Hsla,
    theme_background: Hsla,
}

impl Tooltip {
    pub fn themed(text: impl Into<SharedString>, theme: &Theme) -> Self {
        Self::new(text, theme.fg, theme.bg, theme.fg, theme.bg)
    }

    pub fn new(
        text: impl Into<SharedString>,
        background: Hsla,
        foreground: Hsla,
        border: Hsla,
        theme_background: Hsla,
    ) -> Self {
        Self {
            text: text.into(),
            background,
            foreground,
            border,
            theme_background,
        }
    }

    fn surface(&self, metrics: Metrics) -> gpui::Div {
        let text = self.text.clone();
        div()
            .debug_selector(move || format!("tooltip:{text}"))
            .max_w(metrics.scaled(320.0))
            .line_clamp(4)
            .px(metrics.spacing4())
            .py(metrics.spacing2())
            .rounded(metrics.radius_sm())
            .bg(self.background)
            .border_1()
            .border_color(self.border)
            .text_size(metrics.font_emphasis())
            .line_height(metrics.line_height_field())
            .text_color(self.foreground)
            .shadow(crate::theme::Elevation::Elevated.shadow(self.theme_background))
            .child(self.text.clone())
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.surface(Metrics::of_window(window))
    }
}

pub type TooltipCover = std::rc::Rc<dyn Fn(gpui::Bounds<Pixels>)>;

struct CoveringTooltip {
    content: gpui::Entity<Tooltip>,
    cover: TooltipCover,
}

impl Render for CoveringTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let cover = self.cover.clone();
        div().relative().child(self.content.clone()).child(
            gpui::canvas(move |bounds, _, _| cover(bounds), |_, (), _, _| ())
                .absolute()
                .inset_0()
                .size_full(),
        )
    }
}

pub fn covering_tooltip(
    text: impl Into<SharedString>,
    theme: &Theme,
    cover: TooltipCover,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let tooltip = Tooltip::themed(text, theme);
    move |_, cx| {
        let content = cx.new(|_| tooltip.clone());
        let cover = cover.clone();
        cx.new(|_| CoveringTooltip { content, cover }).into()
    }
}

pub fn tooltip(
    text: impl Into<SharedString>,
    theme: &Theme,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let tooltip = Tooltip::themed(text, theme);
    move |_, cx| cx.new(|_| tooltip.clone()).into()
}

#[derive(IntoElement, Debug)]
pub struct Separator {
    color: Hsla,
}

impl Separator {
    pub fn new(color: Hsla) -> Self {
        Self { color }
    }

    pub fn themed(style: &crate::Style) -> crate::Stack {
        crate::Stack::from_element(style, Self::new(style.theme.border_solid()).surface())
    }

    fn surface(self) -> gpui::Div {
        div().w(px(1.0)).h_full().flex_none().bg(self.color)
    }
}

impl RenderOnce for Separator {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.surface()
    }
}

#[derive(IntoElement, Debug)]
pub struct SymbolGlyph {
    symbol: SharedString,
    fallback: Option<SharedString>,
    size: Pixels,
    color: Hsla,
    hover: Option<(SharedString, Hsla)>,
    cut: bool,
}

impl SymbolGlyph {
    pub fn new(symbol: impl Into<SharedString>, size: Pixels, color: Hsla) -> Self {
        Self {
            symbol: symbol.into(),
            fallback: None,
            size,
            color,
            hover: None,
            cut: false,
        }
    }

    #[must_use]
    pub(crate) fn cut(mut self, cut: bool) -> Self {
        self.cut = cut;
        self
    }

    #[must_use]
    pub fn or(mut self, fallback: impl Into<SharedString>) -> Self {
        self.fallback = Some(fallback.into());
        self
    }

    #[must_use]
    pub fn hover_in_group(mut self, group: impl Into<SharedString>, color: Hsla) -> Self {
        self.hover = Some((group.into(), color));
        self
    }
}

impl RenderOnce for SymbolGlyph {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let scale = window.scale_factor();
        let layer = |color| {
            symbol_layer(&self.symbol, self.size, color, scale, self.cut)
                .or_else(|| {
                    symbol_layer(self.fallback.as_ref()?, self.size, color, scale, self.cut)
                })
                .unwrap_or_else(|| div().flex_none().size(self.size))
        };
        let base = layer(self.color);
        let Some((group, color)) = self.hover else {
            return base.into_any_element();
        };
        div()
            .relative()
            .flex_none()
            .child(base.group_hover(group.clone(), |style| style.opacity(0.0)))
            .child(
                layer(color)
                    .absolute()
                    .top_0()
                    .left_0()
                    .opacity(0.0)
                    .group_hover(group, |style| style.opacity(1.0)),
            )
            .into_any_element()
    }
}

#[derive(IntoElement)]
pub struct TemplateGlyph {
    key: SharedString,
    bytes: std::sync::Arc<[u8]>,
    size: Pixels,
    color: Hsla,
    fallback: SharedString,
}

impl std::fmt::Debug for TemplateGlyph {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TemplateGlyph")
            .field("key", &self.key)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl TemplateGlyph {
    pub fn new(
        key: impl Into<SharedString>,
        bytes: std::sync::Arc<[u8]>,
        size: Pixels,
        color: Hsla,
        fallback: impl Into<SharedString>,
    ) -> Self {
        Self {
            key: key.into(),
            bytes,
            size,
            color,
            fallback: fallback.into(),
        }
    }
}

impl RenderOnce for TemplateGlyph {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(glyph) = crate::icon::tinted_svg(
            &self.key,
            &self.bytes,
            self.size,
            self.color,
            window.scale_factor(),
            cx,
        ) {
            return h_flex()
                .flex_none()
                .justify_center()
                .size(self.size)
                .child(gpui::img(glyph.image).w(glyph.width).h(glyph.height))
                .into_any_element();
        }
        symbol_layer(
            &self.fallback,
            self.size,
            self.color,
            window.scale_factor(),
            false,
        )
        .unwrap_or_else(|| div().flex_none().size(self.size))
        .into_any_element()
    }
}

fn symbol_layer(
    symbol: &SharedString,
    size: Pixels,
    color: Hsla,
    scale: f32,
    cut: bool,
) -> Option<gpui::Div> {
    if let Some(icon) = Icon::from_symbol(symbol) {
        let path = if cut {
            crate::icon::cut::path(&icon.path())
        } else {
            icon.path()
        };
        return Some(svg_path_layer(path, size.into(), color));
    }
    native_symbol_layer(symbol, size, color, scale, cut)
}

#[cfg(target_os = "macos")]
fn native_symbol_layer(
    symbol: &SharedString,
    size: Pixels,
    color: Hsla,
    scale: f32,
    cut: bool,
) -> Option<gpui::Div> {
    let glyph = crate::icon::tinted_symbol(symbol, size, color, scale, cut)?;
    Some(
        div().flex_none().w(glyph.width).h(glyph.height).child(
            gpui::img(glyph.image)
                .w(glyph.width)
                .h(glyph.height)
                .flex_none(),
        ),
    )
}

#[cfg(not(target_os = "macos"))]
fn native_symbol_layer(
    _symbol: &SharedString,
    _size: Pixels,
    _color: Hsla,
    _scale: f32,
    _cut: bool,
) -> Option<gpui::Div> {
    None
}

pub fn draws_symbol(symbol: &str) -> bool {
    Icon::from_symbol(symbol).is_some() || cfg!(target_os = "macos")
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::theme::ColorScheme;
    use gpui::{Modifiers, TestAppContext};
    use std::{cell::Cell, rc::Rc, time::Duration};

    #[gpui::test]
    #[allow(clippy::expect_used)]
    fn moving_between_buttons_releases_the_previous_tooltip_cover(cx: &mut TestAppContext) {
        struct Buttons(Rc<Cell<bool>>);

        impl Render for Buttons {
            fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let theme = Theme::from_scheme(&ColorScheme::default());
                let style = crate::Style::new(Rc::new(theme), Metrics::of_window(window));
                let covered = self.0.clone();
                let button = |id, icon| {
                    IconButton::new(
                        id,
                        id,
                        icon,
                        px(12.),
                        px(20.),
                        style.theme.fg_muted,
                        style.theme.fg,
                    )
                };
                h_flex()
                    .child(
                        button("previous", Icon::ChevronUp)
                            .into_button(&style, crate::Radius::SM, true, None)
                            .debug_selector(|| "previous".into())
                            .tooltip(covering_tooltip(
                                "previous",
                                &style.theme,
                                Rc::new(move |_| covered.set(true)),
                            )),
                    )
                    .child(
                        button("next", Icon::ChevronDown)
                            .tooltip(&style.theme)
                            .into_button(&style, crate::Radius::SM, true, None)
                            .debug_selector(|| "next".into()),
                    )
            }
        }

        let covered = Rc::new(Cell::new(false));
        let (_, cx) = cx.add_window_view(|_, _| Buttons(covered.clone()));
        cx.run_until_parked();
        for id in ["previous", "next"] {
            let at = cx.debug_bounds(id).expect("button").center();
            cx.simulate_mouse_move(at, None, Modifiers::none());
            cx.executor().advance_clock(Duration::from_millis(700));
            cx.run_until_parked();
            covered.set(false);
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            assert_eq!(covered.get(), id == "previous");
        }
        assert!(cx.debug_bounds("tooltip:next").is_some());
        cx.simulate_mouse_move(gpui::point(px(100.), px(100.)), None, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip:next").is_none());
    }
}
