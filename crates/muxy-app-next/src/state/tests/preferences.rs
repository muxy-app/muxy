use super::input::{shortcut, tap};
use super::*;
use muxy_app_core::settings::{Settings, TerminalSettings};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, Mods};

#[test]
fn offline_settings_reuses_the_tab_and_restores_keyboard_navigation() {
    let mut h = Harness::new(stub_boot(empty())).into_headless((1200., 720.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    let open = |h: &mut crate::test_support::Headless| {
        tap(h, Key::Command(','), shortcut(Id::OpenSettings));
    };
    open(&mut h);
    let tab = h.rt.state.model.state.settings_tab().expect("settings");
    open(&mut h);
    assert_eq!(h.rt.state.model.state.settings_tab(), Some(tab));
    let state = muxy_app_core::store::load(&h.rt.state.runner.state_path).expect("restore");
    let mut h = Harness::new(stub_boot(state)).into_headless((1200., 720.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    tap(&mut h, Key::Command('f'), shortcut(Id::SearchSettings));
    h.rt.paste("zoom density");
    h.frame(Duration::ZERO);
    assert!(h.rt.find("interface-size").is_some());
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.find("status-bar").is_some());
    for mods in [Mods::NONE, Mods::SHIFT] {
        for _ in 0..28 {
            tap(&mut h, Key::Tab, mods);
            assert!(h.rt.active_key_context().has_tag("SettingsTab"));
        }
    }
    tap(&mut h, Key::Command('w'), shortcut(Id::CloseSettings));
    assert!(h.rt.state.model.state.settings_tab().is_none());
}

fn search(h: &mut crate::test_support::Headless, query: &str) {
    h.click("settings-search");
    h.rt.paste(query);
    h.frame(Duration::ZERO);
}

#[test]
fn unavailable_quick_terminal_keeps_saved_values_without_offering_edits() {
    use muxy_core::capability::{Capability, Feature};
    let mut h = input::focused();
    let s = &mut h.rt.state.model;
    s.settings.quick_terminal.dark_theme = "Saved theme".into();
    let missing = Capability::Unavailable("No display".into());
    s.capabilities.set(Feature::QuickTerminal, missing);
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "quick-");
    let tree = h.rt.accessibility_tree();
    for value in ["Saved theme", "No display"] {
        let visible = tree
            .nodes
            .iter()
            .any(|(_, n)| n.value() == Some(value) || n.label() == Some(value));
        assert!(visible, "{value}");
    }
    for key in ["quick-enabled", "quick-shortcut", "quick-width"] {
        assert!(h.rt.find(key).is_none(), "{key}");
    }
}

#[test]
fn live_reload_preserves_dirty_fields_and_close_flushes_them()
-> Result<(), Box<dyn std::error::Error>> {
    let mut h = input::focused();
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "default worktree");
    h.click("worktree-template");
    h.rt.paste("../{branch}");
    h.frame(Duration::ZERO);
    h.click("worktree-folder");
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let mut a = Settings::load(&path)?;
    assert_eq!(a.worktrees.default_location.path_template, "../{branch}");
    h.rt.paste("/trees");
    h.frame(Duration::ZERO);
    a.worktrees.default_location.path_template = "src/{branch}".into();
    a.save_worktrees(&path)?;
    h.post(Msg::Command(
        Win::Main,
        crate::commands::all()
            .find(|c| c.shortcut == Some(Id::ReloadConfiguration))
            .expect("reload"),
    ));
    h.frame(Duration::ZERO);
    tap(&mut h, Key::Command('w'), shortcut(Id::CloseSettings));
    let loc = Settings::load(&path)?.worktrees.default_location;
    assert_eq!(loc.path_template, "src/{branch}");
    assert_eq!(loc.parent_path, "/trees");
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "default worktree");
    h.click("worktree-folder");
    h.rt.paste("next");
    h.frame(Duration::ZERO);
    h.post(Msg::Session(Win::Main, SessionCmd::Quit));
    h.frame(Duration::ZERO);
    assert!(
        Settings::load(&path)?
            .worktrees
            .default_location
            .parent_path
            .contains("next")
    );
    Ok(())
}

#[test]
fn slider_previews_then_merges_an_outside_edit_on_close() -> Result<(), Box<dyn std::error::Error>>
{
    let mut h = input::focused();
    let path = h.rt.state.runner.state_path.with_file_name("terminal.toml");
    let before = TerminalSettings::load_native(&path)?;
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "font-size");
    let (x, y) = h.rt.find("font-size").expect("slider");
    h.rt.pointer_down(x, y);
    h.frame(Duration::ZERO);
    let after = h.rt.state.model.terminal.font_size;
    assert_ne!(before.font_size.to_bits(), after.to_bits());
    assert_eq!(TerminalSettings::load_native(&path)?, before);
    TerminalSettings::edit_native(&path, |t| t.set_preference("copy-on-select", "true"))?;
    tap(&mut h, Key::Command('w'), shortcut(Id::CloseSettings));
    assert!(h.rt.state.model.state.settings_tab().is_none());
    let saved = TerminalSettings::load_native(&path)?;
    assert_eq!(saved.font_size.to_bits(), after.to_bits());
    assert_eq!(saved.options.copy_on_select, Some(true));
    Ok(())
}

