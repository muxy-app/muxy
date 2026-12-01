use std::error::Error;
use std::fs;

use std::path::Path;

use muxy_app_core::{AppState, Direction, ProjectId, ServerId, restore, store};
use muxy_protocol::{ServerPath, SessionId, SessionInfo};

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn closing_offline_persists_cleanup_without_restoring_the_tab() -> TestResult {
    let path = std::env::temp_dir().join(format!("muxy-close-{}.json", ProjectId::new()));
    let (mut state, project) = crate::state_with_project()?;
    let tab = state.open_terminal_tab(project)?;
    let session = SessionId::new(42).ok_or("zero ID")?;
    state.set_pane_session(state.projects()[0].tabs[0].panes[0].id, Some(session))?;
    state.queue_discard(ServerId::local(), session);
    state.queue_discard(ServerId::local(), session);
    state.close_tab(project, tab)?;
    store::save(&path, &state)?;
    let mut loaded = store::load(&path)?;
    assert!(loaded.projects()[0].tabs.is_empty());
    assert_eq!(loaded.pending_discards(ServerId::local()), &[session]);
    assert_eq!(
        restore::plan(&loaded, ServerId::local(), &[]),
        restore::RestorePlan::default()
    );
    loaded.complete_discard(ServerId::local(), session);
    store::save(&path, &loaded)?;
    assert!(
        store::load(&path)?
            .pending_discards(ServerId::local())
            .is_empty()
    );
    fs::remove_file(path)?;
    Ok(())
}

#[test]
fn mixed_restore_identifies_dead_panes_without_mutating_selection() -> TestResult {
    let (mut state, project) = crate::state_with_project()?;
    for _ in 0..3 {
        state.open_terminal_tab(project)?;
    }
    let panes: Vec<_> = state.projects()[0]
        .tabs
        .iter()
        .map(|tab| tab.panes[0].id)
        .collect();
    let live = SessionId::new(11).ok_or("zero ID")?;
    let missing = SessionId::new(22).ok_or("zero ID")?;
    state.set_pane_session(panes[0], Some(live))?;
    state.set_pane_session(panes[1], Some(missing))?;
    state.select_tab(project, state.projects()[0].tabs[1].id)?;
    let before = state.clone();
    let plan = restore::plan(
        &state,
        ServerId::local(),
        &[SessionInfo {
            project,
            id: live,
            directory: ServerPath(b"/tmp".to_vec()),
        }],
    );
    assert_eq!(plan.attach, vec![(panes[0], live)]);
    assert_eq!(plan.restart, vec![(panes[1], missing)]);
    assert!(plan.close.is_empty());
    assert_eq!(plan.create, vec![panes[2]]);
    assert_eq!(state, before);
    let all_missing = restore::plan(&state, ServerId::local(), &[]);
    assert_eq!(
        all_missing.restart,
        vec![(panes[0], live), (panes[1], missing)]
    );
    assert!(all_missing.close.is_empty());
    assert!(all_missing.attach.is_empty());
    assert_eq!(state.projects()[0].tabs.len(), 3);
    Ok(())
}

#[test]
fn a_terminal_renewed_after_its_server_stopped_keeps_its_place_folder_and_proxy() -> TestResult {
    let path = std::env::temp_dir().join(format!("muxy-renew-{}.json", ProjectId::new()));
    let (mut state, project) = crate::state_with_project()?;
    state.open_terminal_tab(project)?;
    let left = state.window().active_pane.ok_or("pane")?;
    let right = state.split_pane(left, Direction::Right)?;
    state.set_pane_session(left, Some(SessionId::new(7).ok_or("zero ID")?))?;
    state.set_pane_session(right, Some(SessionId::new(8).ok_or("zero ID")?))?;
    state.set_pane_proxy(left, true)?;
    state.focus_pane(left)?;
    let folder = ServerPath(b"/tmp/sub".to_vec());
    assert!(state.remember_directory(left, &folder));
    assert!(!state.remember_directory(left, &folder));
    assert!(!state.remember_directory(left, &ServerPath(b"relative".to_vec())));
    store::save(&path, &state)?;
    let mut restored = store::load(&path)?;
    fs::remove_file(path)?;

    let renewed = restored.renew_ended_terminal(left, |folder| folder == Path::new("/tmp/sub"))?;

    assert_ne!(renewed, left);
    assert_eq!(
        restored.projects()[0].tabs[0].layout.leaves(),
        vec![renewed, right]
    );
    assert_eq!(restored.pane_session(renewed), None);
    assert_eq!(restored.resume_source(renewed), SessionId::new(7));
    assert_eq!(restored.resume_source(renewed), SessionId::new(7));
    assert_eq!(restored.window().active_pane, Some(renewed));
    assert_eq!(restored.starting_proxy(renewed), Some(true));
    assert_eq!(
        restored.prepare_creation(renewed, Path::new("/elsewhere")),
        folder
    );

    assert!(restored.remember_directory(right, &folder));
    restored.set_startup_command(right, "pi --continue")?;
    let gone = restored.renew_ended_terminal(right, |_| false)?;
    let retried = restored.renew_ended_terminal(gone, |_| false)?;
    assert_eq!(restored.resume_source(retried), SessionId::new(8));
    let path = std::env::temp_dir().join(format!("muxy-resume-{}.json", ProjectId::new()));
    store::save(&path, &restored)?;
    let mut restored = store::load(&path)?;
    fs::remove_file(path)?;
    assert_eq!(restored.resume_source(retried), SessionId::new(8));
    restored.set_pane_session(retried, SessionId::new(9))?;
    assert_eq!(restored.resume_source(retried), None);
    let gone = retried;
    assert_eq!(restored.starting_proxy(gone), Some(false));
    assert_eq!(restored.startup_command(gone), Some("pi --continue"));
    assert_eq!(restored.startup_command(right), None);
    assert_eq!(
        restored.prepare_creation(gone, Path::new("/project")),
        ServerPath(b"/project".to_vec())
    );
    Ok(())
}

#[test]
fn renewing_an_ended_terminal_succeeds_in_a_missing_project() -> TestResult {
    let directory = std::env::temp_dir().join(format!("muxy-missing-renew-{}", ProjectId::new()));
    fs::create_dir(&directory)?;
    let mut state = AppState::bootstrap()?;
    let project = state.add_project(ServerId::local(), directory.clone())?;
    state.open_terminal_tab(project)?;
    let pane = state.window().active_pane.ok_or("pane")?;
    let session = SessionId::new(77).ok_or("zero ID")?;
    state.set_pane_session(pane, Some(session))?;
    state.set_pane_proxy(pane, true)?;
    fs::remove_dir(&directory)?;
    state.refresh_project_statuses();

    assert!(state.restart_terminal(pane).is_err());

    let renewed = state.renew_ended_terminal(pane, Path::is_dir)?;
    assert_ne!(renewed, pane);
    assert_eq!(state.pane_session(renewed), None);
    assert_eq!(state.starting_proxy(renewed), Some(true));
    assert_eq!(
        restore::plan(&state, ServerId::local(), &[]),
        restore::RestorePlan::default()
    );
    Ok(())
}
