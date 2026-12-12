use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Path, PathBuf};

use muxy_app_core::{
    AppError, AppState, Direction, LocalCatalog, PaneContent, ProjectId, ProjectStatus, ServerId,
    restore, store,
};
use muxy_protocol::{
    CatalogPage, ProjectDescriptor, ServerIdentity, ServerPath, SessionId, SessionInfo,
};
use serde_json::json;

type TestResult<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

const LOCAL: ServerId = ServerId::local();

fn session(id: u64) -> TestResult<SessionId> {
    Ok(SessionId::new(id).ok_or("session IDs are nonzero")?)
}

fn acknowledge(state: &mut AppState, server: ServerId) -> TestResult {
    while let Some(intent) = state.project_intents(server).first().cloned() {
        state.complete_project_intent(server, intent.operation, true)?;
    }
    Ok(())
}

fn local_catalog(state: &mut AppState) -> TestResult<CatalogPage> {
    acknowledge(state, LOCAL)?;
    let home = state
        .server_home_directory(LOCAL)
        .ok_or("local home directory")?;
    Ok(CatalogPage {
        server: ServerIdentity::from_u128(1),
        revision: state.catalog_revision(LOCAL) + 1,
        home_directory: ServerPath::from(home),
        projects: state
            .projects()
            .iter()
            .filter(|project| project.server_id == LOCAL)
            .map(muxy_app_core::Project::descriptor)
            .collect(),
        next: None,
    })
}

fn remote_catalog(identity: u128, home: ProjectId, projects: &[(ProjectId, &str)]) -> CatalogPage {
    let descriptor = |id, name: &str, directory: String| ProjectDescriptor {
        id,
        home: false,
        name: name.into(),
        icon: None,
        logo: None,
        color: "#808080".into(),
        directory: ServerPath::from(directory),
        kind: None,
        parent_id: None,
    };
    CatalogPage {
        server: ServerIdentity::from_u128(identity),
        revision: 7,
        home_directory: ServerPath::from("/home/dev"),
        projects: std::iter::once(descriptor(home, "Home", "/home/dev".into()))
            .chain(
                projects
                    .iter()
                    .map(|(id, name)| descriptor(*id, name, format!("/home/dev/{name}"))),
            )
            .collect(),
        next: None,
    }
}

struct TwoServers {
    state: AppState,
    local_home: ProjectId,
    local_project: ProjectId,
    remote: ServerId,
    remote_home: ProjectId,
    api: ProjectId,
}

fn two_servers() -> TestResult<TwoServers> {
    let mut state = AppState::bootstrap()?;
    let local_home = state.ensure_home_project(LOCAL)?;
    let local_project = state.add_project(LOCAL, std::env::temp_dir())?;
    let page = local_catalog(&mut state)?;
    state.apply_catalog(LOCAL, &page)?;
    let (remote, remote_home, api) = (ServerId::new(), ProjectId::new(), ProjectId::new());
    state.apply_catalog(remote, &remote_catalog(2, remote_home, &[(api, "api")]))?;
    Ok(TwoServers {
        state,
        local_home,
        local_project,
        remote,
        remote_home,
        api,
    })
}

fn servers_in_order(state: &AppState) -> Vec<ServerId> {
    state
        .projects()
        .iter()
        .map(|project| project.server_id)
        .collect()
}

#[test]
fn cached_legacy_home_cannot_discard_sessions_before_the_remote_reconnects() -> TestResult {
    let TwoServers {
        mut state,
        remote,
        remote_home,
        api,
        ..
    } = two_servers()?;
    state.open_terminal_tab(remote_home)?;
    let pane = state.window().active_pane.ok_or("active pane")?;
    state.set_pane_session(pane, Some(session(7)?))?;
    let mut saved = serde_json::to_value(state)?;
    let projects = saved["projects"].as_array_mut().ok_or("projects")?;
    let record = projects
        .iter_mut()
        .find(|entry| entry["id"] == json!(remote_home))
        .ok_or("remote Home")?;
    record["home"] = true.into();
    let mut restored: AppState = serde_json::from_value(saved)?;
    assert!(restored.remove_project(remote_home).is_err());
    assert_eq!(restored.session_references(remote), [session(7)?]);
    assert!(restored.project_intents(remote).is_empty());
    restored.apply_catalog(remote, &remote_catalog(2, remote_home, &[(api, "api")]))?;
    assert_eq!(restored.remove_project(remote_home)?, [session(7)?]);
    Ok(())
}

