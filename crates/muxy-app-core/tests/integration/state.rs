use std::error::Error;

use muxy_app_core::{AppState, Color, ProjectId, ServerId};
use muxy_protocol::SessionId;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn home_project_is_created_on_demand_reused_and_removable() -> TestResult {
    let mut state = AppState::bootstrap()?;
    assert!(state.projects().is_empty());
    assert!(state.current_project().is_none());

    let first_tab = state.open_home_tab(ServerId::local())?;
    let home = state
        .home_project(ServerId::local())
        .ok_or("home project")?
        .id;
    assert_eq!(state.projects().len(), 1);
    assert_eq!(state.project(home).ok_or("home")?.name, "Home");
    assert_eq!(
        state.current_project().map(|project| project.id),
        Some(home)
    );
    assert_eq!(state.project(home).ok_or("home")?.tabs.len(), 1);
    assert_eq!(state.project(home).ok_or("home")?.tabs[0].id, first_tab);

    let second_tab = state.open_home_tab(ServerId::local())?;
    assert_eq!(state.projects().len(), 1);
    assert_eq!(state.project(home).ok_or("home")?.tabs.len(), 2);
    assert_eq!(state.project(home).ok_or("home")?.tabs[1].id, second_tab);

    let session = SessionId::new(17).ok_or("session")?;
    let pane = state.project(home).ok_or("home")?.tabs[0].panes[0].id;
    state.set_pane_session(pane, Some(session))?;
    assert_eq!(state.remove_project(home)?, [session]);
    assert!(state.projects().is_empty());
    assert!(state.current_project().is_none());
    assert_eq!(state.window().current_project, None);
    assert_eq!(state.window().active_pane, None);
    Ok(())
}

#[test]
fn missing_projects_preserve_tabs_and_only_allow_removal() -> TestResult {
    let directory = std::env::temp_dir().join(format!("muxy-project-{}", ProjectId::new()));
    std::fs::create_dir(&directory)?;
    let marker = directory.join("keep.txt");
    std::fs::write(&marker, "keep")?;
    let (mut state, fallback) = crate::state_with_project()?;
    let project = state.add_project(ServerId::local(), directory.clone())?;
    let tab = state.open_terminal_tab(project)?;
    let session = SessionId::new(24).ok_or("session")?;
    let pane = state.current_project().ok_or("current")?.tabs[0].panes[0].id;
    state.set_pane_session(pane, Some(session))?;
    let moved = directory.with_extension("moved");
    std::fs::rename(&directory, &moved)?;
    state.refresh_project_statuses();
    assert_eq!(
        state.current_project().ok_or("current")?.status(),
        muxy_app_core::ProjectStatus::Missing
    );
    assert!(state.open_terminal_tab(project).is_err());
    assert!(state.select_project(project).is_err());
    assert!(state.select_tab(project, tab).is_err());
    assert!(state.rename_project(project, "Gone").is_err());
    assert!(state.set_project_icon(project, None).is_err());
    assert!(state.set_project_color(project, Color::default()).is_err());
    assert!(state.move_project(project, 1).is_err());
    let json = serde_json::to_value(&state)?;
    assert!(json["projects"][1].get("status").is_none());
    let mut loaded: AppState = serde_json::from_value(json)?;
    assert_eq!(
        loaded.current_project().ok_or("current")?.status(),
        muxy_app_core::ProjectStatus::Missing
    );
    assert_eq!(loaded.remove_project(project)?, [session]);
    assert_eq!(
        loaded.current_project().map(|project| project.id),
        Some(fallback)
    );
    assert!(!loaded.window().selected_tab.contains_key(&project));
    assert_eq!(std::fs::read_to_string(moved.join("keep.txt"))?, "keep");
    std::fs::remove_dir_all(moved)?;
    Ok(())
}

#[test]
fn removed_projects_are_kept_newest_first_and_come_back_as_they_were() -> TestResult {
    let mut state = AppState::bootstrap()?;
    let directory = std::env::temp_dir();
    let project = state.add_project(ServerId::local(), directory.clone())?;
    state.rename_project(project, "Muxy")?;
    state.set_project_icon(project, Some("sf:star".into()))?;
    let color: Color = "#3e63dd".parse()?;
    state.set_project_color(project, color.clone())?;
    state.remove_project(project)?;

    let mut state: AppState = serde_json::from_value(serde_json::to_value(&state)?)?;
    let removed = &state.removed_projects()[0];
    assert_eq!(removed.name, "Muxy");
    assert_eq!(removed.directory, directory);

    let restored = state.restore_removed_project(0)?;
    assert_ne!(restored, project);
    let project = state.project(restored).ok_or("restored")?;
    assert_eq!(project.name, "Muxy");
    assert_eq!(project.icon.as_deref(), Some("sf:star"));
    assert_eq!(project.color, color);
    assert_eq!(state.removed_projects().len(), 1);
    while let Some(intent) = state.project_intents(ServerId::local()).first().cloned() {
        state.complete_project_intent(ServerId::local(), intent.operation, true)?;
    }
    assert!(state.removed_projects().is_empty());

    for _ in 0..12 {
        let project = state.add_project(ServerId::local(), directory.clone())?;
        state.remove_project(project)?;
    }
    assert_eq!(state.removed_projects().len(), 1, "one entry per folder");
    state.add_project(ServerId::local(), directory)?;
    assert_eq!(state.removed_projects().len(), 1);
    while let Some(intent) = state.project_intents(ServerId::local()).first().cloned() {
        state.complete_project_intent(ServerId::local(), intent.operation, true)?;
    }
    assert!(
        state.removed_projects().is_empty(),
        "acknowledging the added folder drops it"
    );
    assert!(state.restore_removed_project(0).is_err());
    Ok(())
}
