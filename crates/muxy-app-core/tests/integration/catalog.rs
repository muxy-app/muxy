use muxy_app_core::{AppState, ProjectId, ServerId, store};
use muxy_protocol::{CatalogPage, ProjectPatch, ServerIdentity, ServerPath, SessionId};
use std::fs;
use std::path::Path;
type Result = std::result::Result<(), Box<dyn std::error::Error>>;
fn snapshot(state: &AppState) -> CatalogPage {
    CatalogPage {
        server: ServerIdentity::from_u128(1),
        revision: 1,
        home_directory: ServerPath::from(std::env::temp_dir()),
        projects: state
            .projects()
            .iter()
            .map(muxy_app_core::Project::descriptor)
            .collect(),
        next: None,
    }
}
fn acknowledge(state: &mut AppState) -> Result {
    while let Some(intent) = state.project_intents(ServerId::local()).first().cloned() {
        state.complete_project_intent(ServerId::local(), intent.operation, true)?;
    }
    Ok(())
}

#[test]
fn project_creation_dates_survive_reordering_catalog_refresh_and_legacy_state() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("state.json");
    let mut state = AppState::bootstrap()?;
    let first = state.add_project(ServerId::local(), directory.path().into())?;
    let second = state.add_project(ServerId::local(), directory.path().into())?;
    let created = state.project(first).ok_or("first")?.created_at;
    assert!(created.is_some());
    state.move_project(second, 0)?;
    acknowledge(&mut state)?;
    let mut page = snapshot(&state);
    page.projects[1].name = "Renamed elsewhere".into();
    state.apply_catalog(ServerId::local(), &page)?;
    store::save(&path, &state)?;
    let saved = store::load(&path)?;
    assert_eq!(saved.project(first).ok_or("first")?.created_at, created);
    assert_eq!(saved.projects()[0].id, second);

    let mut legacy = serde_json::to_value(&saved)?;
    for project in legacy["projects"].as_array_mut().ok_or("projects")? {
        project
            .as_object_mut()
            .ok_or("project")?
            .remove("created_at");
    }
    let legacy: AppState = serde_json::from_value(legacy)?;
    assert!(
        legacy
            .projects()
            .iter()
            .all(|project| project.created_at.is_none())
    );
    assert_eq!(legacy.projects()[0].id, second);
    Ok(())
}

#[test]
fn shared_metadata_refresh_keeps_layout_and_overlays_only_pending_fields() -> Result {
    let mut state = AppState::bootstrap()?;
    let project = state.add_project(ServerId::local(), std::env::temp_dir())?;
    state.open_terminal_tab(project)?;
    acknowledge(&mut state)?;
    let mut catalog = snapshot(&state);
    state.apply_catalog(ServerId::local(), &catalog)?;
    let window = state.window().clone();
    let tabs = state.current_project().ok_or("current")?.tabs.clone();
    state.rename_project(project, "Offline name")?;
    let pending = state.project_intents(ServerId::local()).to_vec();
    let descriptor = catalog
        .projects
        .iter_mut()
        .find(|entry| entry.id == project)
        .ok_or("project")?;
    descriptor.name = "Other client name".into();
    ProjectPatch::Color("#123456".into()).apply(descriptor);
    catalog.revision += 1;
    state.apply_catalog(ServerId::local(), &catalog)?;
    let current = state.current_project().ok_or("current")?;
    assert_eq!(current.name, "Offline name");
    assert_eq!(current.color.as_str(), "#123456");
    assert_eq!(current.tabs, tabs);
    assert_eq!(state.window(), &window);
    assert_eq!(state.project_intents(ServerId::local()), pending);
    acknowledge(&mut state)?;
    state.apply_catalog(ServerId::local(), &catalog)?;
    assert_eq!(
        state.current_project().ok_or("current")?.name,
        "Other client name"
    );
    Ok(())
}

#[test]
fn an_older_servers_required_project_keeps_its_tabs_until_the_server_upgrades() -> Result {
    let (mut state, project) = crate::state_with_project()?;
    acknowledge(&mut state)?;
    let server = ServerId::local();
    state.open_terminal_tab(project)?;
    let mut catalog = snapshot(&state);
    catalog.projects[0].home = true;
    state.apply_catalog(server, &catalog)?;
    let before = state.clone();
    assert!(state.remove_project(project).is_err());
    assert_eq!(state, before);
    catalog.projects[0].home = false;
    state.apply_catalog(server, &catalog)?;
    state.remove_project(project)?;
    assert!(state.project(project).is_none());
    Ok(())
}

