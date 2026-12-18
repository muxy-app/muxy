use crate::accessibility::{self, OnPress};
use crate::components::{ButtonInteraction, IconGlyph};
use crate::icon::Icon;
use crate::popover::{self, clamp_to_viewport as clamp};
use crate::theme::{Metrics, Theme};
use crate::tr;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseMoveEvent, ParentElement, Pixels, Point, Role, SharedString, Size,
    StatefulInteractiveElement, Styled, Toggled, Window, div, point, px,
};

use super::{
    CloseSubmenu, ConfirmHighlighted, DismissMenu, HighlightNext, HighlightPrevious, Host, Item,
    Level, Menu, MenuIcon, OpenSubmenu, Trailing, activate, hover, update,
};

type Row = gpui::Stateful<gpui::Div>;

#[derive(Debug, Clone, Copy)]
pub enum List {
    Anchored(&'static str),
    Pointer(&'static str),
}

const CHECKMARK: f32 = 12.0;
const SWATCH: f32 = 10.0;
const CHEVRON: f32 = 10.0;
const ICON: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
pub struct Popup<'a> {
    pub theme: &'a Theme,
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

    fn bind<C: Copy + 'static, H: Host<C>>(&self, view: Row, cx: &Context<H>) -> Row {
        view.key_context("Menu")
            .track_focus(self.focus)
            .on_action(cx.listener(|host, _: &DismissMenu, window, cx| {
                if host.menu().is_some_and(Menu::<C>::close_submenu) {
                    cx.notify();
                } else {
                    host.finish(None, window, cx);
                }
            }))
            .on_action(cx.listener(|host, _: &HighlightPrevious, _, cx| {
                update::<C, _>(host, cx, |menu| menu.move_highlight(false));
            }))
            .on_action(cx.listener(|host, _: &HighlightNext, _, cx| {
                update::<C, _>(host, cx, |menu| menu.move_highlight(true));
            }))
            .on_action(cx.listener(|host, _: &ConfirmHighlighted, window, cx| {
                activate::<C, _>(host, None, window, cx);
            }))
            .on_action(cx.listener(|host, _: &OpenSubmenu, _, cx| {
                update(host, cx, Menu::<C>::open_submenu);
            }))
            .on_action(cx.listener(|host, _: &CloseSubmenu, _, cx| {
                update(host, cx, Menu::<C>::close_submenu);
            }))
    }

    pub fn list<C: Copy + 'static, H: Host<C>>(
        &self,
        menu: &Menu<C>,
        list: List,
        window: &Window,
        cx: &Context<H>,
        decorate: impl Fn(C, SharedString, Row) -> Row,
    ) -> Row {
        let Self {
            theme, metrics: m, ..
        } = *self;
        let (List::Anchored(id) | List::Pointer(id)) = list;
        let level = &menu.levels[0];
        let panel = self.surface(id, level).debug_selector(move || id.into());
        let mut panel = self.bind::<C, _>(panel, cx);
        let viewport = window.viewport_size();
        if matches!(list, List::Anchored(_)) {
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
            if item.is_heading() {
                panel = panel.child(popover::header(theme, m).child(item.label.clone()));
                continue;
            }
            let Some(command) = item.command() else {
                continue;
            };
            let row = popover::row(
                theme,
                m,
                (id, index),
                !item.disabled,
                level.highlighted == Some(index),
            )
            .role(Role::MenuItem)
            .when(!item.disabled, |row| {
                let click = cx.listener(move |host, _, window, cx| {
                    activate::<C, _>(host, Some((0, index)), window, cx);
                });
                if matches!(list, List::Anchored(_)) {
                    row.button_interaction(click)
                } else {
                    row.on_press(click)
                }
            });
            panel = panel.child(decorate(command, item.label.clone(), row));
        }
        panel
    }

    pub fn choice(
        &self,
        row: Row,
        icon: impl IntoElement,
        title: SharedString,
        checked: bool,
    ) -> Row {
        let m = self.metrics;
        let check = IconGlyph::new(Icon::Check, m.font_footnote(), self.theme.accent);
        row.aria_label(title.clone())
            .when(checked, |row| row.aria_toggled(Toggled::True))
            .child(icon)
            .child(div().text_size(m.font_body()).child(title))
            .child(div().flex_1().min_w(m.spacing6()))
            .child(div().opacity(if checked { 1.0 } else { 0.0 }).child(check))
    }

    pub fn detail(
        &self,
        row: Row,
        icon: Icon,
        label: SharedString,
        description: &str,
        marked: bool,
    ) -> Row {
        let m = self.metrics;
        let detail = div()
            .text_size(m.font_caption())
            .text_color(self.theme.fg_muted)
            .child(description.to_owned());
        row.aria_label(label.clone())
            .aria_description(description.to_owned())
            .h(m.scaled(44.0))
            .child(IconGlyph::new(icon, m.icon_md(), self.theme.fg))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(m.spacing1())
                    .child(label)
                    .child(detail),
            )
            .child(div().flex_1().min_w(m.spacing6()))
            .when(marked, |row| {
                row.child(
                    div()
                        .size(m.scaled(6.0))
                        .rounded_full()
                        .bg(self.theme.accent),
                )
            })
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
        let mut layer = self.bind::<C, _>(
            div()
                .id("menu-layer")
                .role(Role::Group)
                .aria_label(tr!("Menu"))
                .absolute()
                .top_0()
                .left_0(),
            cx,
        );
        let mut panels: Vec<Bounds<Pixels>> = Vec::new();
        let mut items = menu.items.as_slice();
        let mut opener: Option<Pixels> = None;
        for (level, state) in menu.levels.iter().enumerate() {
            let shortcuts: Vec<_> = items
                .iter()
                .map(|item| item.command().and_then(|command| shortcut(command, cx)))
                .collect();
            let size = dimensions(
                items,
                &shortcuts,
                if level == 0 { minimum } else { 180.0 },
                m,
                window,
            );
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
            layer = layer.child(panel(level, items, state, &shortcuts, bounds, self, cx));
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

fn panel<C: Copy + 'static, H: Host<C>>(
    level: usize,
    items: &[Item<C>],
    state: &Level,
    shortcuts: &[Option<String>],
    bounds: Bounds<Pixels>,
    popup: &Popup,
    cx: &Context<H>,
) -> AnyElement {
    let m = popup.metrics;
    let theme = popup.theme;
    let name = if level == 0 {
        "context-menu".to_owned()
    } else {
        format!("context-submenu-{level}")
    };
    let columns = Columns::of(items);
    let mut panel = popup
        .surface(SharedString::from(name.clone()), state)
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
    for (index, (item, shortcut)) in items.iter().zip(shortcuts).enumerate() {
        if item.separator_before {
            panel = panel.child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .child(popover::divider(theme, m)),
            );
        }
        panel = panel.child(item.render(
            level,
            index,
            state.highlighted == Some(index),
            shortcut.clone(),
            columns,
            popup,
            cx,
        ));
    }
    panel.into_any_element()
}

