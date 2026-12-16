use crate::state::moves::{Destination, Moving};
use muxy_app_core::{PROJECT_COLORS, Project, TabCloseScope, TabPlace, TabSide};
use muxy_core::{l10n::translate, shortcuts::ShortcutId as Id};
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
    let origin = ui.tab_menu.origin();
    let menu = Menu {
        key: &key,
        name: &tr!("Tab"),
        context: true,
        entries: items(s, project, tab),
    };
    stack.menu_with_minimum(
        menu,
        muxy_ui_next::theme::Metrics::tab_menu_width,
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
            if key == "rename" {
                d.model
                    .windows
                    .entry(Win::Main)
                    .or_default()
                    .tab_dialog
                    .position_editor(origin);
            }
        },
    )
}

fn items(s: &S, project: &Project, tab: &Tab) -> Vec<MenuEntry> {
    use Id::{
        CloseTabsToTheLeft, CloseTabsToTheRight, MoveTabToNewWindow, NewTabToTheLeft,
        NewTabToTheRight,
    };
    use TabCloseScope::{Left, Other, Right};
    let active = s.command_tab(Win::Main).is_some_and(|t| t.id == tab.id);
    let item = |key, title: std::borrow::Cow<'_, str>, action| {
        let mut row = MenuItem::new(key, title);
        if active || action == Id::CloseTab {
            row.shortcut = s.settings.keymap.chord(action).map(ToString::to_string);
        }
        row.disabled = match action {
            Id::CloseOtherTabs => Some(Other),
            CloseTabsToTheLeft => Some(Left),
            CloseTabsToTheRight => Some(Right),
            _ => None,
        }
        .is_some_and(|scope| project.closable_tabs(tab.id, scope).is_empty());
        Item(row)
    };
    let mut entries = vec![
        item("new-left", tr!("New Tab to the Left"), NewTabToTheLeft),
        item("new-right", tr!("New Tab to the Right"), NewTabToTheRight),
        Separator,
        item("detach", tr!("Move to New Window"), MoveTabToNewWindow),
    ];
    entries.extend(destinations(s, project));
    entries.push(Separator);
    entries.push(item("rename", tr!("Rename Tab"), Id::RenameTab));
    if tab.custom_title.is_some() {
        entries.push(item("reset", tr!("Reset Title"), Id::ResetTabTitle));
    }
    let mut palette = MenuItem::new("color", tr!("Color"));
    let mut default = MenuItem::new("default", tr!("Default"));
    default.mark = Some(MenuMark::Check(tab.color.is_none()));
    palette.submenu.extend([Item(default), Separator]);
    for (name, hex) in PROJECT_COLORS {
        let row = MenuItem::new(hex, translate(name));
        palette.submenu.push(swatch(
            row,
            hex,
            tab.color.as_ref().is_some_and(|c| c.as_str() == hex),
        ));
    }
    let pin = if tab.pinned {
        tr!("Unpin Tab")
    } else {
        tr!("Pin Tab")
    };
    entries.extend([
        Item(palette),
        Separator,
        item("pin", pin, Id::ToggleTabPin),
        Separator,
    ]);
    if !tab.pinned {
        entries.push(item("close", tr!("Close Tab"), Id::CloseTab));
    }
    entries.extend([
        item("others", tr!("Close Other Tabs"), Id::CloseOtherTabs),
        item("left", tr!("Close Tabs to the Left"), CloseTabsToTheLeft),
        item("right", tr!("Close Tabs to the Right"), CloseTabsToTheRight),
    ]);
    entries
}

pub(super) fn swatch(mut item: MenuItem, hex: &str, selected: bool) -> MenuEntry {
    item.mark = parse_hex(hex).map(MenuMark::Swatch);
    item.icon = selected.then_some(Icon::Check);
    Item(item)
}

pub(super) fn destinations(s: &S, project: &Project) -> Option<MenuEntry> {
    let mut menu = MenuItem::new("move-to-project", tr!("Move to Project"));
    let mut seen = std::collections::HashSet::new();
    for p in s
        .navigation_projects()
        .into_iter()
        .filter_map(|id| s.state.project(id))
        .chain(s.state.projects())
        .filter(|p| {
            p.id != project.id
                && p.status() == ProjectStatus::Available
                && s.state.can_move_into(project.id, p.id)
                && seen.insert(p.id)
        })
    {
        menu.submenu
            .push(Item(MenuItem::new(p.id.to_string(), &p.name)));
    }
    (!menu.submenu.is_empty()).then_some(Item(menu))
}
