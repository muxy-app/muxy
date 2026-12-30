use crate::accessibility::{self, OnPress};
use crate::components::{IconGlyph, v_flex};
use crate::controls::{checkbox_mark, focus_ring, toggled};
use crate::icon::Icon;
use crate::popover::{self, clamp_to_viewport as clamp};
use crate::theme::{Metrics, Theme};
use crate::tr;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, FontWeight, HoverListenerMode,
    InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels, Point, Role,
    SharedString, Size, StatefulInteractiveElement, Styled, Window, div, point, px,
};

use super::{
    Checkmark, CloseSubmenu, ConfirmHighlighted, DismissMenu, FlatMenu, HighlightFirst,
    HighlightLast, HighlightNext, HighlightPrevious, Host, Item, Level, Menu, MenuIcon,
    OpenSubmenu, activate, hover, type_to_find, update,
};

type Row = gpui::Stateful<gpui::Div>;

#[derive(Debug, Clone, Copy)]
pub enum List {
    Anchored(&'static str),
    Pointer(&'static str),
}

const SWATCH: f32 = 10.0;
const CHEVRON: f32 = 10.0;
const ICON: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
pub struct Popup<'a> {
    pub theme: &'a std::rc::Rc<Theme>,
    pub metrics: Metrics,
    pub focus: &'a FocusHandle,
}

impl Popup<'_> {
    fn surface(&self, id: impl Into<gpui::ElementId>, level: &Level) -> Row {
        popover::surface(self.theme, self.metrics)
            .id(id)
            .role(Role::Menu)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .overflow_y_scroll()
            .track_scroll(&level.scroll)
    }

