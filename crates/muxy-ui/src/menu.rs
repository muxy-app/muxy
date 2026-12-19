use std::cell::RefCell;
use std::time::Duration;

use gpui::{Bounds, Context, Hsla, Pixels, Point, SharedString, Task, Window, actions, px};
use muxy_core::shortcuts::ShortcutId;

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "Native menu actions are handled on the main dispatch queue"
)]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::show_native;
mod render;
pub use render::{List, Popup};

pub type FlatMenu<C> = Menu<C, false>;

actions!(
    menu,
    [
        DismissMenu,
        HighlightPrevious,
        HighlightNext,
        ConfirmHighlighted,
        OpenSubmenu,
        CloseSubmenu
    ]
);

pub fn register_shortcuts(registry: &mut crate::shortcuts::Registry<'_>) {
    registry.register(ShortcutId::MenuDismissMenu, &DismissMenu);
    registry.register(ShortcutId::MenuHighlightPrevious, &HighlightPrevious);
    registry.register(ShortcutId::MenuHighlightNext, &HighlightNext);
    registry.register(ShortcutId::MenuConfirmHighlighted, &ConfirmHighlighted);
    registry.register(ShortcutId::MenuOpenSubmenu, &OpenSubmenu);
    registry.register(ShortcutId::MenuCloseSubmenu, &CloseSubmenu);
}

const SUBMENU_GRACE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug)]
#[must_use]
pub struct Item<C, const NESTED: bool = true> {
    label: SharedString,
    kind: Kind<C, NESTED>,
    disabled: bool,
    checked: Option<bool>,
    checkmark: Checkmark,
    swatch: Option<Hsla>,
    icon: Option<MenuIcon>,
    separator_before: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checkmark {
    Leading,
    WhenChecked,
    Trailing,
    Checkbox,
}

#[derive(Clone)]
pub enum MenuIcon {
    Image(std::sync::Arc<gpui::RenderImage>),
    Glyph(crate::icon::Icon),
}

impl std::fmt::Debug for MenuIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Image(_) => f.write_str("Image"),
            Self::Glyph(icon) => f.debug_tuple("Glyph").field(icon).finish(),
        }
    }
}

#[derive(Clone, Debug)]
enum Kind<C, const NESTED: bool> {
    Action(C),
    Submenu(Vec<Item<C, NESTED>>),
    Heading,
}

impl<C: Copy> Item<C> {
    pub fn checkmark(mut self, checkmark: Checkmark) -> Self {
        self.checkmark = checkmark;
        self
    }

    pub fn swatch(mut self, color: Hsla) -> Self {
        self.swatch = Some(color);
        self
    }

    pub fn icon(mut self, icon: MenuIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn submenu(label: impl Into<SharedString>, items: Vec<Self>) -> Self {
        Self::new(label, Kind::Submenu(items))
    }
}

impl<C: Copy, const NESTED: bool> Item<C, NESTED> {
    pub fn action(label: impl Into<SharedString>, command: C) -> Self {
        Self::new(label, Kind::Action(command))
    }

    pub fn heading(label: impl Into<SharedString>) -> Self {
        Self::new(label, Kind::Heading).enabled(false)
    }

    fn new(label: impl Into<SharedString>, kind: Kind<C, NESTED>) -> Self {
        Self {
            label: label.into(),
            kind,
            disabled: false,
            checked: None,
            checkmark: Checkmark::Leading,
            swatch: None,
            icon: None,
            separator_before: false,
        }
    }

    pub fn checked_if(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.disabled = !enabled || self.is_heading();
        self
    }

    pub fn separated_if(mut self, separate: bool) -> Self {
        self.separator_before = separate;
        self
    }

    fn is_heading(&self) -> bool {
        matches!(self.kind, Kind::Heading)
    }

    pub fn command(&self) -> Option<C> {
        match self.kind {
            Kind::Action(command) => Some(command),
            Kind::Submenu(_) | Kind::Heading => None,
        }
    }

