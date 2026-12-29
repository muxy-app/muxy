#![allow(
    clippy::float_cmp,
    reason = "Configuration values and integer zoom steps must round-trip exactly"
)]

use muxy_core::shortcuts::ShortcutId;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use muxy_app_core::ServerId;
use muxy_app_core::settings::{
    Appearance, InterfaceSize, KeyChord, Keymap, PairedServer, ServerEntry, Settings, SidebarView,
    TerminalSettings,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "muxy-settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn write(&self, name: &str, source: &str) -> Result<PathBuf> {
        let path = self.0.join(name);
        fs::write(&path, source)?;
        Ok(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn settings_from_versions_with_project_removal_options_still_load() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[projects]\nremove_on_last_tab = true\nconfirm_empty_project_removal = true\n",
    )?;
    let mut settings = Settings::load(&path)?;
    settings.set_confirm_running_process(false, &path)?;
    let saved = Settings::load(&path)?;
    assert!(!saved.window.confirm_running_process);
    Ok(())
}

#[test]
fn unrecognized_settings_are_ignored_on_load_and_restore() -> Result {
    let fixture = Fixture::new()?;
    let source = "[from_a_newer_app]\nanything = 1\n\n[appearance]\nlayout = \"tab_focused\"\n\
                  tab_focused_focus = true\ntab_focused_project_order = \"name\"\n\
                  sidebar_hosts = \"nowhere\"\ntips_visible = false\n\n[projects]\n\
                  search_skp = [\"private\"]\nsearch_root = \"/code\"\n\n[window]\n\
                  default_size = [1, 1]\nconfirm_running_process = false\n";
    let path = fixture.write("settings.toml", source)?;
    let loaded = Settings::load(&path)?;
    assert!(!loaded.appearance.tips_visible);
    assert!(!loaded.appearance.sidebar_focus);
    assert_eq!(
        loaded.appearance.sidebar_project_order,
        Settings::default().appearance.sidebar_project_order
    );
    assert_eq!(
        loaded.appearance.sidebar_hosts,
        Settings::default().appearance.sidebar_hosts
    );
    assert_eq!(
        loaded.projects.search_root.as_deref(),
        Some(std::path::Path::new("/code"))
    );
    assert_eq!(loaded.projects.search_skip, Vec::<String>::new());
    assert!(!loaded.window.confirm_running_process);
    assert_eq!(
        loaded.window.default_size,
        Settings::default().window.default_size
    );
    assert_eq!(fs::read_to_string(&path)?, source);
    let state = muxy_app_core::AppState::bootstrap()?;
    let restored: Settings = toml::from_str(&muxy_app_core::backup::remap_settings(
        source, &state, &state,
    )?)?;
    assert_eq!(restored, loaded);
    Ok(())
}

#[test]
fn project_sort_modes_preserve_legacy_name_settings_and_unrelated_preferences() -> Result {
    use muxy_app_core::settings::{Appearance, ProjectOrder};

    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[appearance]\nsidebar_project_order = \"name\"\ntips_visible = false\n[window]\nconfirm_running_process = false\n",
    )?;
    let mut appearance = Appearance::load(&path)?;
    assert_eq!(appearance.sidebar_project_order, ProjectOrder::Name);
    for order in [
        ProjectOrder::NameDescending,
        ProjectOrder::RecentlyActive,
        ProjectOrder::DateAdded,
        ProjectOrder::Manual,
        ProjectOrder::Name,
    ] {
        let previous = appearance.clone();
        appearance.sidebar_project_order = order;
        appearance = appearance.save_changes(&previous, &path)?;
        let saved = Settings::load(&path)?;
        assert_eq!(saved.appearance, appearance);
        assert!(!saved.appearance.tips_visible);
        assert!(!saved.window.confirm_running_process);
    }
    Ok(())
}

#[test]
fn saving_appearance_replaces_a_section_the_app_ignored() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "appearance = false
[window]
confirm_running_process = false
",
    )?;
    let previous = Appearance::load(&path)?;
    let mut appearance = previous.clone();
    appearance.tips_visible = !appearance.tips_visible;
    let saved = appearance.save_changes(&previous, &path)?;
    assert_eq!(saved.tips_visible, appearance.tips_visible);
    assert_eq!(Appearance::load(&path)?, saved);
    assert!(!Settings::load(&path)?.window.confirm_running_process);
    Ok(())
}

#[test]
fn sidebar_servers_start_with_this_computer_expanded_and_keep_each_choice() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "[appearance]\ntips_visible = false\n")?;
    let mut appearance = Appearance::load(&path)?;
    let remote = ServerId::new();
    assert!(appearance.server_expanded(ServerId::local()));
    assert!(!appearance.server_expanded(remote));

    let previous = appearance.clone();
    appearance
        .sidebar_servers_expanded
        .insert(ServerId::local(), false);
    appearance.sidebar_servers_expanded.insert(remote, true);
    appearance = appearance.save_changes(&previous, &path)?;
    let saved = Appearance::load(&path)?;
    assert_eq!(saved, appearance);
    assert!(!saved.server_expanded(ServerId::local()));
    assert!(saved.server_expanded(remote));
    assert!(!saved.tips_visible);

    let stale = saved.clone();
    let mut other = saved.clone();
    let elsewhere = ServerId::new();
    other.sidebar_servers_expanded.insert(elsewhere, true);
    other.save_changes(&stale, &path)?;
    let mut here = stale.clone();
    here.sidebar_servers_expanded.remove(&remote);
    let merged = here.save_changes(&stale, &path)?;
    assert!(
        merged.server_expanded(elsewhere),
        "another app's choice is kept"
    );
    assert!(!merged.sidebar_servers_expanded.contains_key(&remote));
    assert_eq!(Appearance::load(&path)?, merged);
    Ok(())
}

#[test]
fn settings_saved_with_removed_sidebar_lines_still_load() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[appearance]\nsidebar_vibrancy = true\nsidebar_vibrancy_level = 20\nsidebar_header_visible = true\nstatus_bar_visible = false\n",
    )?;
    let mut settings = Settings::load(&path)?;
    assert!(!settings.appearance.status_bar_visible);

    let previous = settings.appearance.clone();
    settings.appearance.tips_visible = false;
    settings.appearance = settings.appearance.save_changes(&previous, &path)?;
    let loaded = Settings::load(&path)?;
    assert!(!loaded.appearance.status_bar_visible);
    assert!(!loaded.appearance.tips_visible);
    Ok(())
}