    fn bind<C: Copy + 'static, H: Host<C, NESTED>, const NESTED: bool>(
        &self,
        view: crate::Stack<crate::Identified>,
        cx: &Context<H>,
    ) -> crate::Stack<crate::Identified> {
        view.key_context(super::KEY_CONTEXT)
            .track_focus(self.focus)
            .on_action(cx.listener(|host, _: &DismissMenu, window, cx| {
                if NESTED && host.menu().is_some_and(Menu::close_submenu) {
                    cx.notify();
                } else {
                    host.finish(None, window, cx);
                }
            }))
            .on_action(cx.listener(|host, _: &HighlightPrevious, _, cx| {
                update::<C, _, NESTED>(host, cx, |menu| menu.move_highlight(false));
            }))
            .on_action(cx.listener(|host, _: &HighlightNext, _, cx| {
                update::<C, _, NESTED>(host, cx, |menu| menu.move_highlight(true));
            }))
            .on_action(cx.listener(|host, _: &HighlightFirst, _, cx| {
                update::<C, _, NESTED>(host, cx, |menu| menu.highlight_end(false));
            }))
            .on_action(cx.listener(|host, _: &HighlightLast, _, cx| {
                update::<C, _, NESTED>(host, cx, |menu| menu.highlight_end(true));
            }))
            .on_key_down(cx.listener(|host, event, window, cx| {
                type_to_find::<C, _, NESTED>(host, event, window, cx);
            }))
            .on_action(cx.listener(|host, _: &ConfirmHighlighted, window, cx| {
                activate::<C, _, NESTED>(host, None, window, cx);
            }))
    }

    pub fn list<C: Copy + 'static, H: Host<C, false>>(
        &self,
        menu: &FlatMenu<C>,
        list: List,
        window: &Window,
        cx: &Context<H>,
        decorate: impl Fn(
            C,
            SharedString,
            crate::Stack<crate::Identified>,
        ) -> crate::Stack<crate::Identified>,
    ) -> crate::Stack<crate::Identified> {
        let Self {
            theme, metrics: m, ..
        } = *self;
        let style = crate::Style::new(theme.clone(), m);
        let (id, anchored) = match list {
            List::Anchored(id) => (id, true),
            List::Pointer(id) => (id, false),
        };
        let level = &menu.levels[0];
        let mut panel = self.surface(id, level).debug_selector(move || id.into());
        let viewport = window.viewport_size();
        if anchored {
            panel = panel
                .when_some(
                    menu.items.first().filter(|item| item.is_heading()),
                    |view, header| view.aria_label(header.label.clone()),
                )
                .max_h((viewport.height - m.scaled(40.0)).max(px(0.0)));
        } else {
            let width = m
                .scaled(220.0)
                .min((viewport.width - px(16.0)).max(px(0.0)));
            let origin = clamp(
                menu.position,
                gpui::size(width, height(&menu.items, m)),
                viewport,
            );
            panel = panel
                .accessibility_id(id)
                .absolute()
                .left(origin.x)
                .top(origin.y)
                .w(width)
                .max_h((viewport.height - px(16.0)).max(px(0.0)))
                .on_mouse_down_out(
                    cx.listener(|host, _, window, cx| host.finish(None, window, cx)),
                );
        }
        for (index, item) in menu.items.iter().enumerate() {
            if item.separator_before {
                panel = panel.child(popover::divider(theme, m));
            }
            let Some(command) = item.command() else {
                panel = panel.child(popover::header(theme, m).child(item.label.clone()));
                continue;
            };
            let highlighted = level.highlighted == Some(index);
            let row = popover::menu_row(theme, m, (id, index), !item.disabled, highlighted)
                .map(|row| follow_pointer::<C, _, false>(row, 0, index, cx))
                .text_size(m.font_emphasis())
                .when(item.destructive && !item.disabled, |row| {
                    row.text_color(theme.readable(theme.danger))
                })
                .when(!anchored, Styled::truncate)
                .when(!item.disabled && anchored, |row| {
                    row.focus_visible(|focus| focus.shadow(focus_ring(&style, true)))
                })
                .map(|row| item.semantics(row, highlighted));
            let row = crate::Stack::from_element(&style, row).when(!item.disabled, |row| {
                let click = cx.listener(move |host, _, window, cx| {
                    activate::<C, _, false>(host, Some((0, index)), window, cx);
                });
                if anchored {
                    row.on_activate(click)
                } else {
                    row.on_accessible_click(click)
                }
            });
            let row = decorate(command, item.label.clone(), row);
            panel = panel.child(row.when_some(item.checked, |row, checked| {
                row.child(div().flex_1().min_w(m.spacing6())).child(
                    center(div()).size(m.scaled(ICON)).when(checked, |slot| {
                        let fill = popover::row_fill(theme, highlighted);
                        slot.child(popover::current_mark(theme, m, fill))
                    }),
                )
            }));
        }
        self.bind::<C, _, false>(crate::Stack::from_element(&style, panel), cx)
    }

    pub fn render<C: Copy + 'static, H: Host<C>>(
        &self,
        menu: &Menu<C>,
        minimum: f32,
        shortcut: impl Fn(C, &App) -> Option<String>,
        mark: impl Fn() -> Option<AnyElement>,
        window: &Window,
        cx: &Context<H>,
    ) -> AnyElement {
        let m = self.metrics;
        let viewport = window.viewport_size();
        let mut layer = self
            .bind::<C, _, true>(
                crate::Stack::block(&crate::Style::new(self.theme.clone(), m))
                    .id("menu-layer")
                    .role(Role::Group)
                    .label(tr!("Menu"))
                    .absolute()
                    .top(crate::Length::ZERO)
                    .left(crate::Length::ZERO),
                cx,
            )
            .on_action(cx.listener(|host, _: &OpenSubmenu, _, cx| {
                update(host, cx, Menu::<C>::open_submenu);
            }))
            .on_action(cx.listener(|host, _: &CloseSubmenu, _, cx| {
                update(host, cx, Menu::<C>::close_submenu);
            }));
        let mut panels: Vec<Bounds<Pixels>> = Vec::new();
        let mut items = menu.items.as_slice();
        let mut opener: Option<Pixels> = None;
        for (level, state) in menu.levels.iter().enumerate() {
            let shortcuts: Vec<_> = items
                .iter()
                .map(|item| {
                    item.command()
                        .and_then(|command| shortcut(command, cx))
                        .map(SharedString::from)
                })
                .collect();
            let panel = Panel {
                level,
                items,
                state,
                has_child: level + 1 < menu.levels.len(),
                columns: Columns::of(items),
                shortcuts,
            };
            let mut size = panel.dimensions(if level == 0 { minimum } else { 180.0 }, m, window);
            if let Some(control) = menu.rises_from.filter(|_| level == 0) {
                size.height = size.height.min(popover::height_above(control));
            }
            let origin = match (panels.last(), opener) {
                (Some(parent), Some(row)) => submenu_origin(*parent, row, size, viewport, m),
                _ => match (menu.rises_from, menu.drops_from) {
                    (Some(control), _) => popover::above_origin(control, size, viewport),
                    (None, Some(control)) => popover::dropdown_origin(control, size, viewport),
                    (None, None) => clamp(menu.position, size, viewport),
                },
            };
            let bounds = Bounds::new(origin, size);
            panels.push(bounds);
            layer = layer.child(panel.render(bounds, self, cx));
            let Some((index, children)) = state.highlighted.and_then(|index| {
                items
                    .get(index)
                    .and_then(Item::submenu_items)
                    .map(|children| (index, children))
            }) else {
                break;
            };
            opener = Some(
                bounds.top()
                    + px(1.0)
                    + m.scaled(popover::PADDING)
                    + row_offset(items, index, m)
                    + state.scroll.offset().y,
            );
            items = children;
        }
        for bounds in &panels {
            layer = layer.child(
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .children(mark()),
            );
        }
        *menu.panels.borrow_mut() = panels;
        layer.into_any_element()
    }
}

