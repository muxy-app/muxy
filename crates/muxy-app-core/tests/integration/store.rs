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
            if project["directory"].is_array() {
                let bytes: Vec<u8> = serde_json::from_value(project["directory"].take())?;
                project["directory"] = json!(String::from_utf8(bytes)?);
            }
            if project["logo"].is_array() {
                let logo: Vec<u8> = serde_json::from_value(project["logo"].take())?;
                let file = logo_files(&fixture)?.remove(0);
                assert_eq!(fs::read(&file)?, logo);
                project["logo_hash"] = json!(file.file_stem().and_then(std::ffi::OsStr::to_str));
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

fn logo(seed: u8) -> std::sync::Arc<[u8]> {
    let mut bytes =
        include_bytes!("../../../muxy-protocol/tests/fixtures/project-logo.png").to_vec();
    bytes.push(seed);
    bytes.into()
}

fn page(
    server: u128,
    projects: Vec<muxy_protocol::ProjectDescriptor>,
) -> muxy_protocol::CatalogPage {
    muxy_protocol::CatalogPage {
        server: muxy_protocol::ServerIdentity::from_u128(server),
        home_directory: std::env::temp_dir().into(),
        revision: 1,
        projects,
        next: None,
    }
}

fn accept_intents(state: &mut AppState) -> TestResult {
    while let Some(intent) = state.project_intents(ServerId::local()).first() {
        let operation = intent.operation;
        state.complete_project_intent(ServerId::local(), operation, true)?;
    }
    Ok(())
}

fn with_logo(seed: u8) -> Result<(AppState, ProjectId), Box<dyn Error>> {
    let (mut state, project) = crate::state_with_project()?;
    state.set_project_logo(project, Some(logo(seed)))?;
    accept_intents(&mut state)?;
    Ok((state, project))
}

fn logo_files(fixture: &Fixture) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut files = fs::read_dir(fixture.0.join("project-logos"))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.sort();
    Ok(files)
}

fn without_logos(value: &Value) -> Value {
    let mut value = value.clone();
    for list in ["/projects", "/removed_projects", "/set_aside/projects"] {
        for project in value
            .pointer_mut(list)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            project["logo"] = Value::Null;
            if let Some(project) = project.as_object_mut() {
                project.remove("logo_hash");
            }
        }
    }
    value
}

#[test]
fn inline_logos_of_every_project_move_to_files_on_the_next_save() -> TestResult {
    let fixture = Fixture::new()?;
    let (mut state, project) = with_logo(1)?;
    let local = state.project(project).ok_or("project")?.descriptor();
    state.apply_local_catalog(&page(1, vec![local.clone()]), false)?;
    let removed_folder = tempfile::tempdir()?;
    let fresh = ProjectId::new();
    let replacement = muxy_protocol::ProjectDescriptor {
        id: fresh,
        logo: Some(logo(2)),
        directory: removed_folder.path().into(),
        ..local
    };
    state.apply_local_catalog(&page(2, vec![replacement]), true)?;
    state.remove_project(fresh)?;
    accept_intents(&mut state)?;
    let inline = serde_json::to_value(&state)?;
    for logo in ["/set_aside/projects/0/logo", "/removed_projects/0/logo"] {
        assert!(inline.pointer(logo).is_some_and(Value::is_array), "{logo}");
    }
    fixture.write(&inline)?;

    let migrated = store::load(fixture.path())?;
    assert_eq!(migrated, state);
    store::save(fixture.path(), &migrated)?;
    assert_eq!(logo_files(&fixture)?.len(), 2);
    let saved: Value = serde_json::from_slice(&fs::read(fixture.path())?)?;
    assert_eq!(store::load(fixture.path())?, state);

    let older: AppState = serde_json::from_value(without_logos(&saved))?;
    assert_eq!(
        serde_json::to_value(&older)?,
        without_logos(&inline),
        "an older version keeps everything but the pictures"
    );
    Ok(())
}

#[test]
fn a_missing_or_damaged_logo_file_heals_from_an_unchanged_catalog() -> TestResult {
    for damage in [None, Some(b"damaged".as_slice())] {
        let fixture = Fixture::new()?;
        let (mut state, project) = with_logo(3)?;
        let catalog = page(
            1,
            vec![state.project(project).ok_or("project")?.descriptor()],
        );
        state.apply_catalog(ServerId::local(), &catalog)?;
        store::save(fixture.path(), &state)?;
        let file = logo_files(&fixture)?.remove(0);
        match damage {
            Some(bytes) => fs::write(&file, bytes)?,
            None => fs::remove_file(&file)?,
        }

        let mut loaded = store::load(fixture.path())?;
        assert_eq!(loaded.project(project).ok_or("lost project")?.logo, None);
        assert_eq!(loaded.project_intents(ServerId::local()), []);
        store::save(fixture.path(), &loaded)?;
        loaded = store::load(fixture.path())?;
        let restored = loaded.configuration_backup().restore_configuration(&state);
        assert_eq!(
            restored
                .map_err(|error| error.to_string())?
                .project_intents(ServerId::local()),
            [],
            "a missing picture is not a cleared one"
        );

        loaded.apply_catalog(ServerId::local(), &catalog)?;
        store::save(fixture.path(), &loaded)?;
        assert_eq!(store::load(fixture.path())?, state);
        assert_eq!(fs::read(file)?, logo(3).as_ref());
    }
    Ok(())
}

#[test]
fn a_logo_file_outlives_every_saved_state_that_uses_it() -> TestResult {
    let fixture = Fixture::new()?;
    let (mut state, project) = with_logo(4)?;
    store::save(fixture.path(), &state)?;
    let old = logo_files(&fixture)?;
    let written = muxy_core::files::FileId::of_path(&old[0])?;
    let saved = state.clone();

    state.set_project_logo(project, Some(logo(5)))?;
    accept_intents(&mut state)?;
    fs::create_dir(fixture.temporary())?;
    assert!(store::save(fixture.path(), &state).is_err());
    assert_eq!(store::load(fixture.path())?, saved);
    assert_eq!(
        logo_files(&fixture)?.len(),
        2,
        "the new logo is stored before a state names it"
    );
    assert_eq!(muxy_core::files::FileId::of_path(&old[0])?, written);

    fs::remove_dir(fixture.temporary())?;
    store::save(fixture.path(), &state)?;
    assert_eq!(store::load(fixture.path())?, state);
    let current = logo_files(&fixture)?;
    assert_eq!(current.len(), 1);
    assert_ne!(current, old);
    let written = muxy_core::files::FileId::of_path(&current[0])?;
    state.open_terminal_tab(project)?;
    store::save(fixture.path(), &state)?;
    assert_eq!(muxy_core::files::FileId::of_path(&current[0])?, written);
    Ok(())
}

#[test]
fn an_older_state_never_replaces_a_newer_one() -> TestResult {
    let fixture = Fixture::new()?;
    let older = populated()?;
    let mut newer = older.clone();
    newer.open_terminal_tab(newer.projects()[0].id)?;
    let writer = store::Writer::default();
    assert!(writer.write(&fixture.path(), 2, &newer)?);
    assert!(!writer.write(&fixture.path(), 1, &older)?);
    assert_eq!(store::load(fixture.path())?, newer);
    Ok(())
}
