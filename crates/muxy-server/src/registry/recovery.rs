use super::*;
use muxy_protocol::{OperationId, ProjectIntent, ProjectMutation, ProjectPatch, SessionStatus};
use std::fs;
use std::path::PathBuf;
type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Profile(PathBuf);
impl Profile {
    fn new() -> io::Result<Self> {
        let directory = std::env::temp_dir().join(format!("muxy-recovery-{}", OperationId::new()));
        fs::create_dir(&directory)?;
        Ok(Self(directory))
    }
    fn open(&self) -> io::Result<Registry> {
        let (events, _) = std::sync::mpsc::channel();
        Registry::persistent(
            ServerSettings {
                default_shell: Some(crate::test_support::shell()),
                ..ServerSettings::default()
            },
            events,
            &self.0.join("sessions"),
        )
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reservation_survives_restart_before_pty_start() -> TestResult {
    let profile = Profile::new()?;
    let registry = profile.open()?;
    let project = crate::test_support::add_project(&registry);
    let operation = OperationId::new();
    let info = SessionInfo {
        id: registry.reserve_start()?,
        project,
        directory: ServerPath::from(crate::test_support::folder()),
    };
    registry.catalog.reserve(operation, &info)?;
    drop(registry);
    let registry = profile.open()?;
    assert_eq!(
        registry.create_project_session(
            info.project,
            operation,
            &crate::test_support::folder(),
            Size { cols: 80, rows: 24 }
        )?,
        info
    );
    assert_eq!(registry.list(), []);
    assert_eq!(
        registry
            .list_project_sessions(info.project, None, None)?
            .sessions[0]
            .status,
        SessionStatus::Unavailable
    );
    Ok(())
}

#[test]
fn failed_marker_removal_cannot_replay_an_unstarted_shell_as_a_success() -> TestResult {
    let profile = Profile::new()?;
    let registry = profile.open()?;
    let home = registry.read_catalog(None, None)?.home;
    let operation = OperationId::new();
    let create = |registry: &Registry, token| {
        registry.create_project_session(home, token, &profile.0, Size { cols: 80, rows: 24 })
    };
    let marker = profile.0.join("sessions/home-placeholder.json");
    fs::remove_file(&marker)?;
    fs::create_dir(&marker)?;
    assert_eq!(
        create(&registry, operation).unwrap_err().code(),
        ErrorCode::PersistenceFailed
    );
    assert_eq!(registry.list(), []);
    fs::remove_dir(&marker)?;
    assert_eq!(
        create(&registry, operation).unwrap_err().code(),
        ErrorCode::PersistenceFailed
    );
    assert_eq!(
        registry.list_project_sessions(home, None, None)?.sessions[0].status,
        SessionStatus::Unavailable
    );
    drop(registry);
    let registry = profile.open()?;
    assert_eq!(
        create(&registry, operation).unwrap_err().code(),
        ErrorCode::PersistenceFailed
    );
    let created = create(&registry, OperationId::new())?;
    assert!(registry.handle(created.id).is_some());
    registry.shutdown();
    Ok(())
}

#[test]
fn failed_catalog_replace_does_not_publish_or_forget_a_mutation() -> TestResult {
    let profile = Profile::new()?;
    let registry = profile.open()?;
    let project = crate::test_support::add_project(&registry);
    let before = registry.read_catalog(None, None)?;
    let path = profile.0.join("sessions/catalog.json");
    let backup = profile.0.join("catalog.backup");
    fs::rename(&path, &backup)?;
    fs::create_dir(&path)?;
    let intent = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Patch {
            project,
            patch: ProjectPatch::Name("Saved".into()),
        },
    };
    assert!(registry.mutate_project(&intent).is_err());
    assert_eq!(registry.read_catalog(None, None)?, before);
    fs::remove_dir(&path)?;
    fs::rename(&backup, &path)?;
    registry.mutate_project(&intent)?;
    assert!(
        registry
            .read_catalog(None, None)?
            .projects
            .iter()
            .any(|entry| entry.id == project && entry.name == "Saved")
    );
    Ok(())
}

#[test]
fn a_moved_session_leaves_its_old_project_and_survives_restart() -> TestResult {
    let profile = Profile::new()?;
    let registry = profile.open()?;
    let target = crate::test_support::add_project(&registry);
    let folder = profile.0.join("app");
    fs::create_dir(&folder)?;
    let app = muxy_protocol::ProjectDescriptor {
        id: muxy_protocol::ProjectId::new(),
        home: false,
        name: "App".into(),
        icon: None,
        logo: None,
        color: "#808080".into(),
        directory: ServerPath::from(folder.as_path()),
        kind: None,
        parent_id: None,
        hidden: false,
    };
    registry.mutate_project(&ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Create(app.clone()),
    })?;
    let info = registry.create_project_session(
        app.id,
        OperationId::new(),
        &folder,
        Size { cols: 80, rows: 24 },
    )?;
    let revision = registry.sessions_revision();