struct Panel<'a, C> {
    level: usize,
    items: &'a [Item<C>],
    state: &'a Level,
    has_child: bool,
    columns: Columns,
    shortcuts: Vec<Option<SharedString>>,
}

impl<C: Copy + 'static> Panel<'_, C> {
    fn render<H: Host<C>>(
        &self,
        bounds: Bounds<Pixels>,
        popup: &Popup,
        cx: &Context<H>,
    ) -> AnyElement {
        let level = self.level;
        let m = popup.metrics;
        let theme = popup.theme;
        let name = if level == 0 {
            "context-menu".to_owned()
        } else {
            format!("context-submenu-{level}")
        };

        let mut panel = popup
            .surface(SharedString::from(name.clone()), self.state)
            .debug_selector(move || name)
            .aria_label(tr!("Menu"))
            .on_mouse_move(cx.listener(|host, event: &MouseMoveEvent, _, _| {
                if let Some(menu) = host.menu() {
                    menu.pointer = Some(event.position);
                }
            }))
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height);
        for (index, (item, shortcut)) in self.items.iter().zip(&self.shortcuts).enumerate() {
            if item.separator_before {
                panel = panel.child(v_flex().flex_none().child(popover::divider(theme, m)));
            }
            panel = panel.child(item.render(self, index, shortcut.clone(), popup, cx));
        }
        panel.into_any_element()
    }
}

fn follow_pointer<C: Copy + 'static, H: Host<C, NESTED>, const NESTED: bool>(
    row: Row,
    level: usize,
    index: usize,
    cx: &Context<H>,
) -> Row {
    row.on_mouse_move(cx.listener(move |host, event: &MouseMoveEvent, _, cx| {
        hover::<C, _, NESTED>(host, level, index, event.position, cx);
    }))
    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
    .on_hover(cx.listener(move |host, hovered: &bool, _, cx| {
        if !*hovered {
            update::<C, _, NESTED>(host, cx, |menu| menu.leave(level, index));
        }
    }))
}

fn center(slot: gpui::Div) -> gpui::Div {
    slot.flex().flex_none().items_center().justify_center()
}

impl<C, const NESTED: bool> Item<C, NESTED> {
    fn semantics(&self, row: Row, highlighted: bool) -> Row {
        row.role(if self.checked.is_some() {
            Role::MenuItemCheckBox
        } else {
            Role::MenuItem
        })
        .aria_label(self.label.clone())
        .aria_disabled(self.disabled)
        .aria_selected(highlighted)
        .when_some(self.checked, |row, checked| {
            row.aria_toggled(toggled(checked))
        })
    }
}

