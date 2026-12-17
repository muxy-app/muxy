use std::time::Duration;

use rune::{
    App, Color, El, PointerPress, PopupAnchor, PopupEntry, PopupMenuRequest, Side, Tx, el, row,
};
use rune_kit::{
    Kit, Menu as KitMenu, MenuEntry as Entry, MenuItem as Item, context_menu, headless,
};

use super::{OverlayStack, Popover};
use crate::{Icon, Text, keybinding, motion::SUBMENU_GRACE, theme::Metrics};

#[derive(Debug)]
pub struct Menu<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub context: bool,
    pub entries: Vec<MenuEntry>,
}

#[derive(Debug)]
pub enum MenuEntry {
    Heading(String),
    Header(String),
    Hint(String),
    Separator,
    Item(MenuItem),
}

#[derive(Debug)]
pub enum MenuMark {
    Check(bool),
    TrailingCheck(bool),
    Checkbox(bool),
    Swatch(Color),
}

#[derive(Debug, Default)]
pub struct MenuItem {
    pub id: String,
    pub name: String,
    pub disabled: bool,
    pub icon: Option<Icon>,
    pub image: Option<rune::Pixels>,
    pub mark: Option<MenuMark>,
    pub shortcut: Option<String>,
    pub submenu: Vec<MenuEntry>,
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools, reason = "Independent menu columns")]
struct Columns {
    check: bool,
    swatch: bool,
    icon: bool,
    trailing: bool,
    choice: bool,
}

impl Columns {
    fn measure(entries: &[MenuEntry]) -> Self {
        let mut columns = Self::default();
        for entry in entries {
            if let MenuEntry::Item(item) = entry {
                columns.icon |= item.icon.is_some() || item.image.is_some();
                match item.mark {
                    Some(MenuMark::Check(_)) => columns.check = true,
                    Some(MenuMark::Swatch(_)) => columns.swatch = true,
                    Some(MenuMark::TrailingCheck(_) | MenuMark::Checkbox(_)) => {
                        columns.trailing = true;
                    }
                    None => {}
                }
            }
        }
        columns
    }

    fn leading(&self, k: &Kit, item: &MenuItem, gap: f32) -> El {
        let m = k.ext::<Metrics>();
        let mut lead = row().gap(m.space_6()).center_y().a11y_hidden();
        if self.check {
            let mut slot = el().w(m.icon_sm()).center();
            if matches!(item.mark, Some(MenuMark::Check(true))) {
                slot.push_child(Icon::Check.sized(m.icon_xs(), k.c.text_base));
            }
            lead.push_child(slot);
        }
        if self.swatch {
            let mut slot = el().size(m.icon_xs(), m.icon_xs()).radius(m.radius_full());
            if let Some(MenuMark::Swatch(color)) = item.mark {
                slot = slot.fill(color);
            }
            lead.push_child(slot);
        }
        if self.icon {
            let mut slot = el().size(m.icon_lg(), m.icon_lg()).center();
            if let Some(image) = &item.image {
                slot = slot.pixels_fit(image, rune::SurfaceFit::Fit);
            } else if let Some(icon) = item.icon {
                let color = if self.choice {
                    k.c.text_base
                } else {
                    k.c.text_muted
                };
                slot.push_child(icon.sized(m.icon_md(), icon.brand(color)));
            }
            lead.push_child(slot);
        }
        lead.mr(if self.check || self.swatch || self.icon {
            m.space_6() - gap
        } else {
            -gap
        })
    }
}

