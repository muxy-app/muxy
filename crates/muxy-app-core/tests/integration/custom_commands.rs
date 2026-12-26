#![allow(clippy::unwrap_used)]

use muxy_app_core::settings::{CustomCommand, RunIn, Settings};

fn command() -> CustomCommand {
    CustomCommand::new("Tests".into(), "cargo test && echo 'done'".into())
}

#[test]
fn custom_commands_reject_invalid_definitions_without_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.toml");
    std::fs::write(&path, "[clipboard]\ncopy_on_select = true\n").unwrap();
    let before = std::fs::read(&path).unwrap();
    for text in [
        "",
        "   ",
        "echo a\necho b",
        "echo a\recho b",
        "echo\0",
        "echo\x1b[A",
    ] {
        let mut settings = Settings::default();
        let mut command = command();
        command.command = text.into();
        settings.commands.push(command);
        assert!(settings.save_commands(&path).is_err(), "{text:?}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    let mut command = command();
    command.name = " ".into();
    assert!(command.validate().is_err());
    command.name = "Tests".into();
    command.id = "bad.id".into();
    assert!(command.validate().is_err());
    command.id = "tests".into();
    command.command = "x".repeat(64 * 1024);
    assert!(command.validate().is_err());
    let command = self::command();
    let settings = Settings {
        commands: vec![command.clone(), command],
        ..Settings::default()
    };
    assert!(settings.validate().is_err());
}

#[test]
fn commands_from_other_versions_are_kept_and_run_in_a_new_tab() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.toml");
    std::fs::write(
        &path,
        r#"
[[commands]]
id = "older"
name = "Older"
command = "cargo test"

[[commands]]
id = "newer"
name = "Newer"
command = "cargo test"
run_in = "somewhere_else"

[[commands]]
id = "typed"
name = "Typed"
command = "/voice call"
run_in = "current_terminal"
press_enter = false
"#,
    )
    .unwrap();
    let settings = Settings::load(&path).unwrap();
    let targets: Vec<_> = settings
        .commands
        .iter()
        .map(|command| (command.id.as_str(), command.run_in, command.press_enter))
        .collect();
    assert_eq!(
        targets,
        [
            ("older", RunIn::NewTab, true),
            ("newer", RunIn::NewTab, true),
            ("typed", RunIn::CurrentTerminal, false),
        ]
    );
    settings.save_commands(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap().commands, settings.commands);
}