#[test]
fn an_unknown_sidebar_view_lists_projects_and_a_saved_one_stays() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "layout = \"tab_focused\"\n[appearance]\nsidebar_view = \"boards\"\nstatus_bar_visible = false\n",
    )?;
    let mut appearance = Settings::load(&path)?.appearance;
    assert_eq!(appearance.sidebar_view, SidebarView::Projects);
    assert!(!appearance.status_bar_visible);

    let previous = appearance.clone();
    appearance.sidebar_view = SidebarView::Tabs;
    appearance.agents_panel_in_tab_view = true;
    appearance.save_changes(&previous, &path)?;
    let loaded = Settings::load(&path)?.appearance;
    assert_eq!(loaded.sidebar_view, SidebarView::Tabs);
    assert!(loaded.agents_panel_in_tab_view);
    Ok(())
}

#[test]
fn sidebar_footer_is_shown_unless_the_saved_settings_hide_it() -> Result {
    let fixture = Fixture::new()?;
    for (source, visible) in [
        ("[appearance]\nstatus_bar_visible = false\n", true),
        ("[appearance]\nsidebar_footer_visible = false\n", false),
    ] {
        let path = fixture.write("settings.toml", source)?;
        let mut settings = Settings::load(&path)?;
        assert_eq!(settings.appearance.sidebar_footer_visible, visible);

        let previous = settings.appearance.clone();
        settings.appearance.tips_visible = false;
        settings.appearance = settings.appearance.save_changes(&previous, &path)?;
        assert_eq!(
            Settings::load(&path)?.appearance.sidebar_footer_visible,
            visible
        );
    }
    Ok(())
}

#[test]
fn top_bar_buttons_are_shown_unless_the_saved_settings_hide_them() -> Result {
    let fixture = Fixture::new()?;
    for (source, visible) in [
        ("[appearance]\nopen_in_app_button = false\n", true),
        ("[appearance]\ntop_bar_buttons_visible = false\n", false),
    ] {
        let path = fixture.write("settings.toml", source)?;
        let mut settings = Settings::load(&path)?;
        assert_eq!(settings.appearance.top_bar_buttons_visible, visible);

        let previous = settings.appearance.clone();
        settings.appearance.tips_visible = false;
        settings.appearance = settings.appearance.save_changes(&previous, &path)?;
        assert_eq!(
            Settings::load(&path)?.appearance.top_bar_buttons_visible,
            visible
        );
    }
    Ok(())
}

#[test]
fn agents_panel_visibility_preserves_saved_choices_and_older_settings() -> Result {
    let fixture = Fixture::new()?;
    for (source, visible) in [
        ("[window]\nconfirm_running_process = false\n", true),
        ("[appearance]\nstatus_bar_visible = false\n", true),
        ("[appearance]\nagents_panel_visible = false\n", false),
    ] {
        let path = fixture.write("settings.toml", source)?;
        let mut settings = Settings::load(&path)?;
        assert_eq!(settings.appearance.agents_panel_visible, visible);
        assert_eq!(fs::read_to_string(&path)?, source);

        let previous = settings.appearance.clone();
        settings.appearance.tips_visible = false;
        settings.appearance = settings.appearance.save_changes(&previous, &path)?;
        assert_eq!(Settings::load(&path)?, settings);
        assert_eq!(settings.appearance.agents_panel_visible, visible);
    }
    Ok(())
}

#[test]
fn agents_panel_docking_preserves_legacy_floating_settings_and_saved_geometry() -> Result {
    use muxy_app_core::settings::AgentsPanelDock;

    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[appearance]\nagents_panel_detached = true\nagents_panel_frame = [80.0, 90.0, 300.0, 400.0]\nagents_panel_docked_height = 200.0\n",
    )?;
    let mut settings = Settings::load(&path)?;
    assert_eq!(settings.appearance.agents_panel_dock, AgentsPanelDock::Left);
    assert!(settings.appearance.agents_panel_detached);
    let previous = settings.appearance.clone();
    settings.appearance.agents_panel_dock = AgentsPanelDock::Right;
    settings.appearance.agents_panel_right_width = Some(410.0);
    settings.appearance = settings.appearance.save_changes(&previous, &path)?;
    let loaded = Settings::load(&path)?;
    assert_eq!(loaded, settings);
    assert_eq!(
        loaded.appearance.agents_panel_frame,
        previous.agents_panel_frame
    );
    assert_eq!(loaded.appearance.agents_panel_docked_height, Some(200.0));
    assert!(loaded.appearance.agents_panel_detached);
    Ok(())
}

#[test]
fn settings_from_before_the_usage_ping_was_removed_still_load_and_save() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[window]\nconfirm_running_process = false\n\n[privacy]\nusage_ping = false\n",
    )?;
    let mut settings = Settings::load(&path)?;
    assert!(!settings.window.confirm_running_process);
    settings.window.confirm_running_process = true;
    settings.save_window(&path)?;
    assert!(Settings::load(&path)?.window.confirm_running_process);
    Ok(())
}

#[test]
fn saving_close_confirmation_preserves_invalid_files_and_in_memory_preferences() -> Result {
    let fixture = Fixture::new()?;
    let source = "not valid TOML";
    let path = fixture.write("settings.toml", source)?;
    let mut settings = Settings::default();
    assert!(settings.set_confirm_running_process(false, &path).is_err());
    assert!(settings.window.confirm_running_process);
    assert_eq!(fs::read_to_string(&path)?, source);
    let path = fixture.write(
        "settings.toml",
        "window = 'invalid'
",
    )?;
    Settings::default().set_confirm_running_process(false, &path)?;
    assert!(!Settings::load(&path)?.window.confirm_running_process);
    let blocked = fixture.write("blocked", "keep this file")?;
    let mut settings = Settings::default();
    assert!(
        settings
            .set_confirm_running_process(false, &blocked.join("settings.toml"))
            .is_err()
    );
    assert!(settings.window.confirm_running_process);
    assert_eq!(fs::read_to_string(blocked)?, "keep this file");
    Ok(())
}

#[test]
fn every_default_binding_round_trips_and_resolves_both_directions() -> Result {
    let keymap = Keymap::default();
    for action in Keymap::ACTIONS {
        if matches!(
            action,
            ShortcutId::SelectCommandOutput | ShortcutId::DetachTerminal
        ) {
            assert!(keymap.chord(action).is_none());
            continue;
        }
        let chord: KeyChord = keymap
            .chord(action)
            .ok_or("default is unbound")?
            .to_string()
            .parse()?;
        assert_eq!(Some(&chord), keymap.chord(action));
        assert_eq!(keymap.action(&chord), Some(action));
    }
    assert_eq!(keymap.action(&"ctrl-alt-f24".parse()?), None);
    let settings: Settings = toml::from_str(&toml::to_string(&Settings::default())?)?;
    assert_eq!(settings, Settings::default());
    Ok(())
}

