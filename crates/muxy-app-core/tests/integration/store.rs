use std::collections::BTreeSet;
use std::error::Error;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;

use muxy_app_core::{AppError, AppState, PaneId, ProjectId, ServerId, TabId, WindowBounds, store};
use muxy_protocol::SessionId;
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn Error>>;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let directory = std::env::temp_dir().join(format!("muxy-app-core-{}", ProjectId::new()));
        fs::create_dir(&directory)?;
        Ok(Self(directory))
    }

    fn path(&self) -> PathBuf {
        self.0.join("state.json")
    }

    fn temporary(&self) -> PathBuf {
        self.0.join("state.json.tmp")
    }

    fn write(&self, value: &Value) -> TestResult {
        fs::write(self.path(), serde_json::to_vec(value)?)?;
        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn populated() -> Result<AppState, Box<dyn Error>> {
    let (mut state, project) = crate::state_with_project()?;
    let first = state.open_terminal_tab(project)?;
    state.open_terminal_tab(project)?;
    state.select_tab(project, first)?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    state.set_pane_title(pane, "日本語 — editor")?;
    state.set_pane_session(pane, SessionId::new(u64::MAX))?;
    state.set_window_bounds(Some(WindowBounds {
        x: -1400.0,
        y: 40.0,
        width: 1200.0,
        height: 900.0,
    }))?;
    Ok(state)
}

#[test]
fn removed_tab_groups_load_as_ordinary_tabs_without_losing_panes() -> TestResult {
    let fixture = Fixture::new()?;
    let mut state = populated()?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    state.split_pane(pane, muxy_app_core::Direction::Down)?;
    let project = state.projects()[0].id;
    let first = state.projects()[0].tabs[0].id;
    let second = state.projects()[0].tabs[1].id;
    state.select_tab(project, second)?;
    let mut value = serde_json::to_value(&state)?;
    value["window"]["tab_layouts"] = json!({
        project.to_string(): {
            "Split": {
                "axis": "Horizontal",
                "ratio": 0.6,
                "first": {"Group": {"id": TabId::new(), "tabs": [first], "active": first}},
                "second": {"Group": {"id": TabId::new(), "tabs": [second], "active": second}}
            }
        }
    });
    fixture.write(&value)?;
    let restored = store::load(fixture.path())?;
    assert_eq!(restored, state);
    store::save(fixture.path(), &restored)?;
    let saved: Value = serde_json::from_slice(&fs::read(fixture.path())?)?;
    assert!(saved["window"].get("tab_layouts").is_none());
    assert_eq!(store::load(fixture.path())?, state);
    Ok(())
}

#[test]
fn save_replaces_file_atomically_and_reuses_abandoned_temporary_file() -> TestResult {
    let fixture = Fixture::new()?;
    let mut state = populated()?;
    store::save(fixture.path(), &state)?;
    let old_bytes = fs::read_to_string(fixture.path())?;
    let mut old_file = File::open(fixture.path())?;
    let project = state.projects()[0].id;
    state.open_terminal_tab(project)?;
    fs::write(fixture.temporary(), "interrupted write")?;
    store::save(fixture.path(), &state)?;
    let mut still_old = String::new();
    old_file.read_to_string(&mut still_old)?;
    assert_eq!(still_old, old_bytes);
    assert_ne!(fs::read_to_string(fixture.path())?, old_bytes);
    assert_eq!(store::load(fixture.path())?, state);
    assert!(!fixture.temporary().exists());
    Ok(())
}

#[test]
fn save_leaves_an_unchanged_file_alone_and_rewrites_one_changed_elsewhere() -> TestResult {
    let fixture = Fixture::new()?;
    let state = populated()?;
    store::save(fixture.path(), &state)?;
    let written = muxy_core::files::FileId::of_path(&fixture.path())?;
    store::save(fixture.path(), &state)?;
    assert_eq!(muxy_core::files::FileId::of_path(&fixture.path())?, written);

    fs::write(fixture.path(), "{}")?;
    store::save(fixture.path(), &state)?;
    assert_eq!(store::load(fixture.path())?, state);
    Ok(())
}

#[test]
fn corrupt_json_is_an_error_naming_the_path_and_is_not_overwritten() -> TestResult {
    let fixture = Fixture::new()?;
    fs::write(fixture.path(), b"{ broken json")?;
    let error = store::load(fixture.path())
        .err()
        .ok_or("corruption accepted")?;
    assert!(matches!(error, AppError::Json { .. }));
    assert!(
        error
            .to_string()
            .contains(&fixture.path().display().to_string())
    );
    assert!(error.source().is_some());
    assert_eq!(fs::read(fixture.path())?, b"{ broken json");
    Ok(())
}

#[test]
fn malformed_domain_state_is_rejected_with_the_path() -> TestResult {
    let fixture = Fixture::new()?;
    let valid = serde_json::to_value(populated()?)?;
    let mut invalid_states = Vec::new();
    for version in [0, 4] {
        let mut value = valid.clone();
        value["version"] = json!(version);
        invalid_states.push(value);
    }
    for panes in [
        json!([]),
        json!(vec![valid["projects"][0]["tabs"][0]["panes"][0].clone(); 2]),
    ] {
        let mut value = valid.clone();
        value["projects"][0]["tabs"][0]["panes"] = panes;
        invalid_states.push(value);
    }
    for (pointer, replacement) in [
        ("/window/active_pane", json!(PaneId::new())),
        (
            "/projects/0/tabs/0/id",
            valid["projects"][0]["tabs"][1]["id"].clone(),
        ),
        (
            "/projects/0/tabs/0/panes/0/content",
            json!({"type": "unknown"}),
        ),
        ("/projects/0/tabs/0/panes/0/content/session", json!(0)),
        ("/projects/0/id", json!("invalid")),
        ("/projects/0/color", json!("blue")),
        ("/window/bounds/width", json!(-1)),
    ] {
        let mut value = valid.clone();
        *value.pointer_mut(pointer).ok_or("missing fixture field")? = replacement;
        invalid_states.push(value);
    }
    let mut duplicate_pane = valid.clone();
    let pane = duplicate_pane["projects"][0]["tabs"][0]["panes"][0]["id"].clone();
    duplicate_pane["projects"][0]["tabs"][1]["active_pane"] = pane.clone();
    duplicate_pane["projects"][0]["tabs"][1]["panes"][0]["id"] = pane;
    invalid_states.push(duplicate_pane);
    for value in invalid_states {
        fixture.write(&value)?;
        let error = store::load(fixture.path())
            .err()
            .ok_or_else(|| format!("invalid state accepted: {value}"))?;
        assert!(
            error
                .to_string()
                .contains(&fixture.path().display().to_string())
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(fixture.path())?)?,
            value
        );
    }
    Ok(())
}

