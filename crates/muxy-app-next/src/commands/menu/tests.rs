#![allow(clippy::expect_used, reason = "Menu fixtures and assertions")]

use std::collections::HashSet;
use std::time::Duration;

use muxy_app_core::settings::{Settings, TerminalBindings};
use muxy_core::capability::{Capability, Feature};
use muxy_ui_next::Dialog;
use rune::{Env, MenuLocation, clipboard};

use super::*;
use crate::test_support::{Harness, Headless, restore_fixture, stub_boot};

fn shell() -> Headless {
    let mut h = Harness::new(stub_boot(restore_fixture().expect("restore")))
        .into_headless((900.0, 600.0), Env::default());
    h.frame(Duration::ZERO);
    h
}

fn gpui_menu_order(caps: &Capabilities) -> Vec<&'static str> {
    let mut ids = vec!["App"];
    if cfg!(target_os = "macos") {
        ids.extend(["open_about", "-"]);
    }
    ids.extend(["open_settings", "open_keyboard_shortcuts"]);
    if caps.has_backend(Feature::Updates) {
        ids.push("check_for_updates");
    }
    if caps.has_backend(Feature::CommandLineTool) {
        ids.push("install_command_line_tool");
    }
    if cfg!(target_os = "macos") {
        ids.extend(["-", "services", "-", "hide_app", "hide_others", "show_all"]);
    }
    ids.extend(
        "- quit end_all_sessions_and_quit
        Edit text_input.cut copy paste select_all - find find_next find_previous -
          previous_prompt next_prompt select_command_output
        File new_tab new_browser_tab new_home_tab new_tab_in_project new_worktree
          switch_worktree add_project - close_tab
        View toggle_command_palette - toggle_composer enhance_prompt - toggle_sidebar
          toggle_agents_panel toggle_agent_sessions toggle_floating_terminals toggle_status_bar
          toggle_top_bar_buttons toggle_full_screen - toggle_theme_picker -
          increase_font_size decrease_font_size
        Window minimize zoom - split_right split_down focus_pane_left focus_pane_right
          focus_pane_up focus_pane_down toggle_zoom_pane equalize_splits focus_next_pane
          focus_previous_pane resize_pane_left resize_pane_right resize_pane_up resize_pane_down
          close_pane close_tab - next_tab previous_tab move_tab_left move_tab_right rename_tab -
          navigate_back navigate_forward - previous_project next_project switch_project -
          select_tab1 select_tab2 select_tab3 select_tab4 select_tab5 select_tab6 select_tab7
          select_tab8 select_tab9 - select_project1 select_project2 select_project3 select_project4
          select_project5 select_project6 select_project7 select_project8 select_project9"
            .split_whitespace(),
    );
    ids
}

#[test]
fn menus_match_gpui_order_and_have_workspace_handlers() {
    let h = shell();
    let mut caps = backends();
    for capability in [Capability::Supported, Capability::Unsupported] {
        caps.set(Feature::Updates, capability.clone());
        caps.set(Feature::CommandLineTool, capability);
        let menu = items(&Keymap::default(), &caps);
        let mut ids = Vec::new();
        let mut unique = HashSet::new();
        let mut previous = None;
        for item in &menu {
            if previous != Some(item.location()) {
                previous = Some(item.location());
                ids.push(match item.location() {
                    MenuLocation::App => "App",
                    MenuLocation::Named(name) => name,
                    _ => "unknown",
                });
            }
            if item.is_separator() {
                ids.push("-");
                continue;
            }
            let id = item.item_id();
            assert!(unique.insert(id), "{id}");
            let command = id.strip_prefix("window.").unwrap_or(id);
            ids.push(command);
            assert_eq!(item.is_about(), command == "open_about");
            assert_eq!(item.is_submenu(), command == "services");
            if !item.is_submenu() {
                assert!(item.action().is_some() && !item.title().is_empty(), "{id}");
                if id != Id::TextInputCut.name() {
                    assert!(h.rt.is_action_available(command), "{id}");
                }
            }
        }
        assert_eq!(ids, gpui_menu_order(&caps));
    }
}

fn pick(h: &mut Headless, id: Id) {
    let item = action(&h.rt.state.model.settings.keymap, id).expect("menu item");
    h.rt.update(|d, tx| assert!(item.invoke(d, tx)));
    h.frame(Duration::ZERO);
}

