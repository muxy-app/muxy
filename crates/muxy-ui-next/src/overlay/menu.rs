use std::time::Duration;

use rune::{App, Color, El, PointerPress, PopupMenuRequest, Side, Tx, el, row};
use rune_kit::{
    Kit, Menu as KitMenu, MenuEntry as Entry, MenuItem as Item, context_menu, headless,
};

use super::OverlayStack;
use crate::{
    Icon, Size, State, Text, checkbox, keybinding,
    motion::SUBMENU_GRACE,
    theme::{DISABLED_OPACITY, Metrics},
};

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
    Separator,
    Item(MenuItem),
}

#[derive(Debug)]
pub enum MenuMark {
    Check(bool),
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

impl MenuItem {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    fn row(&self, k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        let mut item = headless::MenuItem::new(&self.id, &self.name).disabled(self.disabled);
        let mut line = row()
            .h(m.control_compact())
            .pl(m.space_12())
            .pr(m.space_6())
            .center_y()
            .gap(m.space_8())
            .radius(k.radius.sm);
        if let Some(image) = &self.image {
            line.push_child(
                el().size(m.icon_md(), m.icon_md())
                    .pixels_fit(image, rune::SurfaceFit::Fit)
                    .a11y_hidden(),
            );
        } else if let Some(icon) = self.icon {
            line.push_child(icon.build(k, Size::Default, k.c.icon_muted));
        }
        let label = Text::Body.truncated(k, &self.name).shrink();
        line.push_child(label);
        line.push_child(el().grow(1.0));
        if let Some(chord) = &self.shortcut {
            item = item.shortcut(chord);
            line.push_child(keybinding(k, chord).a11y_hidden());
        }
        if let Some(mark) = &self.mark {
            let mark = match *mark {
                MenuMark::Check(on) => {
                    item = item.radio(on);
                    Icon::Check
                        .build(k, Size::Default, k.c.text_accent)
                        .opacity(f32::from(on))
                }
                MenuMark::Checkbox(on) => {
                    item = item.checked(on);
                    checkbox(k, &self.name, on, State::Rest).inert()
                }
                MenuMark::Swatch(color) => el()
                    .size(m.icon_sm(), m.icon_sm())
                    .radius(m.radius_full())
                    .fill(color),
            };
            line.push_child(mark.a11y_hidden());
        }
        let line = item.visual(line).build_menu_item(self.id.clone(), false);
        if self.disabled {
            line.inert().layer_opacity(DISABLED_OPACITY)
        } else {
            line.focus_highlight(k.c.hover)
        }
    }
}

#[derive(Debug, Default)]
pub struct MenuState {
    open: bool,
    point: Option<PointerPress>,
    path: Vec<String>,
    aim: headless::MenuAimTracker,
}

impl MenuState {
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
        *self = Self::default();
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
    entries
        .into_iter()
        .map(|entry| match entry {
            MenuEntry::Heading(title) => Entry::Custom(
                Text::Label
                    .truncated(k, title)
                    .role("heading")
                    .color(k.c.text_muted)
                    .px(k.ext::<Metrics>().space_12())
                    .py(k.ext::<Metrics>().space_4()),
            ),
            MenuEntry::Separator => Entry::Separator,
            MenuEntry::Item(item) if !item.submenu.is_empty() => {
                let id = item.id;
                let open = !item.disabled && state.path.get(level) == Some(&id);
                let children = rows(k, item.submenu, state, level + 1, access, choose.clone());
                let mut sub = Item::new(item.name)
                    .key(&id)
                    .disabled(item.disabled)
                    .submenu_min_width(k.ext::<Metrics>().menu_width())
                    .submenu(children, open)
                    .on_submenu_tx(move |s: &mut S, on, tx| {
                        access(s).submenu(level, on.then_some(&id), tx);
                    });
                if let Some(icon) = item.icon {
                    sub = sub.lead(icon.build(k, Size::Default, k.c.icon_muted));
                }
                Entry::item(sub)
            }
            MenuEntry::Item(item) => {
                let mut line = item.row(k);
                if !item.disabled {
                    let choose = choose.clone();
                    line = line.on_press(move |s: &mut S, tx: &mut Tx| {
                        access(s).close();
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
        })
        .collect()
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn menu(
        &mut self,
        menu: Menu<'_>,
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
        .focus_return(menu.key)
        .min_width(self.k.ext::<Metrics>().menu_width())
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
        let trigger = menu
            .padding(m.space_4())
            .gutter(m.space_4())
            .inner_border(m.stroke())
            .border_color(self.k.c.border_base)
            .build(self.k, &mut layers);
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

    pub fn popup_menu(&mut self, request: &PopupMenuRequest, clear: impl Fn(&mut S) + 'static) {
        let menu = KitMenu::from_popup_menu("popup", request, move |s: &mut S, id, tx| {
            clear(s);
            tx.resolve_popup_menu(id);
        });
        self.present_menu(menu, |el, _| el);
    }
}

pub fn in_window_popup_menus<S: 'static>(
    app: App<S>,
    receive: fn(&mut S, PopupMenuRequest, &mut Tx),
) -> App<S> {
    app.in_window_popup_menus(true).on_popup_menu(receive)
}