    pub fn submenu_items(&self) -> Option<&[Self]> {
        match &self.kind {
            Kind::Action(_) | Kind::Heading => None,
            Kind::Submenu(items) => Some(items),
        }
    }
}

#[derive(Debug)]
#[must_use]
pub struct Menu<C, const NESTED: bool = true> {
    pub items: Vec<Item<C, NESTED>>,
    pub position: Point<Pixels>,
    pub drops_from: Option<Bounds<Pixels>>,
    pub rises_from: Option<Bounds<Pixels>>,
    pub returns_focus_to: Option<gpui::WeakFocusHandle>,
    levels: Vec<Level>,
    pointer: Option<Point<Pixels>>,
    grace: Option<(usize, usize, Task<()>)>,
    panels: RefCell<Vec<Bounds<Pixels>>>,
}

#[derive(Debug, Default)]
struct Level {
    highlighted: Option<usize>,
    scroll: gpui::ScrollHandle,
}

impl<C: Copy, const NESTED: bool> Menu<C, NESTED> {
    pub fn new(items: Vec<Item<C, NESTED>>, position: Point<Pixels>) -> Self {
        Self {
            items,
            position,
            drops_from: None,
            rises_from: None,
            returns_focus_to: None,
            levels: vec![Level::default()],
            pointer: None,
            grace: None,
            panels: RefCell::default(),
        }
    }

    pub fn highlight_first(mut self) -> Self {
        self.move_highlight(true);
        self
    }

    fn items_at(&self, level: usize) -> Option<&[Item<C, NESTED>]> {
        let (_, parents) = self.levels.get(..=level)?.split_last()?;
        parents
            .iter()
            .try_fold(self.items.as_slice(), |items, parent| {
                items.get(parent.highlighted?)?.submenu_items()
            })
    }

    fn item(&self, level: usize, index: usize) -> Option<&Item<C, NESTED>> {
        self.items_at(level)?.get(index)
    }

    fn active(&self) -> usize {
        self.levels
            .iter()
            .rposition(|level| level.highlighted.is_some())
            .unwrap_or(0)
    }

    fn highlighted_item(&self) -> Option<&Item<C, NESTED>> {
        let level = self.active();
        self.item(level, self.levels[level].highlighted?)
    }

    fn move_highlight(&mut self, forward: bool) -> bool {
        self.grace = None;
        let level = self.active();
        let Some(items) = self.items_at(level) else {
            return false;
        };
        let n = items.len();
        let start = self.levels[level]
            .highlighted
            .map_or(0, |i| i + usize::from(forward));
        let index = (0..n)
            .map(|step| {
                if forward {
                    (start + step) % n
                } else {
                    (start + n - 1 - step) % n
                }
            })
            .find(|&i| !items[i].disabled);
        let child = index.map(|i| child_index(items, i));
        self.levels.truncate(level + 1);
        self.levels[level].highlighted = index;
        if let Some(child) = child {
            self.levels[level].scroll.scroll_to_item(child);
        }
        true
    }

    fn open_submenu(&mut self) -> bool {
        self.grace = None;
        let level = self.active();
        let Some(children) = self
            .highlighted_item()
            .filter(|item| !item.disabled)
            .and_then(Item::submenu_items)
        else {
            return false;
        };
        let first = children.iter().position(|item| !item.disabled);
        let scroll = gpui::ScrollHandle::default();
        if let Some(i) = first {
            scroll.scroll_to_item(child_index(children, i));
        }
        self.levels.truncate(level + 1);
        self.levels.push(Level {
            highlighted: first,
            scroll,
        });
        true
    }

    fn close_submenu(&mut self) -> bool {
        self.grace = None;
        if self.levels.len() < 2 {
            return false;
        }
        self.levels.pop();
        true
    }

    fn point_at(&mut self, level: usize, index: usize) -> bool {
        let Some(item) = self.item(level, index) else {
            return false;
        };
        let enabled = !item.disabled;
        let submenu = enabled && item.submenu_items().is_some();
        let highlighted = enabled.then_some(index);
        let open = self.levels.len() > level + 1;
        if self.levels[level].highlighted == highlighted && open == submenu {
            if !submenu
                || (self.levels.len() == level + 2 && self.levels[level + 1].highlighted.is_none())
            {
                return false;
            }
            self.levels.truncate(level + 2);
            self.levels[level + 1].highlighted = None;
            return true;
        }
        self.levels.truncate(level + 1);
        self.levels[level].highlighted = highlighted;
        if submenu {
            self.levels.push(Level::default());
        }
        true
    }