#[test]
fn catalogs_from_two_servers_keep_each_others_projects_and_homes() -> TestResult {
    for local_first in [true, false] {
        let mut state = AppState::bootstrap()?;
        let local_home = state.ensure_home_project(LOCAL)?;
        let local_project = state.add_project(LOCAL, std::env::temp_dir())?;
        let (remote, remote_home, api) = (ServerId::new(), ProjectId::new(), ProjectId::new());
        let remote_page = remote_catalog(2, remote_home, &[(api, "api")]);
        if local_first {
            let page = local_catalog(&mut state)?;
            state.apply_catalog(LOCAL, &page)?;
            state.apply_catalog(remote, &remote_page)?;
        } else {
            state.apply_catalog(remote, &remote_page)?;
            let page = local_catalog(&mut state)?;
            state.apply_catalog(LOCAL, &page)?;
        }
        assert_eq!(servers_in_order(&state), [LOCAL, LOCAL, remote, remote]);
        assert_eq!(
            state.home_project(remote).map(|home| home.id),
            Some(remote_home)
        );
        let api_project = state.project(api).ok_or("remote project")?;
        assert_eq!(api_project.server_id, remote);
        assert_eq!(api_project.directory, Path::new("/home/dev/api"));
        assert_eq!(state.catalog_revision(remote), 7);
        assert_eq!(state.catalog_revision(LOCAL), 1);

        let page = local_catalog(&mut state)?;
        state.apply_catalog(LOCAL, &page)?;
        assert!(state.project(api).is_some());
        state.apply_catalog(remote, &remote_catalog(2, remote_home, &[]))?;
        assert!(state.project(api).is_none());
        assert!(state.project(local_project).is_some());
        assert_eq!(
            state.home_project(LOCAL).map(|home| home.id),
            Some(local_home)
        );
    }
    Ok(())
}

#[test]
fn a_removed_current_remote_project_returns_to_first_project() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        remote,
        remote_home,
        api,
        ..
    } = two_servers()?;
    state.open_terminal_tab(local_home)?;
    let local_pane = state.window().active_pane;
    state.open_terminal_tab(api)?;

    let mut page = remote_catalog(2, remote_home, &[]);
    page.revision += 1;
    state.apply_catalog(remote, &page)?;
    assert_eq!(
        state.current_project().map(|project| project.id),
        Some(local_home)
    );
    assert_eq!(state.window().active_pane, local_pane);
    Ok(())
}

#[test]
fn pane_lookups_cover_tab_panes_and_the_quick_terminal() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        remote,
        remote_home,
        ..
    } = two_servers()?;
    let one = session(1)?;
    let local_tab = state.open_terminal_tab(local_home)?;
    let local_pane = state.project(local_home).ok_or("local Home")?.tabs[0].panes[0].id;
    state.set_pane_session(local_pane, Some(one))?;
    state.open_terminal_tab(remote_home)?;
    let remote_pane = state.project(remote_home).ok_or("remote Home")?.tabs[0].panes[0].id;
    state.set_pane_session(remote_pane, Some(one))?;
    let quick = state.ensure_quick_terminal();
    state.set_pane_session(quick, Some(one))?;

    let placed: Vec<_> = state
        .panes()
        .map(|placed| {
            (
                placed.pane.id,
                placed.server,
                placed.project.map(|project| project.id),
                placed.tab.map(|tab| tab.id),
            )
        })
        .collect();
    assert_eq!(placed.len(), 3);
    assert!(placed.contains(&(local_pane, LOCAL, Some(local_home), Some(local_tab))));
    assert_eq!(placed.last(), Some(&(quick, LOCAL, None, None)));

    assert_eq!(state.pane(quick).map(|pane| pane.id), Some(quick));
    assert_eq!(state.pane_session(quick), Some((LOCAL, one)));
    assert_eq!(state.pane_session(remote_pane), Some((remote, one)));
    assert_eq!(state.pane_tab(local_pane), Some(local_tab));
    assert_eq!(state.pane_tab(quick), None);
    assert_eq!(
        state.pane_project(quick).map(|project| project.id),
        Some(local_home)
    );
    assert_eq!(
        state.pane_project(remote_pane).map(|project| project.id),
        Some(remote_home)
    );
    assert_eq!(
        state.session_panes(LOCAL, one).collect::<Vec<_>>(),
        [local_pane, quick]
    );
    assert_eq!(
        state.session_panes(remote, one).collect::<Vec<_>>(),
        [remote_pane]
    );

    state.close_quick_terminal();
    assert!(state.pane(quick).is_none());
    assert_eq!(
        state.session_panes(LOCAL, one).collect::<Vec<_>>(),
        [local_pane]
    );
    Ok(())
}

