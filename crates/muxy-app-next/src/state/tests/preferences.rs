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

#[test]
fn live_reload_preserves_dirty_fields_and_close_flushes_them()
-> Result<(), Box<dyn std::error::Error>> {
    let mut h = input::focused();
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    h.click("settings-search");
    h.rt.paste("default worktree");
    h.frame(Duration::ZERO);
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
    h.click("settings-search");
    h.rt.paste("default worktree");
    h.frame(Duration::ZERO);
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
    h.click("settings-search");
    h.rt.paste("font-size");
    h.frame(Duration::ZERO);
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
    h.click("settings-search");
    h.rt.paste("font-size");
    h.frame(Duration::ZERO);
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