#[test]
fn ghostty_theme_is_ignored_because_the_settings_theme_colors_terminals() -> Result {
    let fixture = Fixture::new()?;
    fixture.write("ghostty.conf", "theme = \"Cursor Dark\"\nfont-size = 16\n")?;
    let settings = TerminalSettings::load_native(&fixture.0.join("terminal.toml"))?;
    assert_eq!(settings.font_size, 16.0);
    assert_eq!(settings.options, TerminalSettings::default().options);
    Ok(())
}

#[test]
fn ghostty_includes_apply_last_and_detect_cycles() -> Result {
    let fixture = Fixture::new()?;
    fixture.write("fonts", "font-size = 17\nfont-family = Monaco\n")?;
    fixture.write(
        "ghostty.conf",
        "config-file = ?missing\nconfig-file = fonts\nfont-size = 15\nfont-family = Menlo\n",
    )?;
    let path = fixture.0.join("terminal.toml");
    let migrated = TerminalSettings::load_native(&path)?;
    assert_eq!(migrated.font_size, 17.0);
    assert_eq!(migrated.font_families, ["Menlo", "Monaco"]);
    fs::remove_file(&path)?;
    fixture.write("fonts", "config-file = ghostty.conf\n")?;
    let error = TerminalSettings::load_native(&path)
        .err()
        .ok_or("cycle accepted")?
        .to_string();
    assert!(error.contains("cycle"), "{error}");
    Ok(())
}

#[test]
fn existing_bindings_take_precedence_over_new_project_defaults_and_round_trip() -> Result {
    let fixture = Fixture::new()?;
    for project_action in [
        ShortcutId::AddProject,
        ShortcutId::NewTabInProject,
        ShortcutId::PreviousProject,
        ShortcutId::NextProject,
        ShortcutId::SelectProject1,
        ShortcutId::SelectProject9,
    ] {
        let chord = project_action.definition().keys[0];
        for existing_action in [ShortcutId::NewTab, ShortcutId::Copy] {
            let source = format!("[keymap]\n{} = '{chord}'\n", existing_action.name());
            let path = fixture.write("settings.toml", &source)?;
            let mut settings = Settings::load(&path)?;
            let chord: KeyChord = chord.parse()?;
            assert_eq!(settings.keymap.chord(existing_action), Some(&chord));
            assert_eq!(settings.keymap.action(&chord), Some(existing_action));
            assert_eq!(settings.keymap.chord(project_action), None);
            assert_eq!(fs::read_to_string(&path)?, source);

            settings.set_confirm_running_process(false, &path)?;
            assert_eq!(Settings::load(&path)?, settings);
            fs::write(&path, toml::to_string(&settings)?)?;
            assert_eq!(Settings::load(&path)?, settings);
        }
    }
    Ok(())
}