#[test]
fn closing_ends_only_sessions_no_other_pane_shows() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        remote_home,
        ..
    } = two_servers()?;
    let one = session(1)?;
    let two = session(2)?;
    state.open_terminal_tab(local_home)?;
    let shared = state.project(local_home).ok_or("local Home")?.tabs[0].panes[0].id;
    state.set_pane_session(shared, Some(one))?;
    let alone = state.split_pane(shared, Direction::Right)?;
    state.set_pane_session(alone, Some(two))?;
    let quick = state.ensure_quick_terminal();
    state.set_pane_session(quick, Some(one))?;
    state.open_terminal_tab(remote_home)?;
    let remote_pane = state.project(remote_home).ok_or("remote Home")?.tabs[0].panes[0].id;
    state.set_pane_session(remote_pane, Some(two))?;

    assert!(state.sessions_ended_by_closing(&[shared]).is_empty());
    assert!(state.sessions_ended_by_closing(&[quick]).is_empty());
    assert_eq!(
        state.sessions_ended_by_closing(&[shared, alone]),
        [(alone, LOCAL, two)]
    );
    assert_eq!(
        state.sessions_ended_by_closing(&[quick, alone, shared]),
        [(quick, LOCAL, one), (alone, LOCAL, two)]
    );
    Ok(())
}

#[test]
fn only_a_program_other_than_the_shell_counts_as_running() {
    use muxy_app_core::closing::runs_program;
    use muxy_protocol::ForegroundProcess;

    let process = |name: &str, is_shell| ForegroundProcess {
        name: name.into(),
        is_shell,
    };
    assert!(runs_program(Some(&process("sleep", false))));
    assert!(!runs_program(Some(&process("zsh", true))));
    assert!(!runs_program(None));
}

#[test]
fn equal_session_ids_on_two_servers_never_mix() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        remote,
        remote_home,
        ..
    } = two_servers()?;
    let one = session(1)?;
    state.open_terminal_tab(local_home)?;
    let local_pane = state.project(local_home).ok_or("local Home")?.tabs[0].panes[0].id;
    state.set_pane_session(local_pane, Some(one))?;
    state.open_terminal_tab(remote_home)?;
    let remote_pane = state.project(remote_home).ok_or("remote Home")?.tabs[0].panes[0].id;
    state.set_pane_session(remote_pane, Some(one))?;
    let quick = state.ensure_quick_terminal();
    assert_eq!(state.pane_server(local_pane), Some(LOCAL));
    assert_eq!(state.pane_server(remote_pane), Some(remote));
    assert_eq!(state.pane_server(quick), Some(LOCAL));
    assert_eq!(state.project_server(remote_home), Some(remote));
    assert_eq!(
        state.session_references_by_server(),
        BTreeMap::from([(LOCAL, vec![one]), (remote, vec![one])])
    );

    state.close_session_pane(remote_pane)?;
    assert_eq!(state.pending_discards(remote), [one]);
    assert!(state.pending_discards(LOCAL).is_empty());
    assert_eq!(state.session_references(LOCAL), [one]);
    assert_eq!(
        state.session_references_by_server(),
        BTreeMap::from([(LOCAL, vec![one]), (remote, Vec::new())])
    );

    state.queue_discard(LOCAL, one);
    state.prepare_closes(LOCAL);
    state.prepare_closes(remote);
    let local_close = state.close_operation(LOCAL, one).ok_or("local close")?;
    let remote_close = state.close_operation(remote, one).ok_or("remote close")?;
    assert_ne!(local_close, remote_close);
    state.complete_discard(remote, one);
    assert!(state.pending_discards(remote).is_empty());
    assert_eq!(state.pending_discards(LOCAL), [one]);
    assert_eq!(state.close_operation(LOCAL, one), Some(local_close));

    state.open_terminal_tab(remote_home)?;
    let remote_pane = state.project(remote_home).ok_or("remote Home")?.tabs[0].panes[0].id;
    state.set_pane_session(remote_pane, Some(one))?;
    state.close_session_panes(LOCAL, one)?;
    assert!(
        state
            .project(local_home)
            .ok_or("local Home")?
            .tabs
            .is_empty()
    );
    assert_eq!(state.session_references(remote), [one]);

    let creating = state.split_pane(remote_pane, Direction::Right)?;
    state.prepare_creation(creating, Path::new("/home/dev"));
    state.close_pane(creating)?;
    assert_eq!(
        state.pending_cancellations(remote),
        [creating.creation_token()]
    );
    assert!(state.pending_cancellations(LOCAL).is_empty());
    state.complete_cancellation(remote, creating.creation_token());
    assert!(state.pending_cancellations(remote).is_empty());

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    assert_eq!(store::load(&path)?, state);
    Ok(())
}