    fn leave(&mut self, level: usize, index: usize) -> bool {
        if matches!(&self.grace, Some((l, i, _)) if (*l, *i) == (level, index)) {
            self.grace = None;
        }
        if self.levels.len() == level + 1 && self.levels[level].highlighted == Some(index) {
            self.levels[level].highlighted = None;
            return true;
        }
        false
    }
}

fn heading_into(
    previous: Point<Pixels>,
    current: Point<Pixels>,
    parent: Bounds<Pixels>,
    submenu: Bounds<Pixels>,
) -> bool {
    let (edge, toward) = if submenu.center().x >= parent.center().x {
        (submenu.left(), current.x > previous.x)
    } else {
        (submenu.right(), current.x < previous.x)
    };
    toward
        && inside_triangle(
            current,
            previous,
            gpui::point(edge, submenu.top() - px(1.0)),
            gpui::point(edge, submenu.bottom() + px(1.0)),
        )
}

fn inside_triangle(
    point: Point<Pixels>,
    a: Point<Pixels>,
    b: Point<Pixels>,
    c: Point<Pixels>,
) -> bool {
    let cross = |from: Point<Pixels>, to: Point<Pixels>| {
        f32::from(to.x - from.x) * f32::from(point.y - from.y)
            - f32::from(to.y - from.y) * f32::from(point.x - from.x)
    };
    let sides = [cross(a, b), cross(b, c), cross(c, a)];
    !(sides.iter().any(|side| *side < 0.0) && sides.iter().any(|side| *side > 0.0))
}

fn child_index<C, const NESTED: bool>(items: &[Item<C, NESTED>], index: usize) -> usize {
    index
        + items[..=index]
            .iter()
            .filter(|item| item.separator_before)
            .count()
}

pub trait Host<C: Copy, const NESTED: bool = true>: Sized + 'static {
    fn menu(&mut self) -> Option<&mut Menu<C, NESTED>>;
    fn finish(&mut self, command: Option<C>, window: &mut Window, cx: &mut Context<Self>);
}

fn update<C: Copy, H: Host<C, NESTED>, const NESTED: bool>(
    host: &mut H,
    cx: &mut Context<H>,
    change: impl FnOnce(&mut Menu<C, NESTED>) -> bool,
) {
    if host.menu().is_some_and(change) {
        cx.notify();
    }
}

fn hover<C: Copy + 'static, H: Host<C>>(
    host: &mut H,
    level: usize,
    index: usize,
    position: Point<Pixels>,
    cx: &mut Context<H>,
) {
    let Some(menu) = host.menu() else {
        return;
    };
    let previous = menu.pointer.replace(position);
    menu.grace = None;
    if menu.levels.len() > level + 1
        && menu.levels[level].highlighted != Some(index)
        && let Some(previous) = previous
        && let Some(&[.., parent, submenu]) = menu.panels.borrow().get(..=level + 1)
        && heading_into(previous, position, parent, submenu)
    {
        let timer = crate::task::after(cx, SUBMENU_GRACE, move |host, cx| {
            update::<C, _, true>(host, cx, |menu| menu.point_at(level, index));
        });
        menu.grace = Some((level, index, timer));
        return;
    }
    if menu.point_at(level, index) {
        cx.notify();
    }
}

fn activate<C: Copy, H: Host<C, NESTED>, const NESTED: bool>(
    host: &mut H,
    row: Option<(usize, usize)>,
    window: &mut Window,
    cx: &mut Context<H>,
) {
    let Some(menu) = host.menu() else {
        return;
    };
    let item = match row {
        Some((level, index)) => menu.item(level, index),
        None => menu.highlighted_item(),
    };
    let Some(item) = item.filter(|item| !item.disabled) else {
        return;
    };
    if let Some(command) = item.command() {
        host.finish(Some(command), window, cx);
    } else {
        menu.grace = None;
        let changed = match row {
            Some((level, index)) => menu.point_at(level, index),
            None => menu.open_submenu(),
        };
        if changed {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_skips_inert_rows_and_closes_only_the_innermost_level() {
        let leaf = Item::submenu("Leaf", vec![Item::action("Run", 1)]);
        let branch = Item::submenu(
            "Branch",
            vec![
                Item::heading("Group"),
                leaf,
                Item::action("Blocked", 2).enabled(false),
                Item::action("Other", 3).separated_if(true),
            ],
        );
        let mut menu = Menu::new(vec![branch], Point::default()).highlight_first();
        assert!(menu.open_submenu());
        menu.move_highlight(false);
        assert_eq!(menu.highlighted_item().and_then(Item::command), Some(3));
        menu.move_highlight(true);
        assert!(menu.open_submenu());
        assert_eq!(menu.highlighted_item().and_then(Item::command), Some(1));
        menu.leave(2, 0);
        assert!(menu.close_submenu());
        menu.move_highlight(true);
        assert_eq!(menu.highlighted_item().and_then(Item::command), Some(3));
        assert!(menu.close_submenu());
        assert!(!menu.close_submenu());
    }
}