impl MenuItem {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    fn row(&self, k: &Kit, columns: &Columns) -> El {
        let m = k.ext::<Metrics>();
        let mut item = headless::MenuItem::new(&self.id, &self.name).disabled(self.disabled);
        let ink = if self.disabled && !columns.choice {
            k.c.text_faint
        } else {
            k.c.text_base
        };
        let muted = if self.disabled {
            k.c.text_faint
        } else {
            k.c.text_muted
        };
        let mut line = row()
            .h(m.control_medium())
            .px(m.space_6())
            .center_y()
            .gap(m.space_6())
            .radius(k.radius.sm)
            .child(columns.leading(k, self, m.space_6()))
            .child(
                Text::Body
                    .truncated(k, &self.name)
                    .color(ink)
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                el().grow(1.0)
                    .min_w(if columns.choice { m.space_6() } else { 0.0 })
                    .mr(if columns.choice {
                        m.space_1()
                    } else {
                        -m.space_6()
                    }),
            );
        if let Some(chord) = &self.shortcut {
            item = item.shortcut(chord);
            line.push_child(keybinding(k, chord).color(muted).a11y_hidden());
        }
        let mut trailing = el().size(m.icon_lg(), m.icon_lg()).center().a11y_hidden();
        match self.mark {
            Some(MenuMark::Check(on)) => item = item.radio(on),
            Some(MenuMark::TrailingCheck(on)) => {
                item = item.radio(on);
                if on {
                    let color = if columns.choice { k.c.bg_accent } else { muted };
                    trailing.push_child(Icon::Check.sized(m.icon_md(), color));
                }
            }
            Some(MenuMark::Checkbox(on)) => {
                item = item.checked(on);
                trailing = trailing.radius(k.radius.sm);
                trailing = if on {
                    trailing
                        .fill(k.c.bg_accent)
                        .child(Icon::Check.sized(m.space_9(), k.c.text_contrast))
                } else {
                    trailing.border(m.menu_check_border(), k.c.text_faint)
                };
            }
            _ => {}
        }
        if columns.trailing {
            line.push_child(trailing);
        }
        let line = item.visual(line).build_menu_item(self.id.clone(), false);
        if self.disabled {
            line.inert()
        } else {
            line.focus_highlight(k.c.hover)
        }
    }
}

#[derive(Debug, Default)]
pub struct MenuState {
    pub return_to: Option<&'static str>,
    open: bool,
    point: Option<PointerPress>,
    path: Vec<String>,
    aim: headless::MenuAimTracker,
}

impl MenuState {
    pub fn origin(&self) -> Option<PointerPress> {
        self.point
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, point: Option<PointerPress>) {
        self.open = true;
        self.point = point;
        self.path.clear();
        self.aim = headless::MenuAimTracker::with_config(
            headless::MenuAimConfig::new().rest_timeout(SUBMENU_GRACE),
        );
    }

    pub fn close(&mut self) {
        *self = Self {
            return_to: self.return_to,
            ..Self::default()
        };
    }

    fn submenu(&mut self, level: usize, id: Option<&str>, tx: &mut Tx) {
        let key = level.to_string();
        let child = (level + 1).to_string();
        if self.path.len() > level
            && !tx.by_keys()
            && tx.press_point().is_none()
            && let Some(delay) = self.aim.remaining_grace(&key, &child, tx.clock())
        {
            tx.defer_hover_enter(delay);
            tx.live_only();
            return;
        }
        self.path.truncate(level);
        self.path.extend(id.map(str::to_owned));
        self.aim.sync_open_submenu(&key, id.map(|_| child.as_str()));
    }
}