#[test]
fn removing_home_is_durable_before_the_server_acknowledges_its_worktrees() -> Result {
    let directory = tempfile::tempdir()?;
    let local = ServerId::local();
    let mut state = AppState::bootstrap()?;
    let kept = state.add_project(local, directory.path().into())?;
    state.open_terminal_tab(kept)?;
    let selected = state.window().active_pane;
    let home = state.ensure_home_project(local)?;
    acknowledge(&mut state)?;
    let mut catalog = snapshot(&state);
    let checkout = directory.path().join("checkout");
    fs::create_dir(&checkout)?;
    fs::write(checkout.join(".git"), "gitdir: ../.git/worktrees/checkout")?;
    let mut child = muxy_protocol::ProjectDescriptor::new(ServerPath::from(&checkout), []);
    child.parent_id = Some(home);
    child.kind = Some(muxy_protocol::ProjectKind::Worktree);
    let worktree = child.id;
    catalog.projects.push(child);
    state.apply_catalog(local, &catalog)?;
    state.open_terminal_tab(worktree)?;
    let pane = state.window().active_pane.ok_or("active")?;
    let session = SessionId::new(17).ok_or("session")?;
    state.set_pane_session(pane, Some(session))?;
    state.plan_creation(pane, Some(directory.path()), Some(true));
    assert_eq!(state.remove_project(home)?, [session]);
    let path = directory.path().join("state.json");
    store::save(&path, &state)?;
    let mut loaded = store::load(&path)?;
    assert_eq!(loaded.projects().len(), 1);
    assert_eq!(loaded.current_project_id(), Some(kept));
    assert_eq!(loaded.window().active_pane, selected);
    assert!(!loaded.window().selected_tab.contains_key(&worktree));
    assert!(loaded.starting_proxy(pane).is_none());
    loaded.apply_catalog(local, &catalog)?;
    assert!(loaded.project(worktree).is_none());
    assert_eq!(loaded.project_intents(local).len(), 1);
    Ok(())
}

#[test]
fn quick_terminal_keeps_its_session_owner_when_home_is_recreated() -> Result {
    let folder = tempfile::tempdir()?;
    let local = ServerId::local();
    let mut state = AppState::bootstrap()?;
    let owner = state.add_project(local, folder.path().into())?;
    let quick = state.prepare_quick_terminal()?;
    let session = SessionId::new(37).ok_or("session")?;
    state.set_pane_session(quick, Some(session))?;
    let tab = state.open_home_tab(local)?;
    let home = state.current_project_id().ok_or("Home")?;
    state.close_tab(home, tab)?;
    acknowledge(&mut state)?;
    let path = folder.path().join("state.json");
    store::save(&path, &state)?;
    let restored = store::load(path)?;
    assert_eq!(restored.pane_project(quick).map(|p| p.id), Some(owner));

    let mut legacy = serde_json::to_value(&state)?;
    legacy
        .as_object_mut()
        .ok_or("state")?
        .remove("quick_terminal_project");
    let mut legacy: AppState = serde_json::from_value(legacy)?;
    let mut catalog = snapshot(&legacy);
    catalog.projects.retain(|project| project.id != home);
    legacy.apply_catalog(local, &catalog)?;
    assert_eq!(legacy.pane_session(quick), Some((local, session)));
    legacy.settle_session_moves(
        local,
        &[muxy_protocol::SessionInfo {
            id: session,
            project: owner,
            directory: ServerPath::from(folder.path()),
        }],
    );
    assert_eq!(legacy.pane_project(quick).map(|p| p.id), Some(owner));
    legacy.open_terminal_tab(owner)?;
    let duplicate = legacy.window().active_pane.ok_or("duplicate")?;
    legacy.set_pane_session(duplicate, Some(session))?;
    assert_eq!(legacy.remove_project(owner)?, []);
    assert_eq!(legacy.pane_session(quick), Some((local, session)));
    assert!(legacy.pane_project(quick).is_none());
    Ok(())
}

