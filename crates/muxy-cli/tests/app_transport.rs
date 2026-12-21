use std::error::Error;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

fn command(directory: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_muxy"));
    command
        .args(arguments)
        .env("MUXY_DIR", directory)
        .env("MUXY_CLI_TIMEOUT", "5")
        .env("SSH_CONNECTION", "test")
        .env("NO_COLOR", "1");
    command
}

#[test]
fn timeout_validation_precedes_connecting_and_missing_apps_keep_command_policy()
-> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    for timeout in ["0", "-1", "1.5", "invalid"] {
        let output = command(directory.path(), &["browser", "list"])
            .env("MUXY_CLI_TIMEOUT", timeout)
            .output()?;
        assert!(!output.status.success());
        assert_eq!(output.stdout, b"");
        assert_eq!(
            String::from_utf8(output.stderr)?,
            "muxy: MUXY_CLI_TIMEOUT must be a whole number of seconds\n"
        );
    }
    for arguments in [vec!["browser", "list"], vec!["extension", "list"]] {
        let output = command(directory.path(), &arguments).output()?;
        assert!(!output.status.success());
        assert_eq!(output.stdout, b"");
        assert_eq!(
            String::from_utf8(output.stderr)?,
            "muxy: the Muxy desktop app is not running\n"
        );
    }
    let output = command(directory.path(), &["config", "reload", "--json"]).output()?;
    assert!(output.status.success());
    assert_eq!(output.stderr, b"");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout)?,
        json!({"applied": false})
    );
    assert!(!directory.path().join("app.sock").exists());
    assert!(!directory.path().join("server.sock").exists());
    Ok(())
}
