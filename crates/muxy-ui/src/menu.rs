use std::cell::RefCell;
use std::time::{Duration, Instant};

use gpui::{
    Bounds, Context, Hsla, KeyDownEvent, Keystroke, Pixels, Point, SharedString, Task, Window,
    actions, px,
};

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
        HighlightFirst,
        HighlightLast,
        ConfirmHighlighted,
        OpenSubmenu,
        CloseSubmenu
    ]
);

pub const KEY_CONTEXT: &str = "Menu";

#[must_use]
pub fn is_menu_key(key: &Keystroke) -> bool {
    key.key == "menu" || key.key == "f10" && key.modifiers.shift
}

const SUBMENU_GRACE: Duration = Duration::from_millis(250);
const TYPING_PAUSE: Duration = Duration::from_secs(1);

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
    destructive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checkmark {
    Check,
    Checkbox,
}

#[derive(Clone)]
pub enum MenuIcon {
    Image(std::sync::Arc<gpui::RenderImage>),
    Glyph(crate::icon::Icon),
    Drawn(std::sync::Arc<dyn Fn(Pixels, Hsla) -> gpui::AnyElement + Send + Sync>),
}

impl std::fmt::Debug for MenuIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Image(_) => f.write_str("Image"),
            Self::Glyph(icon) => f.debug_tuple("Glyph").field(icon).finish(),
            Self::Drawn(_) => f.write_str("Drawn"),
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
            checkmark: Checkmark::Check,
            swatch: None,
            icon: None,
            separator_before: false,
            destructive: false,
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

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    fn is_heading(&self) -> bool {
        matches!(self.kind, Kind::Heading)
    }

    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        !self.disabled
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
    typing: TypeAhead,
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
            typing: TypeAhead::default(),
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
        self.typing.clear();
        let level = self.active();
        let start = self.levels[level]
            .highlighted
            .map_or(0, |i| i + usize::from(forward));
        self.highlight_from(level, start, forward)
    }

    pub fn highlight_end(&mut self, last: bool) -> bool {
        self.typing.clear();
        let level = self.active();
        let start = if last {
            self.items_at(level).map_or(0, <[_]>::len)
        } else {
            0
        };
        self.highlight_from(level, start, !last)
    }

    fn highlight_match(&mut self, typed: &str) -> bool {
        let level = self.active();
        let current = self.levels[level].highlighted;
        let Some(items) = self.items_at(level) else {
            return false;
        };
        let labels = items
            .iter()
            .map(|item| (!item.disabled).then_some(item.label.as_ref()));
        let Some(index) = find_typed(labels, current, typed) else {
            return false;
        };
        self.highlight_from(level, index, true)
    }

    fn highlight_from(&mut self, level: usize, start: usize, forward: bool) -> bool {
        self.grace = None;
        let Some(items) = self.items_at(level) else {
            return false;
        };
        let n = items.len();
        let index = (0..n)
            .map(|step| {
                if forward {
                    (start + step) % n
                } else {
                    (start + n - 1 - step) % n
                }
            })
            .find(|&i| !items[i].disabled);
        let Some(index) = index else {
            return false;
        };
        let child = child_index(items, index);
        self.levels.truncate(level + 1);
        self.levels[level].highlighted = Some(index);
        self.levels[level].scroll.scroll_to_item(child);
        true
    }

    fn open_submenu(&mut self) -> bool {
        self.grace = None;
        self.typing.clear();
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
        self.typing.clear();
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
        self.typing.clear();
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

fn hover<C: Copy + 'static, H: Host<C, NESTED>, const NESTED: bool>(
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
            update::<C, _, NESTED>(host, cx, |menu| menu.point_at(level, index));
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

fn type_to_find<C: Copy, H: Host<C, NESTED>, const NESTED: bool>(
    host: &mut H,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<H>,
) {
    let now = cx.background_executor().now();
    let Some(menu) = host.menu() else {
        return;
    };
    match menu.typing.press(&event.keystroke, now) {
        Some(Typed::Confirm) => activate::<C, _, NESTED>(host, None, window, cx),
        Some(Typed::Find(typed)) => {
            if menu.highlight_match(&typed) {
                cx.notify();
            }
        }
        None => return,
    }
    cx.stop_propagation();
}

#[derive(Debug, Default)]
pub struct TypeAhead {
    typed: String,
    at: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    Confirm,
    Find(String),
}

impl TypeAhead {
    pub fn press(&mut self, key: &Keystroke, now: Instant) -> Option<Typed> {
        let modifiers = key.modifiers;
        if modifiers.control || modifiers.platform || modifiers.function {
            return None;
        }
        if self
            .at
            .is_none_or(|at| now.duration_since(at) >= TYPING_PAUSE)
        {
            self.typed.clear();
        }
        if key.key == "space" && (modifiers.alt || self.typed.is_empty()) {
            return (!modifiers.alt).then_some(Typed::Confirm);
        }
        let text = key
            .key_char
            .as_deref()
            .filter(|text| !text.is_empty() && !text.contains(char::is_control))?;
        self.typed.push_str(text);
        self.at = Some(now);
        Some(Typed::Find(self.typed.clone()))
    }

    pub fn clear(&mut self) {
        self.at = None;
    }
}

pub fn find_typed<'a>(
    labels: impl Iterator<Item = Option<&'a str>>,
    current: Option<usize>,
    typed: &str,
) -> Option<usize> {
    let typed = typed.to_lowercase();
    let mut characters = typed.chars();
    let first = characters.next()?;
    let (prefix, start) = if characters.all(|next| next == first) {
        (
            &typed[..first.len_utf8()],
            current.map_or(0, |index| index + 1),
        )
    } else {
        (typed.as_str(), current.unwrap_or(0))
    };
    let matches: Vec<_> = labels
        .enumerate()
        .filter(|(_, label)| label.is_some_and(|label| label.to_lowercase().starts_with(prefix)))
        .map(|(index, _)| index)
        .collect();
    matches
        .iter()
        .find(|&&index| index >= start)
        .or(matches.first())
        .copied()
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

    #[test]
    fn home_end_and_typing_stay_in_the_open_submenu() {
        let tabs = Item::submenu(
            "Tabs",
            vec![
                Item::heading("Close"),
                Item::action("Close", 1),
                Item::action("Color", 2),
                Item::action("Close Others", 3),
                Item::action("Copy", 4).enabled(false),
            ],
        );
        let mut menu = Menu::new(vec![tabs, Item::action("Copy", 5)], Point::default());
        menu.highlight_end(false);
        assert!(menu.open_submenu());
        let at = |menu: &Menu<i32>| menu.highlighted_item().and_then(Item::command);
        menu.highlight_end(true);
        assert_eq!(at(&menu), Some(3));
        menu.highlight_end(false);
        assert_eq!(at(&menu), Some(1));
        for next in [2, 3, 1] {
            menu.highlight_match("cc");
            assert_eq!(at(&menu), Some(next));
        }
        menu.highlight_match("close ");
        assert_eq!(at(&menu), Some(3));
        assert!(!menu.highlight_match("copy"));
        assert_eq!(at(&menu), Some(3));
    }

    #[test]
    fn space_runs_an_item_only_on_its_own_and_typing_starts_over_after_a_pause() {
        let key = |source: &'static str| Keystroke::parse(source).unwrap().with_simulated_ime();
        let mut typing = TypeAhead::default();
        let start = Instant::now();
        assert_eq!(typing.press(&key("alt-space"), start), None);
        assert_eq!(typing.press(&key("space"), start), Some(Typed::Confirm));
        assert_eq!(
            typing.press(&key("a"), start),
            Some(Typed::Find("a".into()))
        );
        assert_eq!(
            typing.press(&key("space"), start),
            Some(Typed::Find("a ".into()))
        );
        assert_eq!(
            typing.press(&key("space"), start + TYPING_PAUSE),
            Some(Typed::Confirm)
        );
    }
}