impl<C: Copy + 'static> Item<C> {
    #[allow(clippy::too_many_lines, reason = "One menu row and its placement")]
    fn render<H: Host<C>>(
        &self,
        panel: &Panel<C>,
        index: usize,
        shortcut: Option<SharedString>,
        popup: &Popup,
        cx: &Context<H>,
    ) -> AnyElement {
        let m = popup.metrics;
        let theme = popup.theme;
        let level = panel.level;
        let columns = panel.columns;
        let highlighted = panel.state.highlighted == Some(index);
        let enabled = !self.disabled;
        let name = if level == 0 {
            format!("menu-item-{index}")
        } else {
            format!("menu-item-{level}-{index}")
        };
        if self.is_heading() {
            let label = self.label.clone();
            return popover::header(theme, m)
                .debug_selector(move || format!("menu-heading-{label}"))
                .items_end()
                .h(m.scaled(popover::ROW_HEIGHT))
                .pb(m.spacing1())
                .truncate()
                .child(accessibility::label(
                    SharedString::from(format!("menu-heading-{level}-{index}")),
                    self.label.clone(),
                ))
                .into_any_element();
        }
        popover::menu_row(
            theme,
            m,
            SharedString::from(name.clone()),
            enabled,
            highlighted,
        )
        .debug_selector(move || name)
        .map(|row| self.semantics(row, highlighted))
        .when(self.submenu_items().is_some(), |row| {
            row.aria_expanded(highlighted && panel.has_child)
        })
        .font_weight(FontWeight::NORMAL)
        .text_size(m.font_emphasis())
        .when(columns.swatches, |row| {
            row.child(
                self.part("swatch")
                    .flex_none()
                    .size(m.scaled(SWATCH))
                    .rounded_full()
                    .when_some(self.swatch, |dot, color| {
                        dot.bg(color)
                            .border_1()
                            .border_color(theme.border_solid().blend(theme.surface))
                    }),
            )
        })
        .when(columns.icons, |row| row.child(self.leading_icon(popup)))
        .child(
            self.part("label")
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .when(self.destructive && enabled, |label| {
                    label.text_color(theme.readable(theme.danger))
                })
                .child(self.label.clone()),
        )
        .when_some(shortcut, |row, shortcut| {
            row.child(
                self.part("shortcut")
                    .flex_none()
                    .whitespace_nowrap()
                    .text_size(m.font_body())
                    .text_color(if enabled {
                        theme.fg_at_least(0.75)
                    } else {
                        theme.fg
                    })
                    .child(shortcut),
            )
        })
        .when(columns.marks && self.submenu_items().is_none(), |row| {
            row.child(self.trailing_mark(highlighted && enabled, popup))
        })
        .when(self.submenu_items().is_some(), |row| {
            row.child(self.chevron(columns.marks, highlighted, popup))
        })
        .map(|row| follow_pointer::<C, _, true>(row, level, index, cx))
        .when(enabled, |row| {
            row.on_press(cx.listener(move |host, _, window, cx| {
                activate::<C, _, true>(host, Some((level, index)), window, cx);
            }))
        })
        .into_any_element()
    }

    fn leading_icon(&self, popup: &Popup) -> gpui::Div {
        let m = popup.metrics;
        let size = m.scaled(ICON);
        let slot = center(self.part("icon")).size(size);
        match &self.icon {
            Some(MenuIcon::Image(image)) => slot.child(gpui::img(image.clone()).size(size)),
            Some(MenuIcon::Glyph(icon)) => {
                slot.child(IconGlyph::new(*icon, m.icon_md(), popup.theme.fg_muted))
            }
            Some(MenuIcon::Drawn(draw)) => slot.child(draw(m.icon_md(), popup.theme.fg_muted)),
            None => slot,
        }
    }

    fn trailing_mark(&self, highlighted: bool, popup: &Popup) -> gpui::Div {
        let m = popup.metrics;
        let theme = popup.theme;
        let slot = center(self.part("trailing")).size(m.scaled(ICON));
        match (self.checkmark, self.checked) {
            (Checkmark::Check, Some(true)) => {
                let fill = popover::row_fill(theme, highlighted);
                slot.child(popover::current_mark(theme, m, fill))
            }
            (Checkmark::Checkbox, Some(checked)) => slot.child(checkbox_mark(
                &crate::Style::new(theme.clone(), m),
                toggled(checked),
                None,
            )),
            _ => slot,
        }
    }

    fn part(&self, part: &'static str) -> gpui::Div {
        let label = self.label.clone();
        div().debug_selector(move || format!("menu-{part}-{label}"))
    }

    fn chevron(&self, in_marks: bool, highlighted: bool, popup: &Popup) -> gpui::Div {
        let theme = popup.theme;
        let color = if highlighted || self.disabled {
            theme.fg
        } else {
            theme.fg_muted
        };
        let size = popup.metrics.scaled(CHEVRON);
        center(self.part("chevron"))
            .size(if in_marks {
                popup.metrics.scaled(ICON)
            } else {
                size
            })
            .child(IconGlyph::new(Icon::ChevronRight, size, color))
    }
}

