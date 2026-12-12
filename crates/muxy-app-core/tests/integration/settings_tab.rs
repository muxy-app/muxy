use muxy_app_core::{AppState, Direction, PaneContent, ServerId, store};
use muxy_protocol::SessionId;

type TestResult = Result<(), Box<dyn std::error::Error + Send + Sync>>;

#[test]
fn settings_reuses_one_tab_across_projects_and_restores_it() -> TestResult {
    let mut state = AppState::bootstrap()?;
    let tab = state.show_settings_tab(None, "Settings")?;
    let home = state.current_project().ok_or("home")?.id;
    let pane = state.window().active_pane.ok_or("settings pane")?;
    assert!(state.is_settings_pane(pane));
    let directory = tempfile::tempdir()?;
    let project = state.add_project(ServerId::local(), directory.path().to_path_buf())?;
    state.open_terminal_tab(project)?;
    assert_eq!(state.show_settings_tab(Some(project), "Preferences")?, tab);
    assert_eq!(
        state.current_project().map(|project| project.id),
        Some(home)
    );
    assert_eq!(state.window().active_pane, Some(pane));
    assert_eq!(
        state.project(home).ok_or("home")?.tabs[0].panes[0].title,
        "Preferences"
    );
    let path = directory.path().join("state.json");
    store::save(&path, &state)?;
    let mut loaded = store::load(&path)?;
    assert_eq!(loaded, state);
    assert_eq!(loaded.settings_tab(), Some((home, tab)));
    loaded.close_tab(home, tab)?;
    assert!(loaded.pending_discards(ServerId::local()).is_empty());
    assert!(loaded.settings_tab().is_none());
    assert_ne!(loaded.show_settings_tab(Some(home), "Settings")?, tab);
    Ok(())
}

#[test]
fn settings_from_a_remote_project_opens_in_local_home() -> TestResult {
    let mut state = AppState::bootstrap()?;
    let remote = ServerId::new();
    let project = muxy_app_core::ProjectId::new();
    state.apply_catalog(
        remote,
        &muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::from_u128(2),
            revision: 1,
            home_directory: muxy_protocol::ServerPath::from("/home/dev"),
            projects: vec![muxy_protocol::ProjectDescriptor {
                id: project,
                home: false,
                name: "Home".into(),
                icon: None,
                logo: None,
                color: "#808080".into(),
                directory: muxy_protocol::ServerPath::from("/home/dev"),
                kind: None,
                parent_id: None,
            }],
            next: None,
        },
    )?;
    state.select_project(project)?;
    let tab = state.show_settings_tab(Some(project), "Settings")?;
    let local_home = state
        .home_project(ServerId::local())
        .ok_or("local home")?
        .id;
    assert_eq!(state.settings_tab(), Some((local_home, tab)));
    assert!(
        state
            .project(project)
            .ok_or("remote project")?
            .tabs
            .is_empty()
    );
    Ok(())
}

#[test]
fn settings_recovers_from_a_missing_project_without_duplicates() -> TestResult {
    let directory = tempfile::tempdir()?;
    let folder = directory.path().join("project");
    std::fs::create_dir(&folder)?;
    let mut state = AppState::bootstrap()?;
    let project = state.add_project(ServerId::local(), folder.clone())?;
    let first = state.show_settings_tab(Some(project), "Settings")?;
    let settings = state.window().active_pane.ok_or("settings pane")?;
    let terminal = state.split_pane(settings, Direction::Right)?;
    let session = SessionId::new(21).ok_or("session")?;
    state.set_pane_session(terminal, Some(session))?;
    std::fs::remove_dir(&folder)?;
    state.refresh_project_statuses();
    let second = state.show_settings_tab(Some(project), "Settings")?;
    let local_home = state
        .home_project(ServerId::local())
        .ok_or("local home")?
        .id;
    assert_ne!(first, second);
    assert_eq!(state.settings_tab(), Some((local_home, second)));
    std::fs::create_dir(&folder)?;
    state.refresh_project_statuses();
    let tabs = &state.project(project).ok_or("project")?.tabs;
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].panes.len(), 1);
    assert_eq!(tabs[0].panes[0].id, terminal);
    assert_eq!(
        state.pane_session(terminal),
        Some((ServerId::local(), session))
    );
    assert!(state.pending_discards(ServerId::local()).is_empty());
    Ok(())
}