#[test]
fn defaults_for_new_commands_yield_to_keys_already_bound() -> Result {
    let fixture = Fixture::new()?;
    let custom = "command.build";
    for command in [
        ShortcutId::SwitchProject,
        ShortcutId::RenameTab,
        ShortcutId::MoveTabLeft,
        ShortcutId::MoveTabRight,
        ShortcutId::ResizePaneLeft,
        ShortcutId::ResizePaneRight,
        ShortcutId::ResizePaneUp,
        ShortcutId::ResizePaneDown,
        ShortcutId::FloatPane,
        ShortcutId::DockFloatingTerminal,
        ShortcutId::ShowFloatingTerminalInAllProjects,
        ShortcutId::ShowFloatingTerminalInItsProject,
        ShortcutId::MoveTabToMainWindow,
        ShortcutId::ApplyLayout,
        ShortcutId::OpenProjectInDefaultApp,
        ShortcutId::ToggleAgentSessions,
        ShortcutId::InsertPath,
    ] {
        let key = command.definition().keys[0];
        let chord: KeyChord = key.parse()?;
        assert_eq!(Keymap::default().chord(command), Some(&chord));
        for existing in [ShortcutId::NewTab.name(), custom] {
            let source = format!("[keymap]\n\"{existing}\" = '{chord}'\n");
            let path = fixture.write("settings.toml", &source)?;
            let settings = Settings::load(&path)?;
            assert_eq!(settings.keymap.binding(existing), Some(&chord));
            assert_eq!(settings.keymap.chord(command), None);
            let reloaded: Settings = toml::from_str(&toml::to_string(&settings)?)?;
            assert_eq!(reloaded.keymap, settings.keymap);
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
#[test]
fn default_shortcuts_avoid_shifted_digits_and_symbols_which_arrive_without_shift() -> Result {
    use muxy_app_core::settings::{TerminalAction, TerminalBindings};

    let terminal = TerminalBindings::default();
    let actions = [
        TerminalAction::Text(b"\n".to_vec()),
        TerminalAction::Paste,
        TerminalAction::SelectAll,
        TerminalAction::ScrollTop,
        TerminalAction::ScrollBottom,
        TerminalAction::ScrollPageUp,
        TerminalAction::ScrollPageDown,
        TerminalAction::ResetFontSize,
    ];
    let mut chords = Vec::new();
    for key in muxy_core::shortcuts::ALL
        .iter()
        .flat_map(|shortcut| shortcut.keys)
    {
        chords.push(key.parse::<KeyChord>()?);
    }
    for action in &actions {
        chords.extend(terminal.chords_for_action(action).cloned());
    }
    assert!(chords.len() > actions.len());
    for chord in chords {
        let chord = chord.as_str();
        let key = if chord.ends_with("--") || chord == "-" {
            "-"
        } else {
            chord.rsplit('-').next().ok_or("empty chord")?
        };
        let shifted = chord
            .strip_suffix(key)
            .is_some_and(|modifiers| modifiers.contains("shift-"));
        let unshifted = key.chars().count() == 1 && key.to_lowercase() == key.to_uppercase();
        assert!(!(shifted && unshifted), "{chord} can never be pressed");
    }
    Ok(())
}

#[test]
fn an_existing_binding_keeps_the_key_equalize_splits_defaults_to() -> Result {
    let fixture = Fixture::new()?;
    let key = ShortcutId::EqualizeSplits.definition().keys[0];
    let chord: KeyChord = key.parse()?;
    assert_eq!(
        Keymap::default().action(&chord),
        Some(ShortcutId::EqualizeSplits)
    );
    for existing in ["new_tab", "\"command.tests\""] {
        let source = format!("[keymap]\n{existing} = '{key}'\n");
        let path = fixture.write("settings.toml", &source)?;
        let keymap = Settings::load(&path)?.keymap;
        assert_eq!(keymap.binding(existing.trim_matches('"')), Some(&chord));
        assert_eq!(keymap.chord(ShortcutId::EqualizeSplits), None);
        assert_eq!(fs::read_to_string(&path)?, source);
    }
    Ok(())
}

#[test]
fn a_command_keeps_a_key_a_newer_default_claims_but_cannot_take_one_in_use() -> Result {
    let fixture = Fixture::new()?;
    let key = ShortcutId::NewTabInProject.definition().keys[0];
    let path = fixture.write(
        "settings.toml",
        &format!("[keymap]\n\"command.tests\" = '{key}'\n"),
    )?;
    let keymap = Settings::load(&path)?.keymap;
    let chord: KeyChord = key.parse()?;
    assert_eq!(keymap.binding("command.tests"), Some(&chord));
    assert_eq!(keymap.chord(ShortcutId::NewTabInProject), None);
    assert!(
        keymap
            .with_binding(
                "command.other",
                Some(ShortcutId::NewTab.definition().keys[0].parse()?)
            )
            .is_err()
    );

    let moved = keymap.with_binding("command.tests", Some("ctrl-alt-f24".parse()?))?;
    assert_eq!(moved.chord(ShortcutId::NewTabInProject), Some(&chord));
    assert!(moved.with_binding("command.tests", Some(chord)).is_err());
    Ok(())
}

#[test]
fn legacy_project_tab_conflicts_load_without_changing_existing_bindings() -> Result {
    let fixture = Fixture::new()?;
    for key in ["cmd-shift-n", "ctrl-alt-n"] {
        let source = format!("[keymap]\nnew_tab_in_project = '{key}'\nnew_tab = '{key}'\n");
        let path = fixture.write("settings.toml", &source)?;
        let keymap = Settings::load(&path)?.keymap;
        let chord: KeyChord = key.parse()?;
        assert_eq!(keymap.chord(ShortcutId::NewTab), Some(&chord));
        assert_ne!(keymap.chord(ShortcutId::NewTabInProject), Some(&chord));
        assert_eq!(fs::read_to_string(&path)?, source);
        assert!(
            keymap
                .with_binding("new_tab_in_project", Some(chord))
                .is_err()
        );
        keymap.save(&path)?;
        assert!(!fs::read_to_string(&path)?.contains("new_tab_in_project"));
        assert_eq!(Settings::load(&path)?.keymap, keymap);

        let reassigned =
            keymap.with_binding("new_tab_in_project", Some("ctrl-alt-f24".parse()?))?;
        reassigned.save(&path)?;
        assert_eq!(Settings::load(&path)?.keymap, reassigned);
    }
    Ok(())
}

#[test]
fn a_binding_that_fits_only_after_a_later_one_moves_a_default_is_kept() -> Result {
    let fixture = Fixture::new()?;
    let taken = ShortcutId::NewTab.definition().keys[0];
    let path = fixture.write(
        "settings.toml",
        &format!(
            "[keymap]\nclose_tab = '{taken}'\nnew_tab = 'ctrl-alt-f23'\nzz_unknown_action = 'ctrl-alt-f22'\n"
        ),
    )?;
    let keymap = Settings::load(&path)?.keymap;
    assert_eq!(keymap.chord(ShortcutId::CloseTab), Some(&taken.parse()?));
    assert_eq!(
        keymap.chord(ShortcutId::NewTab),
        Some(&"ctrl-alt-f23".parse()?)
    );
    Ok(())
}

#[test]
fn runtime_keymap_rebinding_reset_and_persistence_preserve_contexts_and_other_sections() -> Result {
    use muxy_core::shortcuts::ShortcutSettings;
    let fixture = Fixture::new()?;
    let path = fixture.0.join("settings.toml");
    let settings = Settings::load(&path)?;
    let custom = settings.keymap.with_binding(
        "new_tab",
        Some(ShortcutId::NewHomeTab.definition().keys[0].parse()?),
    )?;
    assert_eq!(custom.binding("new_home_tab"), None);
    assert!(
        custom
            .with_binding(
                "close_tab",
                Some(ShortcutId::NewHomeTab.definition().keys[0].parse()?)
            )
            .is_err()
    );
    custom.save(&path)?;
    let loaded = Settings::load(&path)?;
    assert_eq!(loaded.keymap, custom);
    assert_eq!(loaded.window, settings.window);
    assert_eq!(
        loaded.keymap.keys("text_input.copy", Some("TextInput")),
        vec![ShortcutId::TextInputCopy.definition().keys[0]]
    );
    assert_eq!(
        loaded.keymap.keys("popover.dismiss", Some("Picker")),
        vec!["escape"]
    );
    let reset = loaded.keymap.with_binding("new_tab", None)?;
    reset.save(&path)?;
    assert_eq!(Settings::load(&path)?.keymap, Keymap::default());
    Ok(())
}

#[test]
fn a_command_cannot_be_unbound_while_another_claims_its_default_key() -> Result {
    let claimed = Keymap::default().with_binding(
        "new_tab",
        Some(ShortcutId::NewHomeTab.definition().keys[0].parse()?),
    )?;
    assert!(claimed.with_binding("new_home_tab", None).is_err());
    Ok(())
}

#[test]
fn replaced_shortcuts_stay_replaced_after_a_restart() -> Result {
    use muxy_core::shortcuts::ShortcutSettings;
    let defaults = Keymap::default();
    let new_tab = defaults.chord(ShortcutId::NewTab).ok_or("new tab")?.clone();
    let custom: KeyChord = "ctrl-alt-f24".parse()?;
    let alternate: KeyChord = ShortcutId::PreviousProject.definition().keys[1].parse()?;
    let keymap = defaults
        .with_binding("toggle_sidebar", Some(custom.clone()))?
        .with_replaced("split_right", &new_tab, &[])?
        .with_replaced("split_down", &custom, &[])?
        .with_replaced("command.tests", &alternate, &[])?;

    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "")?;
    keymap.save(&path)?;
    let loaded = Settings::load(&path)?.keymap;
    assert_eq!(loaded, keymap);
    assert_eq!(loaded.chord(ShortcutId::SplitRight), Some(&new_tab));
    assert_eq!(loaded.chord(ShortcutId::NewTab), None);
    assert_eq!(loaded.chord(ShortcutId::SplitDown), Some(&custom));
    assert_eq!(loaded.chord(ShortcutId::ToggleSidebar), None);
    assert_eq!(loaded.binding("command.tests"), Some(&alternate));
    assert!(
        !loaded
            .keys("previous_project", Some("WorkspaceTabs"))
            .iter()
            .any(|key| key == alternate.as_str())
    );
    Ok(())
}

#[test]
fn replacing_a_shortcut_keeps_the_keys_that_were_not_taken() -> Result {
    use muxy_core::shortcuts::ShortcutSettings;
    let next_tab = ShortcutId::NextTab.definition().keys;
    let replaced = Keymap::default().with_replaced("split_right", &next_tab[0].parse()?, &[])?;
    assert_eq!(
        replaced.keys("next_tab", Some("WorkspaceTabs")),
        vec![next_tab[1]]
    );
    let typing: KeyChord = ShortcutId::TextInputCopy.definition().keys[0].parse()?;
    assert!(
        Keymap::default()
            .with_replaced("command.tests", &typing, &[])
            .is_err()
    );
    Ok(())
}

#[test]
fn a_shortcut_lost_to_another_action_counts_as_changed() -> Result {
    let new_tab: KeyChord = ShortcutId::NewTab.definition().keys[0].parse()?;
    let keymap = Keymap::default().with_replaced("split_right", &new_tab, &[])?;
    assert!(keymap.changed("split_right"));
    assert!(keymap.changed("new_tab"));
    assert!(!keymap.changed("split_down"));
    assert!(!keymap.changed("detach_terminal"));
    Ok(())
}

#[test]
fn replacing_takes_the_keys_from_every_extension_command_that_has_them() -> Result {
    let chord: KeyChord = "ctrl-alt-f24".parse()?;
    let replaced = Keymap::default()
        .with_binding("extension.greeter.hello", Some(chord.clone()))?
        .with_binding("extension.greeter.bye", Some(chord.clone()))?
        .with_replaced("extension.other.run", &chord, &[])?;
    assert_eq!(replaced.binding("extension.other.run"), Some(&chord));
    assert!(replaced.unassigned("extension.greeter.hello"));
    assert!(replaced.unassigned("extension.greeter.bye"));
    Ok(())
}

#[test]
fn a_command_written_to_the_file_cannot_take_a_typing_key() -> Result {
    use muxy_core::shortcuts::ShortcutSettings;
    let start = ShortcutId::TextInputDocumentStart;
    let taken: KeyChord = start.definition().keys[1].parse()?;
    let fixture = Fixture::new()?;
    for id in ["command.tests", "extension.greeter.hello"] {
        let path = fixture.write(
            "settings.toml",
            &format!("[keymap]\n\"{id}\" = \"{taken}\"\n"),
        )?;
        assert!(
            Settings::load(&path)?
                .keymap
                .keys(start.name(), Some("MultilineInput"))
                .contains(&taken.to_string()),
            "{id}"
        );
    }
    Ok(())
}

#[test]
fn resetting_either_of_two_swapped_shortcuts_resets_both() -> Result {
    let tab = ShortcutId::CloseTab.definition().keys[0];
    let pane = ShortcutId::ClosePane.definition().keys[0];
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        &format!("[keymap]\nclose_tab = '{pane}'\nclose_pane = '{tab}'\nnew_tab = 'cmd-alt-n'\n"),
    )?;
    let swapped = Settings::load(&path)?.keymap;
    let mut expected = Keymap::default();
    expected = expected.with_binding("new_tab", Some("cmd-alt-n".parse()?))?;
    for id in ["close_tab", "close_pane"] {
        assert_eq!(swapped.with_binding(id, None)?, expected);
    }
    Ok(())
}

#[test]
fn ghostty_terminal_options_bindings_and_diagnostics_migrate() -> Result {
    use muxy_app_core::settings::{TerminalAction, TerminalColor};
    let fixture = Fixture::new()?;
    fixture.write(
        "ghostty.conf",
        r"# keep this comment
background = #123456
foreground = abcdef
palette = 1=111111,196=234567
cursor-color = cell-foreground
cursor-text = cell-background
cursor-opacity = 0.6
cursor-style = bar
cursor-style-blink = false
selection-background = cell-foreground
selection-foreground = cell-background
selection-clear-on-typing = true
selection-clear-on-copy = true
background-opacity = 0.8
background-opacity-cells = true
bold-is-bright = true
minimum-contrast = 4.5
copy-on-select = clipboard
mouse-reporting = false
mouse-scroll-multiplier = precision:2,discrete:4
scroll-to-bottom = no-keystroke,output
window-padding-x = 4,8
window-padding-y = 6
window-padding-balance = true
window-padding-color = background
keybind = shift+enter=text:\x1b\r
keybind = alt+arrow_left=csi:1;3D
keybind = super+c=ignore
keybind = global:super+a=new_window
window-save-state = always
",
    )?;
    let settings = TerminalSettings::load_native(&fixture.0.join("terminal.toml"))?;
    let options = &settings.options;
    assert_eq!(options.background, Some(0x12_34_56));
    assert_eq!(options.palette[&196], 0x23_45_67);
    assert_eq!(options.cursor_style, Some(muxy_protocol::CursorShape::Bar));
    assert_eq!(options.cursor_blink, Some(false));
    assert_eq!(options.cursor_text, Some(TerminalColor::CellBackground));
    assert_eq!(options.padding_x, [4.0, 8.0]);
    assert!((options.minimum_contrast - 4.5).abs() < f32::EPSILON);
    assert_eq!(options.padding_y, [6.0; 2]);
    assert_eq!(
        (options.scroll_precision, options.scroll_discrete),
        (2.0, 4.0)
    );
    assert!(!options.scroll_on_keystroke && options.scroll_on_output);
    assert_eq!(
        settings.keybindings.bindings[&"shift-enter".parse()?],
        TerminalAction::Text(b"\x1b\r".to_vec())
    );
    assert_eq!(
        settings.keybindings.bindings[&"alt-left".parse()?],
        TerminalAction::Text(b"\x1b[1;3D".to_vec())
    );
    assert_eq!(settings.diagnostics.len(), 2);
    assert!(
        settings
            .diagnostics
            .iter()
            .all(|warning| warning.contains("ghostty.conf:"))
    );
    Ok(())
}

fn server_names(settings: &Settings) -> Vec<&str> {
    settings
        .servers
        .iter()
        .map(|server| server.name.as_str())
        .collect()
}

#[test]
fn servers_load_and_saves_keep_other_settings_and_hand_edits() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[window]\nconfirm_running_process = false\n\n[[servers]]\nid = \"6F9619FF-8B86-D011-B42D-00C04FC964FF\"\nname = \"box\"\nssh = \"dev@box\"\n",
    )?;
    let mut settings = Settings::load(&path)?;
    let first: ServerId = "6f9619ff8b86d011b42d00c04fc964ff".parse()?;
    assert_eq!(
        settings.servers,
        [ServerEntry {
            id: first,
            name: "box".into(),
            ssh: "dev@box".into(),
            ssh_command: None,
            identity_file: None,
            password_login: false,
            group: None,
            paired: None,
        }]
    );
    assert_eq!(
        settings.server(first).map(|server| server.ssh.as_str()),
        Some("dev@box")
    );

    let build = ServerEntry::new("build".into(), "ci@build.example.com".into());
    settings.add_server(build.clone(), &path)?;
    let hand = ServerEntry::new("hand".into(), "hand@host".into());
    let source = fs::read_to_string(&path)?;
    fs::write(
        &path,
        format!(
            "{source}\n[[servers]]\nid = \"{}\"\nname = \"hand\"\nssh = \"hand@host\"\n",
            hand.id
        ),
    )?;
    settings.update_server(
        ServerEntry {
            name: "builder".into(),
            identity_file: Some("~/.ssh/build key".into()),
            password_login: true,
            ..build.clone()
        },
        &path,
    )?;
    assert_eq!(server_names(&settings), ["box", "builder", "hand"]);
    let source = fs::read_to_string(&path)?;
    assert!(source.contains("identity_file = \"~/.ssh/build key\""));
    assert!(source.contains("password_login = true"));
    assert_eq!(
        source.matches("password_login").count(),
        1,
        "false is left out"
    );
    let loaded = Settings::load(&path)?;
    assert_eq!(loaded.servers, settings.servers);
    assert!(!loaded.window.confirm_running_process);
    let backup: Settings = toml::from_str(&muxy_app_core::backup::settings_source(&loaded)?)?;
    assert_eq!(backup.servers, settings.servers);

    settings.remove_servers(&[first], &path)?;
    assert_eq!(server_names(&settings), ["builder", "hand"]);
    settings.remove_servers(&[build.id, hand.id], &path)?;
    assert_eq!(settings.servers, []);
    assert!(!fs::read_to_string(&path)?.contains("servers"));
    assert!(!Settings::load(&path)?.window.confirm_running_process);
    Ok(())
}

