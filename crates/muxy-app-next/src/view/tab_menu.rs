use crate::state::moves::{Destination, Moving};
use muxy_app_core::{PROJECT_COLORS, Project, TabCloseScope, TabPlace, TabSide};
use muxy_core::{l10n::translate, shortcuts::ShortcutId};
use muxy_ui_next::{
    Menu,
    MenuEntry::{self, Item, Separator},
    MenuItem, MenuMark, OverlayStack,
    theme::parse_hex,
};

use super::{Desktop, El, Icon, ProjectStatus, S, Tab, TabCmd, Win, tab_strip::act, tr};

pub(super) fn attach(
    s: &S,
    project: &Project,
    tab: &Tab,
    slot: El,
    stack: &mut OverlayStack<Desktop>,
) -> El {
    let id = tab.id;
    let key = format!("tab-slot-{id}");
    let ui = &s.windows[&Win::Main];
    if project.status() != ProjectStatus::Available {
        return slot.key(key);
    }
    if ui.menu_tab != Some(id) || !ui.tab_menu.is_open() {
        return slot
            .key(key)
            .on_secondary_press(move |d: &mut Desktop, point, _| {
                let ui = d.model.windows.entry(Win::Main).or_default();
                ui.menu_tab = Some(id);
                ui.tab_menu.open(Some(point));
            });
    }
    let menu = Menu {
        key: &key,
        name: &tr!("Tab"),
        context: true,
        entries: items(s, project, tab),
    };
    stack.menu(
        menu,
        slot,
        &ui.tab_menu,
        |d| &mut d.model.windows.entry(Win::Main).or_default().tab_menu,
        move |d, key, tx| {
            let cmd = match key {
                "detach" => TabCmd::Drop(Moving::Tab(id), Destination::Window(None)),
                "new-left" => TabCmd::Beside(id, TabSide::Left),
                "new-right" => TabCmd::Beside(id, TabSide::Right),
                "rename" => TabCmd::Rename(id),
                "reset" => TabCmd::Title(id, None),
                "pin" => TabCmd::Pin(id),
                "close" => TabCmd::Close(id),
                "others" => TabCmd::CloseAround(id, TabCloseScope::Other),
                "left" => TabCmd::CloseAround(id, TabCloseScope::Left),
                "right" => TabCmd::CloseAround(id, TabCloseScope::Right),
                "default" => TabCmd::Color(id, None),
                hex if PROJECT_COLORS.iter().any(|(_, c)| *c == hex) => {
                    TabCmd::Color(id, hex.parse().ok())
                }
                _ => match key.parse() {
                    Ok(p) => Moving::Tab(id).to(TabPlace::end(p)),
                    Err(_) => return,
                },
            };
            act(d, cmd, tx);
        },
    )
}

fn items(s: &S, project: &Project, tab: &Tab) -> Vec<MenuEntry> {
    let window = MenuItem::new("detach", tr!("Move to New Window"));
    let mut entries = vec![
        Item(MenuItem::new("new-left", tr!("New Tab to the Left"))),
        Item(MenuItem::new("new-right", tr!("New Tab to the Right"))),
        Separator,
        Item(window),
    ];
    let mut destinations = MenuItem::new("move", tr!("Move to Project"));
    for p in s.state.projects().iter().filter(|p| {
        p.id != project.id
            && p.status() == ProjectStatus::Available
            && s.state.can_move_into(project.id, p.id)
    }) {
        let item = MenuItem::new(p.id.to_string(), &p.name);
        destinations.submenu.push(Item(item));
    }
    if !destinations.submenu.is_empty() {
        entries.push(Item(destinations));
    }
    entries.extend([Separator, Item(MenuItem::new("rename", tr!("Rename Tab")))]);
    if tab.custom_title.is_some() {
        entries.push(Item(MenuItem::new("reset", tr!("Reset Title"))));
    }
    let mut palette = MenuItem::new("color", tr!("Color"));
    let mut default = MenuItem::new("default", tr!("Default"));
    default.mark = Some(MenuMark::Check(tab.color.is_none()));
    palette.submenu.extend([Item(default), Separator]);
    for (name, hex) in PROJECT_COLORS {
        let mut row = MenuItem::new(hex, translate(name));
        row.mark = parse_hex(hex).map(MenuMark::Swatch);
        if tab.color.as_ref().is_some_and(|c| c.as_str() == hex) {
            row.icon = Some(Icon::Check);
        }
        palette.submenu.push(Item(row));
    }
    entries.extend([
        Item(palette),
        Separator,
        Item(MenuItem::new(
            "pin",
            if tab.pinned {
                tr!("Unpin Tab")
            } else {
                tr!("Pin Tab")
            },
        )),
        Separator,
    ]);
    if !tab.pinned {
        let mut close = MenuItem::new("close", tr!("Close Tab"));
        close.shortcut = s
            .settings
            .keymap
            .chord(ShortcutId::CloseTab)
            .map(|c| c.as_str().to_owned());
        entries.push(Item(close));
    }
    for (key, label, scope) in [
        ("others", tr!("Close Other Tabs"), TabCloseScope::Other),
        ("left", tr!("Close Tabs to the Left"), TabCloseScope::Left),
        (
            "right",
            tr!("Close Tabs to the Right"),
            TabCloseScope::Right,
        ),
    ] {
        let mut item = MenuItem::new(key, label);
        item.disabled = project.closable_tabs(tab.id, scope).is_empty();
        entries.push(Item(item));
    }
    entries
}
