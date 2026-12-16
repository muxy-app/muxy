use muxy_app_core::settings::Keymap;
use muxy_core::{capability::Capabilities, release::Channel, tr};
use rune::{App, Key, KeyEvent, MenuItem, Mods, Tx};

use super::{ABOUT, Id, all, backends, keymap};
use crate::desktop::Desktop;

type Item = MenuItem<Desktop>;

pub(crate) fn install(app: App<Desktop>, keys: &Keymap) -> App<Desktop> {
    #[cfg(target_os = "macos")]
    if !cfg!(test) && !rune::is_headless() {
        let handle = app.handle();
        return app.standard_menus().on_ready(move |_| {
            handle.update(|d, _| {
                let s = &mut d.model;
                if let Some(handle) = &d.runner.handle
                    && let Err(error) = refresh(handle, &s.settings.keymap, &s.capabilities)
                {
                    s.problems.set_error(Some(error.to_string()));
                }
            });
        });
    }
    items(keys, &backends()).into_iter().fold(
        app.app_menu_title(Channel::current().app_name()),
        App::menu_item,
    )
}

#[cfg(target_os = "macos")]
pub(crate) fn refresh(
    handle: &rune::AppHandle<Desktop>,
    keys: &Keymap,
    caps: &Capabilities,
) -> Result<(), rune::MenuError> {
    muxy_ui_next::menu_bar::replace(
        handle,
        Channel::current().app_name(),
        items(keys, caps),
        action(keys, Id::DockFloatingTerminal),
    )
}

fn edit(tx: &mut Tx, id: Id, key: char) {
    if tx.text_focused() {
        tx.send_key(KeyEvent {
            key: Key::Command(key),
            mods: Mods::CMD,
        });
    } else if tx.active_key_context().has_tag("TerminalPane") {
        tx.dispatch_action(id.name());
    }
}

fn action(keys: &Keymap, id: Id) -> Option<Item> {
    let (item, shortcut) = if id == Id::TextInputCut {
        let shortcut = keys
            .chord(id)
            .and_then(|k| keymap::menu_shortcut(k.as_str()));
        (
            Item::new(tr!("Cut"), |_, tx| edit(tx, Id::TextInputCut, 'x')),
            shortcut,
        )
    } else {
        let command = all().find(|c| c.shortcut == Some(id))?;
        let item = Item::with_action(command.title(), move |_, tx| match id {
            Id::Copy => edit(tx, id, 'c'),
            Id::Paste => edit(tx, id, 'v'),
            Id::SelectAll => edit(tx, id, 'a'),
            _ => tx.dispatch_action(command.id()),
        });
        let shortcut = if id == Id::SelectAll {
            keys.chord(Id::TextInputSelectAll)
                .and_then(|k| keymap::menu_shortcut(k.as_str()))
        } else {
            command.menu_shortcut(keys)
        };
        (item, shortcut)
    };
    let item = item.id(id.name());
    Some(match shortcut {
        Some(key) => item.key_equivalent(key).keys_first(),
        None => item,
    })
}

fn items(keys: &Keymap, caps: &Capabilities) -> Vec<Item> {
    let mut items = Vec::new();
    if cfg!(target_os = "macos") {
        items.push(
            Item::about(ABOUT.title(), |_, tx| tx.dispatch_action(ABOUT.id())).id(ABOUT.id()),
        );
        items.push(Item::separator());
    }
    let commands = |ids: &[Id]| {
        ids.iter()
            .copied()
            .filter(|id| {
                id.definition()
                    .feature()
                    .is_none_or(|f| caps.has_backend(f))
            })
            .filter_map(|id| action(keys, id))
            .collect::<Vec<_>>()
    };
    items.extend(commands(&[
        Id::OpenSettings,
        Id::OpenKeyboardShortcuts,
        Id::CheckForUpdates,
        Id::InstallCommandLineTool,
    ]));
    items.push(Item::separator());
    if cfg!(target_os = "macos") {
        items.push(Item::submenu(tr!("Services"), []).id("services"));
        items.push(Item::separator());
        items.extend(commands(&[Id::HideApp, Id::HideOthers, Id::ShowAll]));
        items.push(Item::separator());
    }
    items.extend(commands(&[Id::Quit, Id::EndAllSessionsAndQuit]));
    for (name, groups) in [
        (tr!("Edit"), EDIT),
        (tr!("File"), FILE),
        (tr!("View"), VIEW),
        ("Window".into(), WINDOW),
    ] {
        for (index, group) in groups.iter().enumerate() {
            if index > 0 {
                items.push(Item::separator().menu(&*name));
            }
            for mut item in commands(group) {
                if name == "Window" && item.item_id() == Id::CloseTab.name() {
                    item = item.id("window.close_tab");
                }
                items.push(item.menu(&*name));
            }
        }
    }
    items
}

const EDIT: &[&[Id]] = &[
    &[Id::TextInputCut, Id::Copy, Id::Paste, Id::SelectAll],
    &[Id::Find, Id::FindNext, Id::FindPrevious],
    &[Id::PreviousPrompt, Id::NextPrompt, Id::SelectCommandOutput],
];

const FILE: &[&[Id]] = &[
    &[
        Id::NewTab,
        Id::NewBrowserTab,
        Id::NewHomeTab,
        Id::NewTabInProject,
        Id::NewWorktree,
        Id::SwitchWorktree,
        Id::AddProject,
    ],
    &[Id::CloseTab],
];

const VIEW: &[&[Id]] = &[
    &[Id::ToggleCommandPalette],
    &[Id::ToggleComposer, Id::EnhancePrompt],
    &[
        Id::ToggleSidebar,
        Id::ToggleAgentsPanel,
        Id::ToggleAgentSessions,
        Id::ToggleFloatingTerminals,
        Id::ToggleStatusBar,
        Id::ToggleTopBarButtons,
        Id::ToggleFullScreen,
    ],
    &[Id::ToggleThemePicker],
    &[Id::IncreaseFontSize, Id::DecreaseFontSize],
];

const WINDOW: &[&[Id]] = &[
    &[Id::Minimize, Id::Zoom],
    &[
        Id::SplitRight,
        Id::SplitDown,
        Id::FocusPaneLeft,
        Id::FocusPaneRight,
        Id::FocusPaneUp,
        Id::FocusPaneDown,
        Id::ToggleZoomPane,
        Id::EqualizeSplits,
        Id::FocusNextPane,
        Id::FocusPreviousPane,
        Id::ResizePaneLeft,
        Id::ResizePaneRight,
        Id::ResizePaneUp,
        Id::ResizePaneDown,
        Id::ClosePane,
        Id::CloseTab,
    ],
    &[
        Id::NextTab,
        Id::PreviousTab,
        Id::MoveTabLeft,
        Id::MoveTabRight,
        Id::RenameTab,
    ],
    &[Id::NavigateBack, Id::NavigateForward],
    &[Id::PreviousProject, Id::NextProject, Id::SwitchProject],
    &Id::TABS,
    &Id::PROJECTS,
];

#[cfg(test)]
mod tests;