#[test]
fn a_changed_identity_refuses_only_that_servers_catalog() -> TestResult {
    let TwoServers {
        mut state,
        remote,
        remote_home,
        api,
        ..
    } = two_servers()?;
    let before = state.clone();
    let replaced = remote_catalog(3, remote_home, &[]);
    let error = state.apply_catalog(remote, &replaced).err();
    assert!(matches!(error, Some(AppError::ServerChanged(server)) if server == remote));
    assert_eq!(state, before);
    assert!(state.project(api).is_some());

    let page = local_catalog(&mut state)?;
    state.apply_catalog(LOCAL, &page)?;
    assert_eq!(state.catalog_revision(LOCAL), 2);

    state.forget_server(remote)?;
    state.apply_catalog(remote, &replaced)?;
    assert_eq!(
        state.home_project(remote).map(|home| home.id),
        Some(remote_home)
    );
    assert!(state.project(api).is_none());
    Ok(())
}

#[test]
fn a_replaced_local_catalog_sets_the_view_aside_until_it_is_restored() -> TestResult {
    let TwoServers {
        mut state,
        local_project: project,
        api,
        ..
    } = two_servers()?;
    let tab = state.open_terminal_tab(project)?;
    let pane = state.window().active_pane.ok_or("terminal pane")?;
    state.split_pane(pane, Direction::Right)?;
    let workspace = state.create_workspace("Work")?;
    state.set_workspace_member(workspace, project, true)?;
    let kept = local_catalog(&mut state)?;
    state.rename_project(project, "Renamed")?;
    let before = state.clone();

    let fresh_home = ProjectId::new();
    let fresh = remote_catalog(3, fresh_home, &[]);
    assert_eq!(
        state.apply_local_catalog(&fresh, true)?,
        LocalCatalog::Fresh
    );
    assert!(state.project(fresh_home).is_some());
    assert!(state.project(project).is_none());
    assert!(
        state.project(api).is_some(),
        "other servers keep their projects"
    );
    assert!(state.project_intents(LOCAL).is_empty());
    assert!(
        state
            .workspace(workspace)
            .is_some_and(|workspace| workspace.projects.is_empty())
    );

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    let mut state = store::load(&path)?;

    assert_eq!(
        state.apply_local_catalog(&kept, false)?,
        LocalCatalog::Restored
    );
    assert_eq!(state.projects(), before.projects());
    assert_eq!(state.project_intents(LOCAL), before.project_intents(LOCAL));
    assert_eq!(state.window().selected_tab.get(&project), Some(&tab));
    assert_eq!(state.workspace(workspace), before.workspace(workspace));
    assert!(state.project(api).is_some());

    assert_eq!(
        state.apply_local_catalog(&fresh, false)?,
        LocalCatalog::Fresh,
        "nothing kept the fresh catalog, so its view was not set aside"
    );
    assert!(state.project(fresh_home).is_some());
    Ok(())
}

#[test]
fn a_set_aside_view_is_dropped_once_no_kept_catalog_could_restore_it() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        ..
    } = two_servers()?;
    let kept = local_catalog(&mut state)?;
    let fresh = remote_catalog(3, ProjectId::new(), &[]);
    assert_eq!(
        state.apply_local_catalog(&fresh, true)?,
        LocalCatalog::Fresh
    );
    assert_eq!(
        state.apply_local_catalog(&fresh, true)?,
        LocalCatalog::Applied
    );
    let set_aside = state.clone();
    assert_eq!(
        state.apply_local_catalog(&fresh, false)?,
        LocalCatalog::Applied
    );
    assert_ne!(state, set_aside, "the set-aside view is gone");

    assert_eq!(
        state.apply_local_catalog(&kept, false)?,
        LocalCatalog::Fresh
    );
    assert_eq!(
        state.home_project(LOCAL).map(|project| project.id),
        Some(local_home)
    );
    assert_eq!(
        state
            .projects()
            .iter()
            .filter(|project| project.server_id == LOCAL)
            .count(),
        kept.projects.len()
    );
    assert!(
        state
            .projects()
            .iter()
            .filter(|project| project.server_id == LOCAL)
            .all(|project| project.tabs.is_empty())
    );
    Ok(())
}

#[test]
fn the_same_server_under_two_entries_is_refused() -> TestResult {
    let TwoServers {
        mut state,
        remote,
        remote_home,
        ..
    } = two_servers()?;
    let before = state.clone();
    let twin = ServerId::new();
    let error = state
        .apply_catalog(twin, &remote_catalog(2, remote_home, &[]))
        .err();
    assert!(matches!(
        error,
        Some(AppError::DuplicateServer { server, existing }) if server == twin && existing == remote
    ));
    let error = state
        .apply_catalog(twin, &remote_catalog(1, ProjectId::new(), &[]))
        .err();
    assert!(matches!(
        error,
        Some(AppError::DuplicateServer { existing, .. }) if existing == LOCAL
    ));
    assert_eq!(state, before);
    Ok(())
}