#[test]
fn server_groups_are_set_in_one_write_and_keep_hand_edits() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[window]\nconfirm_running_process = false\n",
    )?;
    let mut settings = Settings::load(&path)?;
    let api = ServerEntry::new("api".into(), "deploy@api".into());
    let db = ServerEntry::new("db".into(), "deploy@db".into());
    let devbox = ServerEntry {
        group: Some("personal".into()),
        ..ServerEntry::new("devbox".into(), "me@devbox".into())
    };
    for server in [&api, &db, &devbox] {
        settings.add_server(server.clone(), &path)?;
    }
    let source = fs::read_to_string(&path)?;
    assert_eq!(
        source.matches("group = ").count(),
        1,
        "no group is left out"
    );
    let hand = ServerEntry::new("hand".into(), "hand@host".into());
    fs::write(
        &path,
        format!(
            "{source}\n[[servers]]\nid = \"{}\"\nname = \"hand\"\nssh = \"hand@host\"\ngroup = \"Production\"\n",
            hand.id
        ),
    )?;

    settings.set_servers_group(&[api.id, db.id, ServerId::new()], Some("Production"), &path)?;
    let loaded = Settings::load(&path)?;
    assert_eq!(loaded.servers, settings.servers);
    assert_eq!(server_names(&loaded), ["api", "db", "devbox", "hand"]);
    assert_eq!(loaded.server_groups(), ["Production", "personal"]);
    let backup: Settings = toml::from_str(&muxy_app_core::backup::settings_source(&loaded)?)?;
    assert_eq!(backup.servers, loaded.servers);

    settings.set_servers_group(&[devbox.id, hand.id], None, &path)?;
    assert_eq!(Settings::load(&path)?.server_groups(), ["Production"]);
    let before = fs::read_to_string(&path)?;
    for invalid in ["", " ", "Prod\u{7}", &"g".repeat(257)] {
        assert!(
            settings
                .set_servers_group(&[api.id], Some(invalid), &path)
                .is_err(),
            "{invalid:?}"
        );
        assert_eq!(fs::read_to_string(&path)?, before);
    }
    settings.set_servers_group(&[api.id], Some(" Spaced "), &path)?;
    let spaced = Settings::load(&path)?;
    assert_eq!(
        spaced
            .server(api.id)
            .and_then(|server| server.group.as_deref()),
        Some(" Spaced "),
        "a hand-written group with spaces still loads"
    );
    assert!(!spaced.window.confirm_running_process);
    Ok(())
}