#[test]
fn restoring_settings_preserves_terminal_splits_sessions_and_focus() -> TestResult {
    let (mut state, project) = crate::state_with_project()?;
    let tab = state.open_terminal_tab(project)?;
    let settings = state.window().active_pane.ok_or("pane")?;
    let terminal = state.split_pane(settings, Direction::Right)?;
    let session = SessionId::new(20).ok_or("session")?;
    state.set_pane_session(terminal, Some(session))?;
    state.focus_pane(settings)?;
    let mut stored = serde_json::to_value(&state)?;
    stored["projects"][0]["tabs"][0]["panes"][0]["content"] =
        serde_json::json!({"type": "settings"});
    let mut restored: AppState = serde_json::from_value(stored)?;
    assert_eq!(restored.settings_tab(), Some((project, tab)));
    assert_eq!(restored.window().active_pane, Some(settings));
    assert_eq!(restored.projects()[0].tabs[0].panes.len(), 2);
    assert_eq!(
        restored.projects()[0].tabs[0].panes[0].content,
        PaneContent::Settings
    );
    assert_eq!(
        restored.pane_session(terminal),
        Some((ServerId::local(), session))
    );
    assert!(restored.pending_discards(ServerId::local()).is_empty());
    restored.focus_pane(terminal)?;
    restored.toggle_zoom(terminal)?;
    assert_eq!(restored.show_settings_tab(Some(project), "Settings")?, tab);
    assert_eq!(restored.window().active_pane, Some(settings));
    assert_eq!(restored.projects()[0].tabs[0].zoomed, Some(settings));
    Ok(())
}

#[test]
fn backup_restore_keeps_one_settings_pane_and_preserves_other_splits() -> TestResult {
    let mut current = AppState::bootstrap()?;
    let original = current.show_settings_tab(None, "Settings")?;
    let home = current.current_project().ok_or("home")?.id;
    let backup = current.configuration_backup();
    current.close_tab(home, original)?;
    let directory = tempfile::tempdir()?;
    let project = current.add_project(ServerId::local(), directory.path().to_path_buf())?;
    current.show_settings_tab(Some(project), "Settings")?;
    let settings = current.window().active_pane.ok_or("settings pane")?;
    let terminal = current.split_pane(settings, Direction::Right)?;
    let session = SessionId::new(22).ok_or("session")?;
    current.set_pane_session(terminal, Some(session))?;
    for restored in [
        backup.restore_configuration(&current)?,
        backup.merge_configuration(&current)?,
    ] {
        assert_eq!(
            restored
                .panes()
                .filter(|placed| placed.pane.content == PaneContent::Settings)
                .count(),
            1
        );
        assert_eq!(
            restored.pane_session(terminal),
            Some((ServerId::local(), session))
        );
        assert!(restored.pending_discards(ServerId::local()).is_empty());
        let loaded: AppState = serde_json::from_value(serde_json::to_value(&restored)?)?;
        assert_eq!(loaded, restored);
    }
    Ok(())
}

#[test]
fn loading_duplicate_settings_preserves_the_focused_one_and_terminal_splits() -> TestResult {
    let (mut state, project) = crate::state_with_project()?;
    state.show_settings_tab(Some(project), "Settings")?;
    let first = state.window().active_pane.ok_or("settings pane")?;
    let terminal = state.split_pane(first, Direction::Right)?;
    let session = SessionId::new(23).ok_or("session")?;
    state.set_pane_session(terminal, Some(session))?;
    state.open_terminal_tab(project)?;
    let active = state.window().active_pane.ok_or("active pane")?;
    let mut stored = serde_json::to_value(&state)?;
    stored["projects"][0]["tabs"][1]["panes"][0]["content"] =
        serde_json::json!({"type": "settings"});
    let loaded: AppState = serde_json::from_value(stored)?;
    assert_eq!(loaded.window().active_pane, Some(active));
    assert!(loaded.is_settings_pane(active));
    assert!(!loaded.is_settings_pane(first));
    assert_eq!(
        loaded.pane_session(terminal),
        Some((ServerId::local(), session))
    );
    assert_eq!(loaded.projects()[0].tabs[0].layout.leaves(), vec![terminal]);
    assert!(loaded.pending_discards(ServerId::local()).is_empty());
    Ok(())
}

#[test]
fn settings_and_local_project_lookup_create_home_only_when_no_local_project_exists() -> TestResult {
    let mut empty = AppState::bootstrap()?;
    assert!(empty.projects().is_empty());
    let home = empty.ensure_local_project()?;
    assert_eq!(empty.projects().len(), 1);
    assert_eq!(empty.project(home).ok_or("home")?.name, "Home");
    assert_eq!(empty.ensure_local_project()?, home);
    assert_eq!(empty.projects().len(), 1);

    let mut from_empty = AppState::bootstrap()?;
    let tab = from_empty.show_settings_tab(None, "Settings")?;
    let created = from_empty
        .home_project(ServerId::local())
        .ok_or("created home")?
        .id;
    assert_eq!(from_empty.projects().len(), 1);
    assert_eq!(from_empty.project(created).ok_or("home")?.name, "Home");
    assert_eq!(from_empty.settings_tab(), Some((created, tab)));

    let directory = tempfile::tempdir()?;
    let mut with_local = AppState::bootstrap()?;
    let existing = with_local.add_project(ServerId::local(), directory.path().to_path_buf())?;
    assert_eq!(with_local.ensure_local_project()?, existing);
    let tab = with_local.show_settings_tab(None, "Settings")?;
    assert_eq!(with_local.projects().len(), 1);
    assert_eq!(with_local.settings_tab(), Some((existing, tab)));
    assert!(with_local.home_project(ServerId::local()).is_none());
    Ok(())
}