#[test]
fn menu_equivalents_follow_the_keymap_and_defer_to_window_routing() {
    let keys = Keymap::default()
        .with_binding(
            Id::CloseTab.name(),
            Some("ctrl-alt-y".parse().expect("chord")),
        )
        .expect("binding");
    for item in items(&keys, &backends()) {
        if item.action().is_none() {
            continue;
        }
        let id = match item.item_id() {
            "window.close_tab" => Id::CloseTab.name(),
            "select_all" => Id::TextInputSelectAll.name(),
            id => id,
        };
        let expected = keys
            .binding(id)
            .map(|key| keymap::menu_shortcut(key.as_str()).expect(id));
        assert_eq!(item.key_equivalent_shortcut(), expected.as_ref(), "{id}");
        assert!(expected.is_none() || item.is_keys_first(), "{id}");
    }
}

#[test]
fn numbered_menu_actions_follow_the_current_project_and_tab() {
    let mut h = shell();
    let before = h.rt.state.model.state.current_project_id();
    pick(&mut h, Id::SelectProject1);
    assert_ne!(h.rt.state.model.state.current_project_id(), before);
    pick(&mut h, Id::SelectProject2);
    assert_eq!(h.rt.state.model.state.current_project_id(), before);
    pick(&mut h, Id::SelectTab1);
    assert_eq!(h.rt.state.model.main_tab().expect("single").panes.len(), 1);
    pick(&mut h, Id::SelectTab2);
    assert_eq!(h.rt.state.model.main_tab().expect("split").panes.len(), 3);
}

#[test]
fn edit_menu_targets_the_focused_field_over_the_terminal() {
    let mut h = shell();
    let board = clipboard::memory();
    h.rt.use_clipboard(&board);
    h.rt.update(|d, _| {
        let mut dialog = Dialog::form("Name", "Save", "Cancel");
        dialog.input = Some(("original".into(), String::new()));
        d.model
            .windows
            .entry(crate::state::window::Win::Main)
            .or_default()
            .background
            .open(dialog, |_, _, _| {})
            .expect("dialog");
    });
    h.frame(Duration::from_millis(300));
    h.rt.update(|_, tx| tx.focus("background-stop-input", false));
    h.frame(Duration::ZERO);
    pick(&mut h, Id::SelectAll);
    pick(&mut h, Id::Copy);
    assert_eq!(board.text().expect("copied").as_str(), "original");
    board.set_text("replacement");
    pick(&mut h, Id::Paste);
    pick(&mut h, Id::SelectAll);
    pick(&mut h, Id::TextInputCut);
    assert_eq!(board.text().expect("cut").as_str(), "replacement");
    h.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods::CMD,
    });
    h.frame(Duration::ZERO);
    board.set_text("other");
    pick(&mut h, Id::SelectAll);
    pick(&mut h, Id::Copy);
    assert_eq!(board.text().expect("undo").as_str(), "replacement");
}

#[test]
fn edit_commands_reach_only_a_focused_terminal() {
    let mut rt = rune::Runtime::new(
        Vec::<Id>::new(),
        |_, _| {
            let mut root = rune::col()
                .child(
                    rune::text("Terminal")
                        .key("terminal")
                        .focusable(true)
                        .key_context("TerminalPane"),
                )
                .child(
                    rune::text("Picker")
                        .key("picker")
                        .focusable(true)
                        .key_context("Picker"),
                );
            for id in [Id::Copy, Id::Paste, Id::SelectAll] {
                root = root.on_action_id(id.name(), move |received: &mut Vec<Id>, _| {
                    received.push(id);
                    true
                });
            }
            root
        },
        (900.0, 600.0),
        Env::default(),
    )
    .with_keymap(keymap::build(
        &Settings::default(),
        &TerminalBindings::default(),
    ));
    rt.frame(0.0);
    for focus in ["terminal", "picker"] {
        rt.update(|_, tx| tx.focus(focus, false));
        rt.frame(0.0);
        assert_eq!(
            rt.active_key_context().has_tag("TerminalPane"),
            focus == "terminal"
        );
        for (id, key) in [(Id::Copy, 'c'), (Id::Paste, 'v'), (Id::SelectAll, 'a')] {
            rt.update(|_, tx| edit(tx, id, key));
            rt.frame(0.0);
        }
        assert_eq!(rt.state, [Id::Copy, Id::Paste, Id::SelectAll]);
    }
}