#[test]
fn servers_are_placed_and_regrouped_in_one_write_in_listed_order() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[window]\nconfirm_running_process = false\n",
    )?;
    let mut settings = Settings::load(&path)?;
    let server = |name: &str, group: Option<&str>| ServerEntry {
        group: group.map(str::to_owned),
        ..ServerEntry::new(name.into(), format!("dev@{name}"))
    };
    let (a, b, c, d) = (
        server("a", None),
        server("b", Some("Build")),
        server("c", Some("Build")),
        server("d", Some("Deploy")),
    );
    for entry in [&a, &b, &c, &d] {
        settings.add_server(entry.clone(), &path)?;
    }
    let listed = |settings: &Settings| -> Vec<(String, Option<String>)> {
        settings
            .servers
            .iter()
            .map(|server| (server.name.clone(), server.group.clone()))
            .collect()
    };
    let named = |name: &str, group: Option<&str>| (name.to_owned(), group.map(str::to_owned));

    settings.place_servers(&[d.id], Some("Build"), Some(c.id), &path)?;
    assert_eq!(
        listed(&settings),
        [
            named("a", None),
            named("b", Some("Build")),
            named("d", Some("Build")),
            named("c", Some("Build")),
        ]
    );
    settings.place_servers(&[a.id, b.id], Some("Deploy"), None, &path)?;
    assert_eq!(
        listed(&settings),
        [
            named("d", Some("Build")),
            named("c", Some("Build")),
            named("a", Some("Deploy")),
            named("b", Some("Deploy")),
        ]
    );
    assert_eq!(settings.server_groups(), ["Build", "Deploy"]);
    let loaded = Settings::load(&path)?;
    assert_eq!(loaded.servers, settings.servers);
    assert!(!loaded.window.confirm_running_process);
    Ok(())
}

#[test]
fn custom_commands_round_trip_beside_legacy_ssh_and_reject_ambiguous_logins() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[window]\nconfirm_running_process = false\n",
    )?;
    let mut settings = Settings::load(&path)?;
    settings.add_server(ServerEntry::new("box".into(), "dev@box".into()), &path)?;
    let custom = ServerEntry {
        ssh_command: Some("'/Applications/VM Tool/vm' ssh 'dev box' --".into()),
        ..ServerEntry::new("VM".into(), String::new())
    };
    settings.add_server(custom.clone(), &path)?;
    let loaded = Settings::load(&path)?;
    assert_eq!(loaded.servers, settings.servers);
    assert!(!loaded.window.confirm_running_process);
    let backup: Settings = toml::from_str(&muxy_app_core::backup::settings_source(&loaded)?)?;
    assert_eq!(backup.servers, loaded.servers);
    let source = fs::read_to_string(&path)?;
    assert!(!source.contains("ssh = \"\""));
    for invalid in [
        ServerEntry {
            ssh: "box".into(),
            ..custom.clone()
        },
        ServerEntry {
            identity_file: Some("key".into()),
            ..custom.clone()
        },
        ServerEntry {
            password_login: true,
            ..custom.clone()
        },
        ServerEntry {
            ssh_command: Some("vm 'unterminated".into()),
            ..custom.clone()
        },
        ServerEntry {
            ssh_command: Some(String::new()),
            ..custom.clone()
        },
    ] {
        assert!(settings.update_server(invalid, &path).is_err());
        assert_eq!(fs::read_to_string(&path)?, source);
        assert_eq!(settings.servers, loaded.servers);
    }
    settings.update_server(
        ServerEntry {
            ssh: "another@host".into(),
            ssh_command: None,
            ..custom
        },
        &path,
    )?;
    assert!(
        Settings::load(&path)?
            .servers
            .iter()
            .all(|server| server.ssh_command.is_none())
    );
    Ok(())
}