#[test]
fn preview_tracks_reload_and_reverts_if_disk_becomes_invalid()
-> Result<(), Box<dyn std::error::Error>> {
    let mut h = input::focused();
    let path = h.rt.state.runner.state_path.with_file_name("terminal.toml");
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "font-size");
    let (x, y) = h.rt.find("font-size").expect("slider");
    h.rt.pointer_down(x, y);
    h.frame(Duration::ZERO);
    let preview = h.rt.state.model.terminal.font_size;
    let base = TerminalSettings::edit_native(&path, |t| t.set_preference("font-size", "16"))?;
    h.post(Msg::Reloaded(None, super::super::socket::load(&path)));
    h.frame(Duration::ZERO);
    assert_eq!(
        preview.to_bits(),
        h.rt.state.model.terminal.font_size.to_bits()
    );
    std::fs::write(&path, "[broken")?;
    h.rt.pointer_up(x, y);
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.state.model.terminal, base);
    assert_eq!(std::fs::read_to_string(path)?, "[broken");
    Ok(())
}

#[test]
fn recorded_commands_and_terminal_bindings_cannot_steal_each_others_keys()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::preferences::Change;
    use muxy_app_core::settings::TerminalEdit;
    let mut h = input::focused();
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let term = path.with_file_name("terminal.toml");
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    h.click("settings-category-Commands");
    h.click("commands");
    h.rt.paste("Build");
    h.frame(Duration::ZERO);
    h.click("command-text");
    h.rt.paste("cargo build");
    h.frame(Duration::ZERO);
    h.click("save-commands");
    let id = Settings::load(&path)?.commands[0].shortcut_id();
    h.click(&id);
    h.rt.physical_input(rune::PhysicalInput::Key {
        key: rune::PhysicalKeyCode::KeyY,
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::NONE
        },
        pressed: true,
        repeat: false,
        text: None,
        consumed_mods: Mods::NONE,
    });
    h.frame(Duration::ZERO);
    let y = "ctrl-shift-y".parse()?;
    assert_eq!(Settings::load(&path)?.keymap.binding(&id), Some(&y));
    let x = "ctrl-alt-x".parse::<muxy_app_core::settings::KeyChord>()?;
    let bind = |previous, key| {
        Msg::Modify(
            "terminal-keybindings",
            Box::new(Change::Terminal(TerminalEdit::Binding {
                previous,
                binding: Some((key, "text:\\e[A".into())),
            })),
        )
    };
    h.post(bind(None, x.clone()));
    h.frame(Duration::ZERO);
    let before = TerminalSettings::load_native(&term)?;
    assert!(before.keybindings.action(&x).is_some());
    h.post(bind(Some(x), y.clone()));
    h.frame(Duration::ZERO);
    h.post(Msg::Modify(
        "shortcut",
        Box::new(Change::Shortcut(id.clone(), Some("ctrl-alt-x".into()))),
    ));
    h.frame(Duration::ZERO);
    assert_eq!(TerminalSettings::load_native(&term)?, before);
    assert_eq!(h.rt.state.model.terminal, before);
    assert_eq!(Settings::load(&path)?.keymap.binding(&id), Some(&y));
    Ok(())
}

#[test]
fn settings_pickers_escape_both_split_axes() {
    for direction in [Right, muxy_app_core::Direction::Down] {
        let mut s = empty();
        let tab = s.show_settings_tab(None, "Settings").expect("settings");
        let pane = active(&s);
        s.split_pane(pane, direction).expect("split");
        s.set_ratio(tab, &[], 0.3).expect("ratio");
        s.focus_pane(pane).expect("focus");
        let mut h = Harness::new(stub_boot(s)).into_headless((1000., 800.), Env::default());
        h.rt.window_focus(true);
        h.frame(Duration::ZERO);
        search(&mut h, "cursor-style");
        h.click("cursor-style");
        h.click("setting-choice-option-block_hollow");
        assert_eq!(
            h.rt.state.model.terminal.options.cursor_style,
            Some(CursorShape::Hollow)
        );
    }
}

#[test]
fn only_confirmed_reset_clears_bindings_and_pane_preferences()
-> Result<(), Box<dyn std::error::Error>> {
    let mut h = input::focused();
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let term = path.with_file_name("terminal.toml");
    std::fs::write(&term, "keybindings = ['ctrl+y=text:override']")?;
    h.post(Msg::Preference("directory", "true".into()));
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "terminal-reset");
    for answer in [Answer::Cancel, Answer::Confirm] {
        assert!(!h.rt.state.model.terminal.keybindings.bindings.is_empty());
        h.click("terminal-reset");
        assert!(h.rt.state.model.windows[&Win::Main].tab_dialog.is_open());
        let prompt = h.rt.state.model.windows[&Win::Main].prompts[0].0;
        h.post(Msg::Answer(Win::Main, prompt, answer));
        h.frame(Duration::from_millis(350));
    }
    assert_eq!(
        TerminalSettings::load_native(&term)?,
        TerminalSettings::default()
    );
    assert_eq!(
        Settings::load(&path)?.panes,
        muxy_app_core::settings::PaneSettings::default()
    );
    Ok(())
}

#[test]
fn the_filtered_provider_and_prompt_overrides_save_and_reset()
-> Result<(), Box<dyn std::error::Error>> {
    let mut h = input::focused();
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    search(&mut h, "prompt-provider");
    h.click("prompt-provider");
    h.rt.paste("codex");
    h.frame(Duration::ZERO);
    tap(&mut h, Key::Enter, Mods::NONE);
    let load = |h: &crate::test_support::Headless| {
        Settings::load(&h.rt.state.runner.state_path.with_file_name("settings.toml")).map(|a| a.ai)
    };
    assert_eq!(load(&h)?.providers["prompt"], "codex");
    for id in ["prompt-instructions", "prompt-model"] {
        h.post(Msg::Preference(id, "  custom  ".into()));
        h.frame(Duration::ZERO);
        assert_eq!(load(&h)?.prompts[id], "custom");
        h.post(Msg::Preference(id, String::new()));
        h.frame(Duration::ZERO);
        assert!(!load(&h)?.prompts.contains_key(id));
    }
    Ok(())
}