#[test]
fn every_servers_projects_are_listed_and_a_forgotten_server_falls_back_to_first_project()
-> TestResult {
    let TwoServers {
        mut state,
        local_home,
        local_project,
        remote,
        remote_home,
        api,
    } = two_servers()?;
    let listed = |state: &AppState| {
        state
            .projects()
            .iter()
            .filter(|project| state.is_listed(project))
            .map(|project| project.id)
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        listed(&state),
        BTreeSet::from([local_home, local_project, remote_home, api])
    );

    let workspace = state.create_workspace("Work")?;
    state.set_workspace_member(workspace, api, true)?;
    state.select_workspace(Some(workspace))?;
    assert_eq!(listed(&state), BTreeSet::from([api]));
    state.set_workspace_member(workspace, local_home, true)?;
    assert_eq!(listed(&state), BTreeSet::from([local_home, api]));
    state.select_workspace(None)?;

    state.select_project(api)?;
    state.remove_project(api)?;
    assert_eq!(
        state.current_project().map(|project| project.id),
        Some(local_home),
    );

    state.select_project(remote_home)?;
    state.forget_server(remote)?;
    assert_eq!(
        state.current_project().map(|project| project.id),
        Some(local_home)
    );
    assert!(state.is_listed(state.current_project().ok_or("current")?));
    Ok(())
}

#[test]
fn a_state_saved_with_a_default_server_or_the_remote_servers_filter_still_loads() -> TestResult {
    let (state, project) = crate::state_with_project()?;
    let mut saved = serde_json::to_value(&state)?;
    saved["window"]["remote_servers"] = json!(true);
    saved["default_server"] = json!(ServerId::new());
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    std::fs::write(&path, serde_json::to_vec(&saved)?)?;
    let loaded = store::load(&path)?;
    assert_eq!(
        loaded.current_project().map(|project| project.id),
        Some(project)
    );
    assert!(loaded.is_listed(loaded.current_project().ok_or("current")?));
    Ok(())
}

#[test]
fn dismissed_sessions_survive_a_restart_until_they_end_or_are_shown_again() -> TestResult {
    let TwoServers {
        mut state,
        remote,
        api,
        ..
    } = two_servers()?;
    assert!(state.dismiss_sessions(remote, [session(3)?, session(4)?, session(5)?]));
    assert!(!state.dismiss_sessions(remote, [session(3)?]));
    assert!(state.dismissed_sessions(LOCAL).is_empty());
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    let mut state = store::load(&path)?;
    assert_eq!(
        state.dismissed_sessions(remote),
        [session(3)?, session(4)?, session(5)?].into()
    );

    let tab = state.open_terminal_tab(api)?;
    let pane = state
        .project(api)
        .ok_or("api")?
        .tabs
        .iter()
        .find(|candidate| candidate.id == tab)
        .ok_or("tab")?
        .panes[0]
        .id;
    state.set_pane_session(pane, Some(session(4)?))?;
    let live = [session(3)?, session(4)?].into_iter().collect();
    assert!(state.retain_dismissed(remote, &live));
    assert_eq!(state.dismissed_sessions(remote), [session(3)?].into());
    assert!(!state.retain_dismissed(remote, &live));
    Ok(())
}

#[test]
fn forgetting_a_server_removes_only_what_belongs_to_it() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        local_project,
        remote,
        api,
        ..
    } = two_servers()?;
    let workspace = state.create_workspace("Work")?;
    state.set_workspace_member(workspace, local_project, true)?;
    state.set_workspace_member(workspace, api, true)?;
    state.open_terminal_tab(api)?;
    let pane = state.project(api).ok_or("api")?.tabs[0].panes[0].id;
    state.set_startup_command(pane, "make")?;
    state.prepare_creation(pane, Path::new("/home/dev/api"));
    state.queue_discard(remote, session(4)?);
    state.rename_project(api, "API")?;
    assert_eq!(state.project_intents(remote).len(), 1);
    assert_eq!(state.window().current_project, Some(api));

    let error = state.forget_server(LOCAL).err();
    assert!(matches!(error, Some(AppError::InvalidState(_))));
    state.forget_server(remote)?;
    assert_eq!(servers_in_order(&state), [LOCAL, LOCAL]);
    assert_eq!(
        state.workspace(workspace).ok_or("workspace")?.projects,
        [local_project].into()
    );
    assert_eq!(state.window().current_project, Some(local_home));
    assert!(!state.window().selected_tab.contains_key(&api));
    assert_eq!(state.startup_command(pane), None);
    assert!(state.pending_discards(remote).is_empty());
    assert!(state.project_intents(remote).is_empty());
    assert_eq!(state.catalog_revision(remote), 0);

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    assert_eq!(store::load(&path)?, state);
    Ok(())
}