#[test]
fn overlapping_save_preserves_the_active_writer_and_previous_state() -> TestResult {
    let fixture = Fixture::new()?;
    let mut state = populated()?;
    store::save(fixture.path(), &state)?;
    let old_bytes = fs::read(fixture.path())?;
    let mut active_writer = File::create(fixture.temporary())?;
    active_writer.lock()?;
    active_writer.write_all(b"active write")?;
    state.open_terminal_tab(state.projects()[0].id)?;
    let error = store::save(fixture.path(), &state)
        .err()
        .ok_or("overlapping save was accepted")?;
    assert!(
        matches!(error, AppError::Io { source, .. } if source.kind() == std::io::ErrorKind::WouldBlock)
    );
    drop(active_writer);
    assert_eq!(fs::read(fixture.temporary())?, b"active write");
    assert_eq!(fs::read(fixture.path())?, old_bytes);
    store::save(fixture.path(), &state)?;
    assert_eq!(store::load(fixture.path())?, state);
    Ok(())
}

#[test]
fn older_files_keep_everything_and_move_server_state_to_the_local_entry() -> TestResult {
    let fixture = Fixture::new()?;
    for version in [1, 2] {
        let mut legacy: Value =
            serde_json::from_str(include_str!("../fixtures/desktop-state-v2.json"))?;
        legacy["version"] = json!(version);
        fixture.write(&legacy)?;
        let state = store::load(fixture.path())?;
        assert_eq!(state.version(), 3);
        store::save(fixture.path(), &state)?;
        let saved: Value = serde_json::from_slice(&fs::read(fixture.path())?)?;

        let keys: BTreeSet<_> = saved
            .as_object()
            .ok_or("state object")?
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "projects",
                "quick_terminal",
                "servers",
                "starting_directories",
                "startup_commands",
                "version",
                "window",
                "workspaces",
            ])
        );
        assert_eq!(saved["version"], 3);
        let servers = saved["servers"].as_object().ok_or("servers")?;
        assert_eq!(servers.len(), 1);
        let local = &servers[&ServerId::local().to_string()];
        for (old, new) in [
            ("catalog_server", "identity"),
            ("catalog_revision", "catalog_revision"),
            ("project_intents", "project_intents"),
            ("pending_cancellations", "pending_cancellations"),
            ("pending_discards", "pending_discards"),
            ("close_operations", "close_operations"),
        ] {
            assert!(!legacy[old].is_null() && legacy[old] != json!([]) && legacy[old] != json!({}));
            assert_eq!(local[new], legacy[old], "{old}");
        }
        let mut expected = legacy.clone();
        for project in expected["projects"].as_array_mut().ok_or("projects")? {
            if project["home"] == false {
                project.as_object_mut().ok_or("project")?.remove("home");
            }
            #[cfg(windows)]
            if let Some(bytes) = project["directory"].as_array() {
                let bytes: Vec<u8> = bytes
                    .iter()
                    .map(|byte| byte.as_u64().and_then(|byte| u8::try_from(byte).ok()))
                    .collect::<Option<_>>()
                    .ok_or("directory bytes")?;
                project["directory"] = json!(String::from_utf8(bytes)?);
            }
        }
        for key in [
            "projects",
            "quick_terminal",
            "starting_directories",
            "startup_commands",
            "window",
            "workspaces",
        ] {
            assert_eq!(saved[key], expected[key], "{key}");
        }

        let reloaded = store::load(fixture.path())?;
        assert_eq!(reloaded, state);
        store::save(fixture.path(), &reloaded)?;
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(fixture.path())?)?,
            saved
        );
    }
    Ok(())
}

#[test]
fn recent_paths_are_kept_per_server_most_recent_first_and_survive_a_restart() -> TestResult {
    let fixture = Fixture::new()?;
    let mut state = AppState::bootstrap()?;
    let local = ServerId::local();
    assert_eq!(state.recent_paths(local), Vec::<String>::new());
    assert!(state.remember_path(local, "/tmp/a"));
    assert!(state.remember_path(local, "/tmp/b"));
    assert!(!state.remember_path(local, "/tmp/b"), "already the latest");
    assert!(state.remember_path(local, "/tmp/a"));
    assert_eq!(state.recent_paths(local), ["/tmp/a", "/tmp/b"]);

    for index in 0..150 {
        state.remember_path(local, &format!("/tmp/{index}"));
    }
    assert_eq!(state.recent_paths(local).len(), 100);
    assert_eq!(state.recent_paths(local)[0], "/tmp/149");
    assert!(!state.recent_paths(local).contains(&"/tmp/a".to_owned()));

    store::save(fixture.path(), &state)?;
    assert_eq!(store::load(fixture.path())?.recent_paths(local).len(), 100);
    Ok(())
}