fn rows<S: 'static>(
    k: &Kit,
    entries: Vec<MenuEntry>,
    state: &MenuState,
    level: usize,
    access: impl Fn(&mut S) -> &mut MenuState + Copy + 'static,
    choose: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
) -> Vec<Entry> {
    let m = k.ext::<Metrics>();
    let columns = Columns::measure(&entries);
    let mut result = Vec::with_capacity(entries.len() * 2);
    for entry in entries {
        if !result.is_empty() {
            result.push(Entry::Custom(el().h(m.space_1()).a11y_hidden()));
        }
        result.push(match entry {
            MenuEntry::Header(title) => Entry::Custom(Popover::header(k, &title)),
            MenuEntry::Hint(title) => Entry::Custom(
                row().px(m.space_6()).pb(m.space_4()).child(
                    Text::Body
                        .truncated(k, title)
                        .font(m.popover_text(k.ty.body))
                        .color(k.c.text_muted),
                ),
            ),
            MenuEntry::Heading(title) => {
                Entry::Custom(Popover::header(k, &title).pb(0.0).h(m.control_medium()))
            }
            MenuEntry::Separator => Entry::Custom(Popover::divider(k)),
            MenuEntry::Item(item) if !item.submenu.is_empty() => {
                let defaults = Metrics::new(1.0);
                let lead = columns
                    .leading(k, &item, defaults.space_8())
                    .ml(m.space_6() - defaults.space_12());
                let id = item.id;
                let open = !item.disabled && state.path.get(level) == Some(&id);
                let children = rows(k, item.submenu, state, level + 1, access, choose.clone());
                let sub = Item::new(item.name)
                    .lead(lead)
                    .key(&id)
                    .disabled(item.disabled)
                    .submenu_min_width(m.menu_width())
                    .submenu_gutter(m.space_1())
                    .submenu(children, open)
                    .on_submenu_tx(move |s: &mut S, on, tx| {
                        access(s).submenu(level, on.then_some(&id), tx);
                    });
                Entry::item(sub)
            }
            MenuEntry::Item(item) => {
                let mut line = item.row(k, &columns);
                if !item.disabled {
                    let choose = choose.clone();
                    line = line.on_press(move |s: &mut S, tx: &mut Tx| {
                        if access(s).return_to.is_none() {
                            access(s).close();
                        }
                        choose(s, &item.id, tx);
                    });
                    if state.path.len() > level {
                        line = line
                            .hover_delays(
                                headless::MenuAimConfig::DEFAULT.min_defer,
                                Duration::ZERO,
                            )
                            .on_hover_change(move |s: &mut S, inside, tx| {
                                if inside {
                                    access(s).submenu(level, None, tx);
                                }
                            });
                    }
                }
                Entry::Custom(line)
            }
        });
    }
    result
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn choice_menu(
        &mut self,
        key: &str,
        title: &str,
        items: Vec<MenuItem>,
        choose: impl Fn(&mut S, Option<&str>, &mut Tx) + Clone + 'static,
    ) {
        let k = self.k;
        let m = k.ext::<Metrics>();
        let cancel = choose.clone();
        let mut menu = KitMenu::new(key)
            .label(title)
            .open(true)
            .placement(rune_kit::Placement::TopStart)
            .min_width(m.choice_menu_width())
            .custom(Popover::header(k, title))
            .on_close_tx(move |s, tx| cancel(s, None, tx));
        let columns = Columns {
            icon: true,
            trailing: true,
            choice: true,
            ..Default::default()
        };
        for (i, item) in items.into_iter().enumerate() {
            if i == 1 || item.mark.is_none() {
                menu = menu.custom(el().h(m.space_1())).custom(Popover::divider(k));
            }
            let mut line = item.row(k, &columns);
            if !item.disabled {
                let choose = choose.clone();
                line = line.on_press(move |s: &mut S, tx: &mut Tx| choose(s, Some(&item.id), tx));
            }
            menu = menu.custom(el().h(m.space_1())).custom(line);
        }
        self.present_menu(menu, |el, _| el);
    }

    pub fn menu(
        &mut self,
        menu: Menu<'_>,
        trigger: El,
        state: &MenuState,
        access: impl Fn(&mut S) -> &mut MenuState + Copy + 'static,
        choose: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    ) -> El {
        self.menu_with_minimum(menu, Metrics::menu_width, trigger, state, access, choose)
    }

    pub fn menu_with_minimum(
        &mut self,
        menu: Menu<'_>,
        minimum: fn(Metrics) -> f32,
        trigger: El,
        state: &MenuState,
        access: impl Fn(&mut S) -> &mut MenuState + Copy + 'static,
        choose: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    ) -> El {
        let trigger = trigger.key(menu.key).tab_always(true);
        let mut kit = if menu.context {
            context_menu(
                menu.key,
                trigger.on_secondary_press(move |s: &mut S, p, _| access(s).open(Some(p))),
                state.point,
            )
        } else {
            KitMenu::new(menu.key).trigger(
                trigger
                    .press_on_return()
                    .on_press(move |s: &mut S| access(s).open(None)),
            )
        }
        .open(state.open)
        .label(menu.name)
        .focus_return(state.return_to.unwrap_or(menu.key))
        .min_width(minimum(*self.k.ext::<Metrics>()))
        .on_close(move |s: &mut S| access(s).close());
        if !state.open {
            return kit.build_trigger(self.k);
        }
        for entry in rows(self.k, menu.entries, state, 0, access, choose) {
            kit = match entry {
                Entry::Custom(row) => kit.custom(row),
                Entry::Separator => kit.separator(),
                Entry::Item(item) => kit.item(*item),
                Entry::Label(label) => kit.group_label(label),
            };
        }
        self.present_menu(kit, |el, level| {
            let key = level.to_string();
            let parent = level.checked_sub(1).map(|p| p.to_string());
            el.on_layout_tx(move |s: &mut S, rect, tx| {
                access(s).aim.record_layout(&level.to_string(), rect);
                tx.live_only();
            })
            .on_pointer_move_local(move |s: &mut S, p, tx| {
                access(s).aim.record_pointer_move(
                    &key,
                    parent.as_deref(),
                    [p.window_x, p.window_y],
                    tx.clock(),
                );
                tx.live_only();
            })
        })
        .on_unmount(move |s: &mut S, _| access(s).close())
    }

    fn present_menu(&mut self, menu: KitMenu, track: impl Fn(El, usize) -> El) -> El {
        let m = self.k.ext::<Metrics>();
        let mut layers = Vec::new();
        let mut kit = self.k.clone();
        kit.radius.md = kit.radius.lg;
        kit.ty.ui_compact = kit.ty.body;
        kit.glyph.caret_right = Icon::ChevronRight.svg();
        let trigger = menu
            .modal(self.native_cover.is_none())
            .max_width((self.cx.window_width() - m.space_16()).max(0.0))
            .surface_fill(kit.c.bg_base)
            .padding(m.space_4() + m.stroke())
            .gutter(m.space_4())
            .inner_border(m.stroke())
            .border_color(self.k.c.border_base)
            .build(&kit, &mut layers);
        let mut level = 0;
        for el in layers {
            if el.key_ref().is_some_and(|key| key.ends_with("-menu")) {
                self.floating(
                    track(el.tab_always(true), level),
                    if level == 0 {
                        Side::Bottom
                    } else {
                        Side::Right
                    },
                );
                level += 1;
            } else {
                self.layer.push(el);
            }
        }
        trigger
    }

    pub fn popup_menu(
        &mut self,
        request: &PopupMenuRequest,
        clear: impl Fn(&mut S) + Copy + 'static,
    ) {
        let resolve = move |s: &mut S, id: Option<&str>, tx: &mut Tx| {
            clear(s);
            tx.resolve_popup_menu(id);
        };
        let entries = request.menu().entries();
        if !entries
            .iter()
            .any(|e| matches!(e, PopupEntry::Item(i) if i.is_checked()))
            || entries
                .iter()
                .any(|e| matches!(e, PopupEntry::Submenu { .. }))
        {
            self.present_menu(
                KitMenu::from_popup_menu("popup", request, resolve),
                |el, _| el,
            );
            return;
        }
        let point = request.point();
        let mut menu = KitMenu::new("popup")
            .at(point.x, point.y)
            .min_width(
                request
                    .min_width()
                    .max(self.k.ext::<Metrics>().menu_width()),
            )
            .open(request.is_open())
            .on_close_tx(move |s, tx| resolve(s, None, tx));
        if let PopupAnchor::Key(key) = request.anchor() {
            menu = menu.focus_return(key.clone());
        }
        let columns = Columns {
            check: true,
            ..Default::default()
        };
        for entry in entries {
            if let PopupEntry::Item(i) = entry {
                let mut item = MenuItem::new(i.id(), i.title());
                item.mark = Some(MenuMark::Check(i.is_checked()));
                item.disabled = !i.is_enabled();
                item.shortcut = i.key_equivalent_shortcut().map(|k| {
                    k.menu_keycaps()
                        .join(if cfg!(target_os = "macos") { "" } else { "+" })
                });
                let mut line = item.row(self.k, &columns);
                if !item.disabled {
                    line =
                        line.on_press(move |s: &mut S, tx: &mut Tx| resolve(s, Some(&item.id), tx));
                }
                menu = menu.custom(line);
            } else {
                menu = menu.separator();
            }
        }
        self.present_menu(menu, |el, _| el);
    }
}

impl Menu<'_> {
    pub fn popup<S: 'static>(
        tx: &mut Tx,
        menu: rune::PopupMenu,
        trigger: String,
        pick: impl FnOnce(&mut S, Option<&str>, &mut Tx) + 'static,
    ) {
        let anchor = tx.press_point().map_or_else(
            || PopupAnchor::Key(trigger),
            |p| PopupAnchor::Point(p.window_x, p.window_y),
        );
        tx.popup_menu(menu, anchor, pick);
    }
}

pub fn in_window_popup_menus<S: 'static>(
    app: App<S>,
    receive: fn(&mut S, PopupMenuRequest, &mut Tx),
) -> App<S> {
    app.in_window_popup_menus(true).on_popup_menu(receive)
}