#[derive(Clone, Copy)]
struct Columns {
    swatches: bool,
    icons: bool,
    marks: bool,
}

impl Columns {
    fn of<C>(items: &[Item<C>]) -> Self {
        Self {
            swatches: items.iter().any(|item| item.swatch.is_some()),
            icons: items.iter().any(|item| item.icon.is_some()),
            marks: items.iter().any(|item| item.checked.is_some()),
        }
    }
}

impl<C: Copy> Panel<'_, C> {
    fn dimensions(&self, minimum: f32, m: Metrics, window: &Window) -> Size<Pixels> {
        let columns = self.columns;
        let mut width = m.scaled(minimum);
        let mut style = window.text_style();
        let mut measure = |text: &SharedString, font_size, weight| {
            style.font_weight = weight;
            window
                .text_system()
                .shape_line(text.clone(), font_size, &[style.to_run(text.len())], None)
                .width
                .ceil()
        };

        let leading = [
            (columns.swatches, SWATCH),
            (columns.icons, ICON),
            (columns.marks, ICON),
        ]
        .into_iter()
        .filter(|(visible, _)| *visible)
        .fold(px(0.0), |width, (_, size)| {
            width + m.scaled(size + popover::ROW_PADDING)
        });
        let insets = m.scaled(popover::ROW_PADDING + popover::PADDING) * 2.0 + px(2.0);
        for (item, shortcut) in self.items.iter().zip(&self.shortcuts) {
            if item.is_heading() {
                width =
                    width.max(insets + measure(&item.label, m.font_footnote(), FontWeight::MEDIUM));
                continue;
            }
            let mut row_width =
                insets + leading + measure(&item.label, m.font_emphasis(), FontWeight::NORMAL);
            if let Some(shortcut) = shortcut {
                row_width += m.scaled(popover::ROW_PADDING)
                    + measure(shortcut, m.font_body(), FontWeight::NORMAL);
            }
            if item.submenu_items().is_some() && !columns.marks {
                row_width += m.scaled(CHEVRON + popover::ROW_PADDING);
            }
            width = width.max(row_width);
        }
        let viewport = window.viewport_size();
        gpui::size(
            width.min((viewport.width - px(16.0)).max(px(0.0))),
            height(self.items, m).min((viewport.height - px(16.0)).max(px(0.0))),
        )
    }
}

fn count(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn separator_height(m: Metrics) -> Pixels {
    px(1.0) + m.spacing2() * 2.0
}

fn height<C, const NESTED: bool>(items: &[Item<C, NESTED>], m: Metrics) -> Pixels {
    let rows = count(items.len());
    let separators = count(items.iter().filter(|item| item.separator_before).count());
    m.scaled(popover::PADDING) * 2.0
        + m.scaled(popover::ROW_HEIGHT) * rows
        + separator_height(m) * separators
        + m.scaled(popover::ROW_GAP) * (rows + separators - 1.0).max(0.0)
        + px(2.0)
}

fn row_offset<C>(items: &[Item<C>], index: usize, m: Metrics) -> Pixels {
    let separators = count(super::child_index(items, index) - index);
    (m.scaled(popover::ROW_HEIGHT) + m.scaled(popover::ROW_GAP)) * count(index)
        + (separator_height(m) + m.scaled(popover::ROW_GAP)) * separators
}

fn submenu_origin(
    parent: Bounds<Pixels>,
    row_top: Pixels,
    size: Size<Pixels>,
    viewport: Size<Pixels>,
    m: Metrics,
) -> Point<Pixels> {
    let overlap = m.scaled(popover::PADDING);
    let right = parent.right() - overlap;
    let x = if right + size.width <= viewport.width - px(8.0) {
        right
    } else {
        parent.left() + overlap - size.width
    };
    clamp(
        point(x, row_top - m.scaled(popover::PADDING) - px(1.0)),
        size,
        viewport,
    )
}