#[test]
fn quick_terminal_survives_a_session_move_followed_by_deletion_of_the_old_project() -> Result {
    let folder = tempfile::tempdir()?;
    let local = ServerId::local();
    let mut state = AppState::bootstrap()?;
    let old = state.add_project(local, folder.path().into())?;
    let quick = state.prepare_quick_terminal()?;
    let new = state.add_project(local, std::env::temp_dir())?;
    acknowledge(&mut state)?;
    let mut catalog = snapshot(&state);
    catalog.projects.retain(|project| project.id != old);
    let mut unstarted = state.clone();
    unstarted.apply_catalog(local, &catalog)?;
    assert!(unstarted.quick_terminal().is_none());
    let mut removed = state.clone();
    removed.remove_project(old)?;
    assert!(removed.quick_terminal().is_none());

    let id = SessionId::new(38).ok_or("session")?;
    state.set_pane_session(quick, Some(id))?;
    state.apply_catalog(local, &catalog)?;
    let mut restored: AppState = serde_json::from_value(serde_json::to_value(state)?)?;
    assert_eq!(restored.pane_session(quick), Some((local, id)));
    assert!(restored.pane_project(quick).is_none());
    restored.settle_session_moves(
        local,
        &[muxy_protocol::SessionInfo {
            id,
            project: new,
            directory: ServerPath::from(folder.path()),
        }],
    );
    assert_eq!(restored.pane_project(quick).map(|p| p.id), Some(new));
    Ok(())
}

#[test]
fn quick_terminal_replaces_a_missing_owner_only_before_starting_creation() -> Result {
    let folder = tempfile::tempdir()?;
    let local = ServerId::local();
    let mut state = AppState::bootstrap()?;
    let old = state.add_project(local, folder.path().into())?;
    let quick = state.prepare_quick_terminal()?;
    let new = state.add_project(local, std::env::temp_dir())?;
    let mut pending = state.clone();
    pending.prepare_creation(quick, folder.path());
    let mut live = state.clone();
    live.set_pane_session(quick, SessionId::new(39))?;
    folder.close()?;
    for (mut state, expected) in [(pending, old), (live, old), (state, new)] {
        state.refresh_project_statuses();
        assert_eq!(state.prepare_quick_terminal()?, quick);
        assert_eq!(state.pane_project(quick).map(|p| p.id), Some(expected));
    }
    Ok(())
}

#[test]
fn migration_preserves_original_file_and_pending_creation_directory_and_token() -> Result {
    let directory =
        std::env::temp_dir().join(format!("muxy-client-migration-{}", ProjectId::new()));
    fs::create_dir(&directory)?;
    let (mut state, project) = crate::state_with_project()?;
    state.open_terminal_tab(project)?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    let mut legacy = serde_json::to_value(&state)?;
    legacy["version"] = 1.into();
    let original = serde_json::to_vec(&legacy)?;
    fs::write(directory.join("state.json"), &original)?;
    let path = directory.join("desktop-state.json");
    let mut migrated = store::load(&path)?;
    assert_eq!(migrated.version(), 3);
    let initial = migrated.prepare_creation(pane, Path::new("/tmp"));
    store::save(&path, &migrated)?;
    let mut restored = store::load(&path)?;
    assert_eq!(
        restored.prepare_creation(pane, Path::new("/different")),
        initial
    );
    assert_eq!(
        restored.projects()[0].tabs[0].panes[0].id.creation_token(),
        pane.creation_token()
    );
    assert_eq!(fs::read(directory.join("state.json"))?, original);
    restored.close_pane(pane)?;
    store::save(&path, &restored)?;
    assert_eq!(
        store::load(&path)?.pending_cancellations(ServerId::local()),
        [pane.creation_token()]
    );
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn restoration_acknowledgements_do_not_erase_newer_removals() -> Result {
    let directory = tempfile::tempdir()?;
    let mut state = AppState::bootstrap()?;
    let project = state.add_project(ServerId::local(), directory.path().into())?;
    acknowledge(&mut state)?;
    state.remove_project(project)?;
    acknowledge(&mut state)?;

    let restored = state.restore_removed_project(0)?;
    state.rename_project(restored, "Removed again")?;
    state.remove_project(restored)?;
    let removed = state.removed_projects().to_vec();
    let mut state: AppState = serde_json::from_value(serde_json::to_value(&state)?)?;
    acknowledge(&mut state)?;
    assert_eq!(state.removed_projects(), removed);
    let restored = state.restore_removed_project(0)?;
    assert_eq!(
        state.project(restored).ok_or("restored")?.name,
        "Removed again"
    );
    acknowledge(&mut state)?;
    assert_eq!(state.removed_projects(), []);
    Ok(())
}

#[test]
fn foreign_session_membership_is_never_inferred_from_directory() -> Result {
    let (mut state, project) = crate::state_with_project()?;
    state.open_terminal_tab(project)?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    let session = SessionId::new(1).ok_or("session")?;
    state.set_pane_session(pane, Some(session))?;
    let plan = muxy_app_core::restore::plan(
        &state,
        ServerId::local(),
        &[muxy_protocol::SessionInfo {
            id: session,
            project: ProjectId::new(),
            directory: ServerPath(b"/tmp".into()),
        }],
    );
    assert_eq!(plan.attach, []);
    assert_eq!(plan.create, []);
    assert_eq!(plan.close, [(pane, session)]);
    Ok(())
}

#[test]
fn choices_for_a_pane_that_has_not_started_are_saved_until_it_closes() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    let (mut state, project) = crate::state_with_project()?;
    let tab = state.open_terminal_tab(project)?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    state.plan_creation(pane, Some(Path::new("/chosen")), Some(false));
    store::save(&path, &state)?;

    let mut restored = store::load(&path)?;
    assert_eq!(restored, state);
    assert_eq!(restored.starting_proxy(pane), Some(false));
    assert_eq!(
        restored.prepare_creation(pane, Path::new("/project")),
        ServerPath::from(Path::new("/chosen"))
    );

    restored.close_tab(project, tab)?;
    assert_eq!(restored.starting_proxy(pane), None);
    assert_eq!(
        restored.prepare_creation(pane, Path::new("/project")),
        ServerPath::from(Path::new("/project"))
    );
    Ok(())
}