fn center(slot: gpui::Div) -> gpui::Div {
    slot.flex().flex_none().items_center().justify_center()
}

impl<C: Copy + 'static> Item<C> {
    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "One menu row and its placement"
    )]
    fn render<H: Host<C>>(
        &self,
        level: usize,
        index: usize,
        highlighted: bool,
        shortcut: Option<String>,
        columns: Columns,
        popup: &Popup,
        cx: &Context<H>,
    ) -> AnyElement {
        let m = popup.metrics;
        let theme = popup.theme;
        let enabled = !self.disabled;
        let name = if level == 0 {
            format!("menu-item-{index}")
        } else {
            format!("menu-item-{level}-{index}")
        };
        if self.is_heading() {
            return self
                .part("heading")
                .flex()
                .flex_none()
                .items_end()
                .h(m.scaled(popover::ROW_HEIGHT))
                .px(m.scaled(popover::ROW_PADDING))
                .pb(m.spacing1())
                .text_size(m.font_footnote())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.fg_muted)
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
        .role(if self.toggled().is_some() {
            Role::MenuItemCheckBox
        } else {
            Role::MenuItem
        })
        .aria_label(self.label.clone())
        .aria_disabled(!enabled)
        .aria_selected(highlighted)
        .when_some(self.toggled(), |row, checked| {
            row.aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
        })
        .when(self.submenu_items().is_some(), |row| {
            row.aria_expanded(highlighted)
        })
        .font_weight(FontWeight::NORMAL)
        .when(columns.checkmarks, |row| {
            row.child(center(div()).w(m.scaled(CHECKMARK)).when(
                self.checked == Some(true),
                |mark| {
                    mark.child(self.part("check").flex().child(IconGlyph::new(
                        Icon::Check,
                        m.font_caption(),
                        theme.fg,
                    )))
                },
            ))
        })
        .when(columns.swatches, |row| {
            row.child(
                self.part("swatch")
                    .flex_none()
                    .size(m.scaled(SWATCH))
                    .rounded_full()
                    .when_some(self.swatch, Styled::bg),
            )
        })
        .when(columns.icons, |row| row.child(self.leading_icon(popup)))
        .child(
            self.part("label")
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .child(self.label.clone()),
        )
        .when_some(shortcut, |row, shortcut| {
            row.child(
                self.part("shortcut")
                    .flex_none()
                    .whitespace_nowrap()
                    .text_size(m.font_footnote())
                    .text_color(if enabled {
                        theme.fg_muted
                    } else {
                        theme.fg_dim
                    })
                    .child(shortcut),
            )
        })
        .when(columns.trailing, |row| row.child(self.trailing_mark(popup)))
        .when(self.submenu_items().is_some(), |row| {
            row.child(self.chevron(highlighted, popup))
        })
        .on_mouse_move(cx.listener(move |host, event: &MouseMoveEvent, _, cx| {
            hover::<C, _>(host, level, index, event.position, cx);
        }))
        .on_hover(cx.listener(move |host, hovered: &bool, _, cx| {
            if !*hovered {
                update::<C, _>(host, cx, |menu| menu.leave(level, index));
            }
        }))
        .when(enabled, |row| {
            row.on_press(cx.listener(move |host, _, window, cx| {
                activate::<C, _>(host, Some((level, index)), window, cx);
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
            None => slot,
        }
    }

    fn trailing_mark(&self, popup: &Popup) -> gpui::Div {
        let m = popup.metrics;
        let theme = popup.theme;
        let slot = center(self.part("trailing")).size(m.scaled(ICON));
        match self.trailing {
            Some(Trailing::Check(true)) => slot.child(IconGlyph::new(
                Icon::Check,
                m.font_caption(),
                theme.fg_muted,
            )),
            Some(Trailing::Checkbox(checked)) => slot.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(m.scaled(ICON))
                    .rounded(m.radius_sm())
                    .when(checked, |box_| {
                        box_.bg(theme.accent).child(IconGlyph::new(
                            Icon::Check,
                            m.font_xs(),
                            theme.accent_foreground,
                        ))
                    })
                    .when(!checked, |box_| {
                        box_.border(m.scaled(1.5)).border_color(theme.fg_dim)
                    }),
            ),
            Some(Trailing::Check(false)) | None => slot,
        }
    }

    fn part(&self, part: &'static str) -> gpui::Div {
        let label = self.label.clone();
        div().debug_selector(move || format!("menu-{part}-{label}"))
    }

    fn chevron(&self, highlighted: bool, popup: &Popup) -> gpui::Div {
        let theme = popup.theme;
        let color = match (self.disabled, highlighted) {
            (true, _) => theme.fg_dim,
            (false, true) => theme.fg,
            (false, false) => theme.fg_muted,
        };
        self.part("chevron")
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .w(popup.metrics.scaled(CHEVRON))
            .child(IconGlyph::new(
                Icon::ChevronRight,
                popup.metrics.font_xs(),
                color,
            ))
    }
}

#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools, reason = "Independent menu columns")]
struct Columns {
    checkmarks: bool,
    swatches: bool,
    icons: bool,
    trailing: bool,
}

impl Columns {
    fn of<C>(items: &[Item<C>]) -> Self {
        Self {
            checkmarks: items.iter().any(|item| item.checked.is_some()),
            swatches: items.iter().any(|item| item.swatch.is_some()),
            icons: items.iter().any(|item| item.icon.is_some()),
            trailing: items.iter().any(|item| item.trailing.is_some()),
        }
    }
}

fn dimensions<C: Copy>(
    items: &[Item<C>],
    shortcuts: &[Option<String>],
    minimum: f32,
    m: Metrics,
    window: &Window,
) -> Size<Pixels> {
    let mut width = m.scaled(minimum);
    let mut style = window.text_style();
    style.font_weight = FontWeight::NORMAL;
    let measure = |text: &str, font_size| {
        window
            .text_system()
            .shape_line(
                text.to_owned().into(),
                font_size,
                &[style.to_run(text.len())],
                None,
            )
            .width
            .ceil()
    };
    let columns = Columns::of(items);
    let leading = [
        (columns.checkmarks, CHECKMARK),
        (columns.swatches, SWATCH),
        (columns.icons, ICON),
        (columns.trailing, ICON),
    ]
    .into_iter()
    .filter(|(visible, _)| *visible)
    .fold(px(0.0), |width, (_, size)| {
        width + m.scaled(size + popover::ROW_PADDING)
    });
    for (item, shortcut) in items.iter().zip(shortcuts) {
        let mut row_width = measure(&item.label, m.font_body())
            + leading
            + m.scaled(popover::ROW_PADDING) * 2.0
            + m.scaled(popover::PADDING) * 2.0
            + px(2.0);
        if let Some(shortcut) = shortcut {
            row_width += m.scaled(popover::ROW_PADDING) + measure(shortcut, m.font_footnote());
        }
        if item.submenu_items().is_some() {
            row_width += m.scaled(CHEVRON + popover::ROW_PADDING);
        }
        width = width.max(row_width);
    }
    let viewport = window.viewport_size();
    gpui::size(
        width.min((viewport.width - px(16.0)).max(px(0.0))),
        height(items, m).min((viewport.height - px(16.0)).max(px(0.0))),
    )
}

fn count(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn separator_height(m: Metrics) -> Pixels {
    px(1.0) + m.spacing2() * 2.0
}

fn height<C>(items: &[Item<C>], m: Metrics) -> Pixels {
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