fn paired(fingerprint: &str) -> PairedServer {
    PairedServer {
        hosts: vec!["192.168.1.5".into(), "studio.local".into()],
        port: 7419,
        fingerprint: fingerprint.into(),
        device: muxy_protocol::DeviceId::from_u128(3),
    }
}

#[test]
fn paired_servers_round_trip_and_name_their_first_address() -> Result {
    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "")?;
    let mut settings = Settings::load(&path)?;
    let studio = ServerEntry::paired("Studio".into(), paired(&"c3".repeat(32)));
    settings.add_server(studio.clone(), &path)?;
    assert_eq!(
        Settings::load(&path)?.servers,
        std::slice::from_ref(&studio)
    );
    assert_eq!(studio.destination(), "192.168.1.5");
    assert_eq!(
        studio.paired.as_ref().and_then(PairedServer::fingerprint),
        Some([0xc3; 32])
    );
    assert!(!fs::read_to_string(&path)?.contains("ssh"));
    Ok(())
}

#[test]
fn paired_servers_need_a_full_endpoint_and_no_ssh() {
    let valid = paired(&"c3".repeat(32));
    for entry in [
        ServerEntry::paired("a".into(), paired("c3")),
        ServerEntry::paired(
            "a".into(),
            PairedServer {
                hosts: Vec::new(),
                ..valid.clone()
            },
        ),
        ServerEntry::paired(
            "a".into(),
            PairedServer {
                port: 80,
                ..valid.clone()
            },
        ),
        ServerEntry::paired(
            "a".into(),
            PairedServer {
                hosts: vec!["bad host".into()],
                ..valid.clone()
            },
        ),
        ServerEntry {
            ssh: "dev@box".into(),
            ..ServerEntry::paired("a".into(), valid.clone())
        },
        ServerEntry {
            password_login: true,
            ..ServerEntry::paired("a".into(), valid.clone())
        },
    ] {
        assert!(entry.validate().is_err(), "{entry:?}");
    }
    assert!(ServerEntry::paired("a".into(), valid).validate().is_ok());
}

#[test]
fn invalid_servers_are_ignored_without_changing_the_file() -> Result {
    let fixture = Fixture::new()?;
    let entry = |id: &str, name: &str, ssh: &str| {
        format!("[[servers]]\nid = \"{id}\"\nname = \"{name}\"\nssh = \"{ssh}\"\n")
    };
    let local = ServerId::local().to_string();
    let other = ServerId::new().to_string();
    for (source, kept) in [
        (entry(&local, "This Mac", "me@localhost"), Vec::new()),
        (
            entry(&other, "a", "a@host") + &entry(&other, "b", "b@host"),
            vec!["a"],
        ),
        (entry(&other, " ", "dev@box"), Vec::new()),
        (entry(&other, "box", " "), Vec::new()),
        (entry(&other, "box", "dev@box\\u0007"), Vec::new()),
        (entry(&other, "box", "dev@box") + "port = 22\n", vec!["box"]),
        (
            entry(&other, "box", "dev@box") + "identity_file = \" \"\n",
            Vec::new(),
        ),
        (entry("box", "box", "dev@box"), Vec::new()),
    ] {
        let path = fixture.write("settings.toml", &source)?;
        let loaded = Settings::load(&path)?;
        let names: Vec<_> = loaded
            .servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();
        assert_eq!(names, kept, "{source}");
        assert_eq!(fs::read_to_string(&path)?, source);

        let mut edited = loaded;
        let added = ServerEntry::new("added".into(), "dev@added".into());
        edited.add_server(added.clone(), &path)?;
        edited.remove_servers(&[added.id], &path)?;
        let saved: toml::Table = toml::from_str(&fs::read_to_string(&path)?)?;
        let original: toml::Table = toml::from_str(&source)?;
        assert_eq!(saved.get("servers"), original.get("servers"), "{source}");
        let names: Vec<_> = Settings::load(&path)?
            .servers
            .iter()
            .map(|server| server.name.clone())
            .collect();
        assert_eq!(names, kept, "{source}");
    }

    let path = fixture.write(
        "settings.toml",
        &(entry(&other, "a", "a@host") + &entry(&other, "b", "b@host")),
    )?;
    let mut settings = Settings::load(&path)?;
    settings.remove_servers(&[settings.servers[0].id], &path)?;
    assert_eq!(settings.servers, []);
    assert_eq!(Settings::load(&path)?.servers, []);

    let path = fixture.write(
        "settings.toml",
        "[window]\nconfirm_running_process = false\n",
    )?;
    let mut settings = Settings::load(&path)?;
    let before = fs::read_to_string(&path)?;
    let this_mac = ServerEntry {
        id: ServerId::local(),
        ..ServerEntry::new("This Mac".into(), "me@localhost".into())
    };
    assert!(settings.add_server(this_mac, &path).is_err());
    let unknown = ServerEntry::new("box".into(), "dev@box".into());
    assert!(settings.update_server(unknown, &path).is_err());
    assert_eq!(fs::read_to_string(&path)?, before);
    assert_eq!(settings.servers, []);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
#[test]
fn linux_defaults_avoid_the_command_key_and_replace_former_worktree_keys() -> Result {
    for key in muxy_core::shortcuts::ALL
        .iter()
        .flat_map(|shortcut| shortcut.keys)
    {
        assert!(!key.contains("cmd"), "{key} needs a Linux key");
    }
    let fixture = Fixture::new()?;
    let path = fixture.write(
        "settings.toml",
        "[keymap]\nnew_worktree = 'cmd-alt-n'\nswitch_worktree = 'ctrl-alt-f24'\n",
    )?;
    let keymap = Settings::load(&path)?.keymap;
    assert_eq!(
        keymap.chord(ShortcutId::NewWorktree),
        Some(&"ctrl-shift-alt-n".parse()?)
    );
    assert_eq!(
        keymap.chord(ShortcutId::SwitchWorktree),
        Some(&"ctrl-alt-f24".parse()?)
    );
    let path = fixture.write("settings.toml", "[keymap]\nswitch_worktree = 'cmd-alt-w'\n")?;
    assert_eq!(
        Settings::load(&path)?
            .keymap
            .chord(ShortcutId::SwitchWorktree),
        Some(&"ctrl-shift-alt-w".parse()?)
    );
    Ok(())
}

#[test]
fn an_extension_that_took_tab_keeps_it_over_the_form_defaults() -> Result {
    let fixture = Fixture::new()?;
    let source = "[keymap]\n\"popover.tab_pressed\" = 'f13'\n\"settings.next_control\" = 'f14'\n\"extension.acme.run\" = 'tab'\n";
    let path = fixture.write("settings.toml", source)?;
    let keymap = Settings::load(&path)?.keymap;
    assert_eq!(keymap.binding("extension.acme.run"), Some(&"tab".parse()?));
    assert_eq!(keymap.chord(ShortcutId::FormNextControl), None);
    assert_eq!(
        keymap.chord(ShortcutId::FormPreviousControl),
        Some(&"shift-tab".parse()?)
    );
    assert_eq!(fs::read_to_string(&path)?, source);
    Ok(())
}

#[test]
fn interface_sizes_keep_the_multipliers_of_muxy_1() -> Result<()> {
    assert_eq!(InterfaceSize::default(), InterfaceSize::Regular);
    for (size, name, multiplier) in [
        (InterfaceSize::Regular, "regular", 1.0),
        (InterfaceSize::Large, "large", 1.12),
        (InterfaceSize::ExtraLarge, "extra_large", 1.24),
        (InterfaceSize::Huge, "huge", 1.40),
    ] {
        assert_eq!(size.multiplier().to_bits(), f32::to_bits(multiplier));
        let fixture = Fixture::new()?;
        let path = fixture.write(
            "settings.toml",
            &format!("[appearance]\ninterface_size = \"{name}\"\n"),
        )?;
        assert_eq!(Appearance::load(&path)?.interface_size, size);
    }
    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "[appearance]\ntips_visible = false\n")?;
    assert_eq!(
        Appearance::load(&path)?.interface_size,
        InterfaceSize::Regular
    );
    Ok(())
}