#[test]
fn remote_projects_never_touch_this_computers_disk() -> TestResult {
    let TwoServers {
        mut state,
        remote,
        api,
        ..
    } = two_servers()?;
    let missing = Path::new("/muxy-test-missing/app");
    assert!(state.add_project(LOCAL, missing.into()).is_err());
    assert!(state.add_project(remote, "relative/app".into()).is_err());
    assert!(
        state
            .add_project(ServerId::new(), "/srv/app".into())
            .is_err()
    );
    let before = state.project_intents(LOCAL).len();

    let project = state.add_project(remote, missing.into())?;
    state.refresh_project_statuses();
    let added = state.project(project).ok_or("remote project")?;
    assert_eq!(added.server_id, remote);
    assert_eq!(added.status(), ProjectStatus::Available);
    assert_eq!(
        state.project(api).map(muxy_app_core::Project::status),
        Some(ProjectStatus::Available)
    );
    assert_eq!(state.project_intents(remote).len(), 1);
    assert_eq!(state.project_intents(LOCAL).len(), before);
    assert!(state.project_creation_pending(project));
    state.remove_project(project)?;
    assert!(state.project_creation_pending(project));
    Ok(())
}

#[test]
fn restoring_and_ending_all_stay_on_one_server() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        remote,
        remote_home,
        ..
    } = two_servers()?;
    let one = session(1)?;
    state.open_terminal_tab(local_home)?;
    let local_pane = state.project(local_home).ok_or("local Home")?.tabs[0].panes[0].id;
    state.set_pane_session(local_pane, Some(one))?;
    state.open_terminal_tab(remote_home)?;
    let remote_pane = state.project(remote_home).ok_or("remote Home")?.tabs[0].panes[0].id;
    state.set_pane_session(remote_pane, Some(one))?;
    let fresh = state.split_pane(remote_pane, Direction::Down)?;
    let live = SessionInfo {
        id: one,
        project: local_home,
        directory: ServerPath(b"/".into()),
    };

    let local_plan = restore::plan(&state, LOCAL, std::slice::from_ref(&live));
    assert_eq!(local_plan.attach, [(local_pane, one)]);
    assert!(local_plan.create.is_empty() && local_plan.close.is_empty());
    let remote_plan = restore::plan(&state, remote, &[live]);
    assert_eq!(remote_plan.close, [(remote_pane, one)]);
    assert_eq!(remote_plan.create, [fresh]);
    assert!(remote_plan.attach.is_empty());

    state.ensure_quick_terminal();
    state.clear_terminal_panes(LOCAL)?;
    assert!(
        state
            .project(local_home)
            .ok_or("local Home")?
            .tabs
            .is_empty()
    );
    assert!(state.quick_terminal().is_none());
    assert_eq!(
        state.project(remote_home).ok_or("remote Home")?.tabs[0]
            .panes
            .len(),
        2
    );
    Ok(())
}

#[test]
fn backups_leave_remote_projects_out_and_restoring_keeps_them() -> TestResult {
    let TwoServers {
        state: mut current,
        remote,
        api,
        ..
    } = two_servers()?;
    let folder = tempfile::tempdir()?;
    let local_project = current.add_project(LOCAL, folder.path().into())?;
    acknowledge(&mut current, LOCAL)?;
    let workspace = current.create_workspace("Work")?;
    current.set_workspace_member(workspace, local_project, true)?;
    current.set_workspace_member(workspace, api, true)?;
    current.open_terminal_tab(api)?;
    let pane = current.project(api).ok_or("api")?.tabs[0].panes[0].id;
    current.set_pane_session(pane, Some(session(9)?))?;
    current.queue_discard(remote, session(8)?);
    current.rename_project(api, "API")?;

    let backup = current.configuration_backup();
    assert!(
        backup
            .projects()
            .iter()
            .all(|project| project.server_id == LOCAL)
    );
    assert_eq!(
        backup.workspace(workspace).ok_or("workspace")?.projects,
        [local_project].into()
    );
    assert_eq!(serde_json::to_value(&backup)?["servers"], json!({}));

    let restored = current.clone().restore_configuration(&current)?;
    assert_eq!(restored.project(api), current.project(api));
    assert_eq!(restored.pending_discards(remote), [session(8)?]);
    assert_eq!(restored.catalog_revision(remote), 7);
    assert_eq!(
        restored.project_intents(remote),
        current.project_intents(remote)
    );
    assert_eq!(restored.project_intents(remote).len(), 1);
    assert_eq!(
        restored.workspace(workspace).ok_or("workspace")?.projects,
        [local_project, api].into()
    );
    Ok(())
}