#[test]
fn a_state_file_without_proxy_choices_loads_and_none_are_written() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    let (mut state, project) = crate::state_with_project()?;
    state.open_terminal_tab(project)?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    store::save(&path, &state)?;
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert!(saved.get("starting_proxies").is_none());
    assert_eq!(store::load(&path)?.starting_proxy(pane), None);
    Ok(())
}

#[test]
fn panel_sizes_survive_a_restart_and_leave_with_their_worktree_or_project() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("state.json");
    let mut state = AppState::bootstrap()?;
    let root = state.add_project(ServerId::local(), directory.path().into())?;
    let other = state.add_project(ServerId::local(), directory.path().into())?;
    acknowledge(&mut state)?;
    store::save(&path, &state)?;
    assert!(!fs::read_to_string(&path)?.contains("panel_sizes"));

    let size = |width| muxy_app_core::PanelSize {
        right: Some(width),
        bottom: None,
        detached: Some([width, 444.0]),
    };
    let without_worktree = snapshot(&state);
    let mut page = without_worktree.clone();
    let mut worktree = page.projects[0].clone();
    worktree.id = ProjectId::new();
    worktree.parent_id = Some(root);
    worktree.kind = Some(muxy_app_core::ProjectKind::Worktree);
    let worktree_id = worktree.id;
    page.projects.push(worktree);
    state.apply_catalog(ServerId::local(), &page)?;
    for (project, width) in [(root, 111.0), (worktree_id, 222.0), (other, 333.0)] {
        let sizes = state.panel_sizes_mut(project).ok_or("project")?;
        sizes.set("notes", "note", size(width));
        sizes.set("notes", "note", size(f32::NAN));
    }
    store::save(&path, &state)?;
    let mut state = store::load(&path)?;
    state.apply_catalog(ServerId::local(), &page)?;
    for (project, width) in [(root, 111.0), (worktree_id, 222.0), (other, 333.0)] {
        let sizes = &state.project(project).ok_or("project")?.panel_sizes;
        assert_eq!(sizes.get("notes", "note"), size(width));
    }

    state.apply_catalog(ServerId::local(), &without_worktree)?;
    state.remove_project(other)?;
    store::save(&path, &state)?;
    let saved = fs::read_to_string(&path)?;
    assert!(saved.contains("111.0"));
    assert!(!saved.contains("222.0") && !saved.contains("333.0"));
    Ok(())
}