#[test]
fn the_welcome_tour_is_still_due_for_settings_saved_before_it_existed() -> Result<()> {
    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "[appearance]\ntips_visible = false\n")?;
    assert!(!Appearance::load(&path)?.onboarding_completed);
    Ok(())
}

#[test]
fn finishing_the_welcome_tour_is_saved_beside_other_appearance_settings() -> Result<()> {
    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "[appearance]\ntips_visible = false\n")?;
    let previous = Appearance::load(&path)?;
    let finished = Appearance {
        onboarding_completed: true,
        ..previous.clone()
    };
    finished.save_changes(&previous, &path)?;
    let saved = Appearance::load(&path)?;
    assert!(saved.onboarding_completed);
    assert!(!saved.tips_visible);
    Ok(())
}

#[test]
fn a_panel_layout_round_trips_and_a_broken_frame_keeps_the_pop_out_choice() -> Result<()> {
    let fixture = Fixture::new()?;
    let path = fixture.write("settings.toml", "")?;
    let mut settings = Settings::load(&path)?;
    let layout = muxy_app_core::settings::PanelLayout {
        detached: Some(true),
        frame: Some([10.0, 20.0, 300.0, 200.0]),
    };
    settings.set_panel_layout("notes-ext", "note", layout, &path)?;
    let saved = Settings::load(&path)?;
    assert_eq!(saved.panel_layout("notes-ext", "note"), layout);
    assert_eq!(
        saved.panel_layout("notes-ext", "other"),
        muxy_app_core::settings::PanelLayout::default()
    );
    let broken = fixture.write(
        "broken.toml",
        "[panel_layouts.notes-ext.note]\ndetached = true\nframe = [nan, 1.0, 2.0, 3.0]\n",
    )?;
    let broken = Settings::load(&broken)?;
    assert_eq!(
        broken.panel_layout("notes-ext", "note"),
        muxy_app_core::settings::PanelLayout {
            detached: Some(true),
            frame: None,
        }
    );
    Ok(())
}

#[test]
fn close_tab_and_close_pane_swapped_by_a_one_x_import_return_to_their_defaults() -> Result {
    let fixture = Fixture::new()?;
    let pane = ShortcutId::ClosePane.definition().keys[0];
    let tab = ShortcutId::CloseTab.definition().keys[0];
    let path = fixture.write(
        "settings.toml",
        &format!("[keymap]\nclose_tab = '{pane}'\nclose_pane = '{tab}'\nnew_tab = 'cmd-alt-n'\n"),
    )?;
    assert!(Keymap::reset_swapped_close_shortcuts(&path)?);
    let keymap = Settings::load(&path)?.keymap;
    let defaults = Keymap::default();
    assert_eq!(
        keymap.chord(ShortcutId::ClosePane),
        defaults.chord(ShortcutId::ClosePane)
    );
    assert_eq!(
        keymap.chord(ShortcutId::CloseTab),
        defaults.chord(ShortcutId::CloseTab)
    );
    assert_eq!(
        keymap.binding("new_tab").map(KeyChord::as_str),
        Some("cmd-alt-n")
    );
    assert!(!Keymap::reset_swapped_close_shortcuts(&path)?);
    Ok(())
}

#[test]
fn chosen_close_shortcuts_and_missing_files_are_left_alone() -> Result {
    let fixture = Fixture::new()?;
    let source = "[keymap]\nclose_tab = 'cmd-alt-w'\n";
    let path = fixture.write("settings.toml", source)?;
    assert!(!Keymap::reset_swapped_close_shortcuts(&path)?);
    assert_eq!(fs::read_to_string(&path)?, source);
    let missing = fixture.0.join("missing.toml");
    assert!(!Keymap::reset_swapped_close_shortcuts(&missing)?);
    assert!(!missing.exists());
    Ok(())
}

#[test]
fn a_key_bound_before_floating_terminals_existed_keeps_its_command() -> Result {
    let key: KeyChord = ShortcutId::ToggleFloatingTerminals.definition().keys[0].parse()?;
    let keymap = Keymap::default().with_binding("new_tab", Some(key.clone()))?;
    assert_eq!(keymap.chord(ShortcutId::NewTab), Some(&key));
    assert_eq!(keymap.chord(ShortcutId::ToggleFloatingTerminals), None);
    Ok(())
}

#[test]
fn the_platform_key_reads_the_same_however_gpui_writes_it() -> Result {
    let cmd = "cmd-backspace".parse::<KeyChord>()?;
    for written in ["super-backspace", "win-backspace", "Win-Backspace"] {
        assert_eq!(written.parse::<KeyChord>()?, cmd, "{written}");
    }
    Ok(())
}