#[test]
fn a_devices_tab_saved_by_an_older_version_is_removed_on_load() -> TestResult {
    let (mut state, project) = crate::state_with_project()?;
    let terminal = state.open_terminal_tab(project)?;
    let settings = state.show_settings_tab(Some(project), "Devices")?;

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    let saved = std::fs::read_to_string(&path)?;
    let older = saved.replace("\"type\": \"settings\"", "\"type\": \"servers\"");
    assert_ne!(older, saved, "the saved state has the old tab's pane");
    std::fs::write(&path, older)?;

    let loaded = store::load(&path)?;
    let project = loaded.project(project).ok_or("project")?;
    assert!(project.tabs.iter().all(|tab| tab.id != settings));
    assert!(project.tabs.iter().any(|tab| tab.id == terminal));
    assert_eq!(loaded.settings_tab(), None);
    assert!(
        loaded
            .projects()
            .iter()
            .flat_map(|project| &project.tabs)
            .flat_map(|tab| &tab.panes)
            .all(|pane| pane.content != PaneContent::Servers)
    );
    Ok(())
}

fn save_as_devices_pane(value: &mut serde_json::Value, id: &str) -> bool {
    match value {
        serde_json::Value::Object(object) => {
            if object.get("id").and_then(serde_json::Value::as_str) == Some(id)
                && object.contains_key("content")
            {
                object.insert("content".into(), json!({ "type": "servers" }));
                return true;
            }
            object
                .values_mut()
                .any(|value| save_as_devices_pane(value, id))
        }
        serde_json::Value::Array(values) => values
            .iter_mut()
            .any(|value| save_as_devices_pane(value, id)),
        _ => false,
    }
}

#[test]
fn a_saved_devices_pane_beside_a_terminal_goes_and_the_terminal_stays() -> TestResult {
    let (mut state, project) = crate::state_with_project()?;
    let tab = state.open_terminal_tab(project)?;
    let terminal = state.window().active_pane.ok_or("pane")?;
    let attached = session(1)?;
    state.set_pane_session(terminal, Some(attached))?;
    let devices = state.split_pane(terminal, Direction::Right)?;

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    let mut saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    assert!(save_as_devices_pane(&mut saved, &devices.to_string()));
    std::fs::write(&path, saved.to_string())?;

    let loaded = store::load(&path)?;
    let tab = loaded
        .project(project)
        .ok_or("project")?
        .tabs
        .iter()
        .find(|listed| listed.id == tab)
        .ok_or("the terminal's tab stays")?;
    assert_eq!(tab.panes.len(), 1);
    assert_eq!(tab.panes[0].id, terminal);
    assert_eq!(tab.panes[0].session(), Some(attached));
    Ok(())
}

#[test]
fn a_devices_tab_in_a_set_aside_view_stays_gone_when_the_view_returns() -> TestResult {
    let TwoServers {
        mut state,
        local_project: project,
        ..
    } = two_servers()?;
    let terminal = state.open_terminal_tab(project)?;
    let devices = state.show_settings_tab(Some(project), "Devices")?;
    let kept = local_catalog(&mut state)?;
    let fresh = remote_catalog(3, ProjectId::new(), &[]);
    assert_eq!(
        state.apply_local_catalog(&fresh, true)?,
        LocalCatalog::Fresh
    );

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("desktop-state.json");
    store::save(&path, &state)?;
    let saved = std::fs::read_to_string(&path)?;
    let older = saved.replace("\"type\": \"settings\"", "\"type\": \"servers\"");
    assert_ne!(older, saved, "the set-aside view has the old tab's pane");
    std::fs::write(&path, older)?;

    let mut state = store::load(&path)?;
    assert_eq!(
        state.apply_local_catalog(&kept, false)?,
        LocalCatalog::Restored
    );
    let project = state.project(project).ok_or("project")?;
    assert!(project.tabs.iter().any(|tab| tab.id == terminal));
    assert!(project.tabs.iter().all(|tab| tab.id != devices));
    Ok(())
}

