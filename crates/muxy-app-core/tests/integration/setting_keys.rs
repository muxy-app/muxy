use muxy_app_core::settings::keys::{Profile, display, parse_key, render_key};
use muxy_app_core::settings::{NewPaneDirectory, Settings, TerminalSettings};

fn profile() -> std::io::Result<(tempfile::TempDir, Profile)> {
    let directory = tempfile::tempdir()?;
    let profile = Profile::new(directory.path());
    Ok((directory, profile))
}

#[test]
fn keys_split_at_dots_outside_quotes_and_render_back() {
    let segments = parse_key(r#"keymap."command.build""#).expect("key");
    assert_eq!(segments, ["keymap", "command.build"]);
    assert_eq!(render_key(&segments), r#"keymap."command.build""#);
    let odd = vec!["ai".to_owned(), r#"say "hi" \ now"#.to_owned()];
    assert_eq!(parse_key(&render_key(&odd)).expect("round trip"), odd);
    for invalid in ["", "appearance.", ".theme", "a..b", r#"keymap."open"#] {
        assert!(parse_key(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn every_setting_is_listed_with_its_default_including_the_terminals() {
    let (_directory, profile) = profile().expect("profile");
    let entries = profile.list().expect("list");
    let value = |key: &str| {
        entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(
        value("panes.new_pane_directory"),
        Some(toml::Value::String("project".into()))
    );
    assert_eq!(
        value("terminal.font_size"),
        Some(toml::Value::Float(f64::from(
            TerminalSettings::default().font_size
        )))
    );
    assert!(value("appearance.dark_theme").is_some());
    assert!(entries.iter().all(|(key, _)| parse_key(key).is_ok()));
}

#[test]
fn set_reads_toml_or_text_and_saves_only_what_the_app_can_start_with() {
    let (directory, profile) = profile().expect("profile");
    profile
        .set("panes.new_pane_directory", "current")
        .expect("set");
    let saved = Settings::load(&directory.path().join("settings.toml")).expect("load");
    assert_eq!(saved.panes.new_pane_directory, NewPaneDirectory::Current);

    profile
        .set("appearance.dark_theme", "Builtin Dark")
        .expect("text without quotes");
    assert_eq!(
        display(&profile.get("appearance.dark_theme").expect("get")),
        "Builtin Dark"
    );
    profile
        .set("terminal.font_size", "16")
        .expect("whole number");
    let terminal =
        TerminalSettings::load_native(&directory.path().join("terminal.toml")).expect("load");
    assert!((terminal.font_size - 16.0).abs() < f32::EPSILON);

    let before = std::fs::read_to_string(directory.path().join("settings.toml")).expect("file");
    for (key, value) in [
        ("panes.new_pane_directory", "sideways"),
        ("appearance.not_a_setting", "1"),
        ("not_a_section.key", "1"),
        ("window.default_size", "[10, 10]"),
        ("servers", "[]"),
    ] {
        assert!(profile.set(key, value).is_err(), "{key} = {value}");
    }
    let after = std::fs::read_to_string(directory.path().join("settings.toml")).expect("file");
    assert_eq!(before, after);
    assert!(profile.set("terminal.font_size", "1000").is_err());
    assert!(profile.set("terminal.no_such_option", "1").is_err());
}

#[test]
fn unset_returns_a_setting_to_its_default() {
    let (directory, profile) = profile().expect("profile");
    profile
        .set("panes.new_pane_directory", "current")
        .expect("set");
    profile.set("terminal.font_size", "20").expect("set");
    profile.unset("panes.new_pane_directory").expect("unset");
    profile.unset("terminal.font_size").expect("unset");
    let saved = Settings::load(&directory.path().join("settings.toml")).expect("load");
    assert_eq!(saved.panes.new_pane_directory, NewPaneDirectory::Project);
    let terminal =
        TerminalSettings::load_native(&directory.path().join("terminal.toml")).expect("load");
    assert!((terminal.font_size - TerminalSettings::default().font_size).abs() < f32::EPSILON);
    let before = std::fs::read_to_string(directory.path().join("settings.toml")).expect("file");
    assert!(profile.unset("not_a_section.key").is_err());
    assert!(profile.unset("terminal.not_an_option").is_err());
    let after = std::fs::read_to_string(directory.path().join("settings.toml")).expect("file");
    assert_eq!(before, after, "a refused unset leaves the file alone");
}

#[test]
fn optional_and_empty_settings_can_be_set_and_cleared() {
    let (_directory, profile) = profile().expect("profile");
    assert!(profile.get("projects.search_root").is_err());
    profile
        .set("projects.search_root", "/tmp")
        .expect("an optional setting");
    assert_eq!(
        display(&profile.get("projects.search_root").expect("get")),
        "/tmp"
    );
    profile
        .set("projects.search_skip", r#"["node_modules"]"#)
        .expect("a list");
    profile
        .set("projects.search_skip", "[]")
        .expect("an empty list");
    profile.unset("projects.search_root").expect("unset");
    assert!(profile.get("projects.search_root").is_err());
}

#[test]
fn tables_read_whole_and_print_as_toml() {
    let (_directory, profile) = profile().expect("profile");
    let panes = profile.get("panes").expect("table");
    assert_eq!(
        display(&panes),
        "insert_path_recents = true\nnew_pane_directory = \"project\""
    );
    assert!(profile.get("panes.missing").is_err());
}

#[test]
fn insert_path_recents_default_on_and_turn_off_by_key() {
    let (directory, profile) = profile().expect("profile");
    assert!(Settings::default().panes.insert_path_recents);
    profile
        .set("panes.insert_path_recents", "false")
        .expect("set");
    let saved = Settings::load(&directory.path().join("settings.toml")).expect("load");
    assert!(!saved.panes.insert_path_recents);
    assert_eq!(saved.panes.new_pane_directory, NewPaneDirectory::Project);
    profile.unset("panes.insert_path_recents").expect("unset");
    let saved = Settings::load(&directory.path().join("settings.toml")).expect("load");
    assert!(saved.panes.insert_path_recents);
}

#[test]
fn set_refuses_a_value_the_app_would_only_partly_use() {
    let (directory, profile) = profile().expect("profile");
    profile
        .set("projects.search_skip", r#"["kept"]"#)
        .expect("set");
    let path = directory.path().join("settings.toml");
    let before = std::fs::read_to_string(&path).expect("settings");
    for (key, value) in [
        ("projects.search_skip", r#"["a", 1]"#),
        ("window.default_size", "[800, 600, 5]"),
        ("window", "{ default_size = [900, 700], typo_key = true }"),
        ("browser.enabled", "[]"),
        ("projects", "{ typo_key = [] }"),
        ("typo_key", "{}"),
        (
            "terminal.options",
            "{ bold_is_bright = true, typo_key = true }",
        ),
    ] {
        assert!(profile.set(key, value).is_err(), "{key} = {value}");
        assert_eq!(
            std::fs::read_to_string(&path).expect("settings"),
            before,
            "{key}"
        );
    }
    profile
        .set("window", "{ default_size = [900, 700] }")
        .expect("a fully used table");
    let saved = Settings::load(&path).expect("load");
    assert_eq!(
        saved.window.default_size.map(f32::to_bits),
        [900.0_f32.to_bits(), 700.0_f32.to_bits()]
    );
    assert_eq!(saved.projects.search_skip, ["kept"]);
    profile
        .set("projects", "{ search_skip = [] }")
        .expect("an emptied list");
    assert_eq!(
        Settings::load(&path).expect("load").projects.search_skip,
        Vec::<String>::new()
    );
}

#[test]
fn shortcut_keys_read_and_write_the_active_profile() {
    let (directory, profile) = profile().expect("profile");
    let path = directory.path().join("settings.toml");
    profile
        .set("keymap_profiles.active", "tmux")
        .expect("switch to a built-in profile");
    let before = std::fs::read_to_string(&path).expect("file");
    assert!(profile.set("keymap.new_tab", "cmd-alt-n").is_err());
    assert!(profile.unset("keymap.new_tab").is_err());
    assert_eq!(std::fs::read_to_string(&path).expect("file"), before);

    profile
        .set("keymap_profiles.active", "muxy")
        .expect("back to Muxy without custom profiles");
    assert_eq!(
        display(&profile.get("keymap_profiles.active").expect("get")),
        "muxy"
    );
    let muxy_new_tab = display(&profile.get("keymap.new_tab").expect("get"));

    let mut settings = Settings::load(&path).expect("load");
    settings
        .duplicate_profile("tmux", "Mine", &path)
        .expect("duplicate");
    profile
        .set("keymap_profiles.active", "Mine")
        .expect("switch");
    let saved = profile.set("keymap.new_tab", "cmd-alt-n").expect("set");
    assert_eq!(display(&saved), "cmd-alt-n");
    let loaded = Settings::load(&path).expect("load");
    assert_eq!(
        loaded.keymap.binding("new_tab").map(ToString::to_string),
        Some("cmd-alt-n".into())
    );
    assert_eq!(
        loaded
            .muxy_keymap()
            .binding("new_tab")
            .map(ToString::to_string),
        Some(muxy_new_tab.clone())
    );

    let before = std::fs::read_to_string(&path).expect("file");
    assert!(profile.set("keymap.close_tab", "cmd-alt-n").is_err());
    assert!(profile.set("keymap.not_an_action", "cmd-alt-m").is_err());
    assert!(profile.set("keymap_profiles.active", "Typo").is_err());
    assert_eq!(std::fs::read_to_string(&path).expect("file"), before);

    profile.unset("keymap.new_tab").expect("unset");
    let loaded = Settings::load(&path).expect("load");
    assert_eq!(loaded.active_profile(), "Mine");
    assert_eq!(
        loaded.keymap.binding("new_tab").map(ToString::to_string),
        Some(muxy_new_tab)
    );
}