    registry.move_session(info.id, target)?;
    assert!(registry.sessions_revision() > revision);
    let revision = registry.sessions_revision();
    registry.move_session(info.id, target)?;
    assert_eq!(registry.sessions_revision(), revision);

    assert_eq!(registry.catalog.owned(app.id), Vec::new());
    assert_eq!(registry.catalog.owned(target), vec![info.id]);
    assert_eq!(
        registry.list_project_sessions(app.id, None, None)?.sessions,
        []
    );
    let listed = registry.list_project_sessions(target, None, None)?.sessions;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].info.id, info.id);
    assert_eq!(listed[0].info.project, target);
    assert_eq!(registry.list()[0].project, target);

    registry.mutate_project(&ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Delete(app.id),
    })?;
    assert!(registry.handle(info.id).is_some());
    assert_eq!(
        registry.list_project_sessions(target, None, None)?.sessions[0].status,
        SessionStatus::Live
    );
    registry.shutdown();
    drop(registry);

    let registry = profile.open()?;
    let listed = registry.list_project_sessions(target, None, None)?.sessions;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].info.id, info.id);
    assert_eq!(listed[0].info.project, target);
    Ok(())
}

#[test]
fn a_session_moves_only_to_a_project_that_exists() -> TestResult {
    let profile = Profile::new()?;
    let registry = profile.open()?;
    let project = crate::test_support::add_project(&registry);
    let info = registry.create_project_session(
        project,
        OperationId::new(),
        &crate::test_support::folder(),
        Size { cols: 80, rows: 24 },
    )?;
    let missing = muxy_protocol::ProjectId::new();
    assert_eq!(
        registry
            .move_session(info.id, missing)
            .map_err(|error| error.code()),
        Err(ErrorCode::UnknownProject)
    );
    assert_eq!(
        registry
            .move_session(SessionId::from(std::num::NonZeroU64::MAX), project)
            .map_err(|error| error.code()),
        Err(ErrorCode::UnknownSession)
    );
    assert_eq!(registry.list()[0].project, project);
    registry.shutdown();
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_shell_whose_session_cannot_be_saved_is_ended() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let profile = Profile::new()?;
    let marker = profile.0.join("started");
    let shell = profile.0.join("shell");
    fs::write(
        &shell,
        format!(
            "#!/bin/sh\ntrap '' HUP\nsleep 0.6\n: > '{}'\nexec sleep 30\n",
            marker.display()
        ),
    )?;
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755))?;
    let (events, _) = std::sync::mpsc::channel();
    let registry = Registry::persistent(
        ServerSettings {
            default_shell: Some(shell),
            shell_integration: false,
            ..ServerSettings::default()
        },
        events,
        &profile.0.join("sessions"),
    )?;
    let project = crate::test_support::add_project(&registry);
    let catalog = profile.0.join("sessions").join(muxy_protocol::CATALOG_FILE);
    fs::remove_file(&catalog)?;
    fs::create_dir(&catalog)?;
    let created = registry.create_project_session(
        project,
        OperationId::new(),
        &crate::test_support::folder(),
        Size { cols: 80, rows: 24 },
    );
    assert_eq!(
        created.map(|_| ()).map_err(|error| error.code()),
        Err(ErrorCode::PersistenceFailed)
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!marker.exists(), "the shell kept running");
    assert_eq!(registry.list(), []);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_signal_death_reads_as_this_runs_only_until_the_server_restarts() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let profile = Profile::new()?;
    let shell = profile.0.join("shell");
    fs::write(&shell, "#!/bin/sh\nsleep 0.5\nkill -9 $$\n")?;
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755))?;
    let open = || {
        let (events, _) = std::sync::mpsc::channel();
        Registry::persistent(
            ServerSettings {
                default_shell: Some(shell.clone()),
                shell_integration: false,
                ..ServerSettings::default()
            },
            events,
            &profile.0.join("sessions"),
        )
    };
    let registry = open()?;
    let project = crate::test_support::add_project(&registry);
    let info = registry.create_project_session(
        project,
        OperationId::new(),
        &crate::test_support::folder(),
        Size { cols: 80, rows: 24 },
    )?;
    registry.wait_ended(info.id)?;
    let read = |registry: &Registry| {
        registry
            .read_saved_screen(info.id)
            .map(|screen| (screen.reason, screen.ended_this_run))
    };
    let killed = Some(muxy_protocol::ExitReason::Signaled(9));
    assert_eq!(read(&registry)?, (killed, true));
    registry.shutdown();
    drop(registry);
    let registry = open()?;
    assert_eq!(read(&registry)?, (killed, false));
    registry.shutdown();
    Ok(())
}