#[test]
fn ended_sessions_close_without_discarding_but_closed_ones_discard() -> TestResult {
    let (mut state, project) = crate::state_with_project()?;
    let ended = session(1)?;
    state.open_terminal_tab(project)?;
    let pane = state.projects()[0].tabs[0].panes[0].id;
    state.set_pane_session(pane, Some(ended))?;
    state.close_session_panes(LOCAL, ended)?;
    assert!(state.projects()[0].tabs.is_empty());
    assert!(state.pending_discards(LOCAL).is_empty());

    let quick_ended = session(2)?;
    let quick = state.ensure_quick_terminal();
    state.set_pane_session(quick, Some(quick_ended))?;
    state.close_ended_quick_terminal();
    assert!(state.quick_terminal().is_none());
    assert!(state.pending_discards(LOCAL).is_empty());

    let quick_closed = session(3)?;
    let quick = state.ensure_quick_terminal();
    state.set_pane_session(quick, Some(quick_closed))?;
    state.close_quick_terminal();
    assert_eq!(state.pending_discards(LOCAL), [quick_closed]);

    let directory = tempfile::tempdir()?;
    let project = state.add_project(LOCAL, directory.path().to_path_buf())?;
    let gone = session(4)?;
    state.open_terminal_tab(project)?;
    let pane = state.project(project).ok_or("project")?.tabs[0].panes[0].id;
    state.set_pane_session(pane, Some(gone))?;
    directory.close()?;
    state.refresh_project_statuses();
    assert_eq!(
        state.project(project).ok_or("project")?.status(),
        ProjectStatus::Missing
    );
    state.close_ended_pane(pane)?;
    assert!(state.project(project).ok_or("project")?.tabs.is_empty());
    assert_eq!(state.pending_discards(LOCAL), [quick_closed]);
    Ok(())
}

#[test]
fn backups_leave_a_set_aside_view_out_and_restoring_keeps_it() -> TestResult {
    let TwoServers { mut state, .. } = two_servers()?;
    let kept = local_catalog(&mut state)?;
    let fresh = remote_catalog(3, ProjectId::new(), &[]);
    state.apply_local_catalog(&fresh, true)?;

    let backup = state.configuration_backup();
    assert_eq!(serde_json::to_value(&backup)?.get("set_aside"), None);
    let mut restored = backup.restore_configuration(&state)?;
    assert_eq!(
        restored.apply_local_catalog(&kept, false)?,
        LocalCatalog::Restored
    );
    Ok(())
}

#[test]
fn a_renamed_tab_names_every_terminal_in_it_on_its_own_server() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        remote,
        remote_home,
        ..
    } = two_servers()?;
    let (one, two, three) = (session(1)?, session(2)?, session(3)?);
    let renamed = state.open_terminal_tab(local_home)?;
    let first = state.project(local_home).ok_or("local Home")?.tabs[0].panes[0].id;
    state.set_pane_session(first, Some(one))?;
    let split = state.split_pane(first, Direction::Right)?;
    state.set_pane_session(split, Some(two))?;
    state.open_terminal_tab(local_home)?;
    let plain = state.project(local_home).ok_or("local Home")?.tabs[1].panes[0].id;
    state.set_pane_session(plain, Some(three))?;
    state.open_terminal_tab(remote_home)?;
    let remote_pane = state.project(remote_home).ok_or("remote Home")?.tabs[0].panes[0].id;
    state.set_pane_session(remote_pane, Some(one))?;
    let quick = state.ensure_quick_terminal();
    state.set_pane_session(quick, Some(three))?;
    assert!(state.session_names(LOCAL).is_empty());

    state.set_tab_title(renamed, Some("API server".into()))?;
    assert_eq!(
        state.session_names(LOCAL),
        BTreeMap::from([
            (one, "API server".to_owned()),
            (two, "API server".to_owned())
        ])
    );
    assert!(state.session_names(remote).is_empty());

    let long = format!(
        "{} {}",
        "x".repeat(muxy_protocol::MAX_SESSION_NAME - 2),
        "é".repeat(3)
    );
    state.set_tab_title(renamed, Some(long.clone()))?;
    let name = state.session_names(LOCAL)[&one].clone();
    assert!(name.len() <= muxy_protocol::MAX_SESSION_NAME);
    assert!(long.starts_with(&name), "a long title is cut, not dropped");
    assert_eq!(name.trim_end(), name);

    state.set_tab_title(renamed, None)?;
    assert!(state.session_names(LOCAL).is_empty());
    Ok(())
}

#[test]
fn a_pane_finds_the_home_of_the_computer_it_runs_on() -> TestResult {
    let TwoServers {
        mut state,
        local_home,
        api,
        ..
    } = two_servers()?;
    state.open_terminal_tab(local_home)?;
    let local_pane = state.project(local_home).ok_or("local Home")?.tabs[0].panes[0].id;
    state.open_terminal_tab(api)?;
    let remote_pane = state.project(api).ok_or("api")?.tabs[0].panes[0].id;
    let quick = state.ensure_quick_terminal();
    let local_home_dir = state.server_home_directory(LOCAL).ok_or("local home")?;
    assert_eq!(state.pane_home(local_pane), Some(local_home_dir.clone()));
    assert_eq!(state.pane_home(quick), Some(local_home_dir));
    assert_eq!(
        state.pane_home(remote_pane),
        Some(PathBuf::from("/home/dev"))
    );
    Ok(())
}
