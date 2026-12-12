use muxy_protocol::{
    ErrorCode, OperationId, ProjectDescriptor, ProjectId, ProjectIntent, ProjectMutation,
    ProjectPatch, ServerPath,
};
use muxy_server::{LegacyImport, Registry, ServerSettings};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

mod support;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("muxy-catalog-{}", ProjectId::new()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn registry(&self, legacy: LegacyImport) -> Result<Registry> {
        let (events, _) = mpsc::channel();
        Ok(Registry::persistent_with_import(
            ServerSettings {
                default_shell: Some(support::shell()),
                ..ServerSettings::default()
            },
            events,
            &self.0.join("sessions"),
            legacy,
        )?)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn project(path: &Path) -> ProjectDescriptor {
    ProjectDescriptor {
        id: ProjectId::new(),
        home: false,
        name: "Test".into(),
        icon: None,
        logo: None,
        color: "#808080".into(),
        directory: ServerPath::from(path),
        kind: None,
        parent_id: None,
    }
}
fn intent(mutation: ProjectMutation) -> ProjectIntent {
    ProjectIntent {
        operation: OperationId::new(),
        mutation,
    }
}

#[test]
fn exact_identity_duplicate_paths_private_catalog_and_idempotent_mutations() -> Result {
    let fixture = Fixture::new()?;
    let registry = fixture.registry(LegacyImport::default())?;
    let before = registry.read_catalog(None, None)?;
    let first = project(&fixture.0);
    let second = project(&fixture.0);
    let create = intent(ProjectMutation::Create(first.clone()));
    registry.mutate_project(&create)?;
    registry.mutate_project(&create)?;
    registry.mutate_project(&intent(ProjectMutation::Create(second.clone())))?;
    assert_eq!(
        registry
            .read_catalog(None, None)?
            .into_catalog()
            .map_err(|_| "catalog")?
            .projects
            .len(),
        2
    );
    let rename = intent(ProjectMutation::Patch {
        project: first.id,
        patch: ProjectPatch::Name("Shared".into()),
    });
    registry.mutate_project(&rename)?;
    let revision = registry.catalog_revision();
    registry.mutate_project(&rename)?;
    assert_eq!(registry.catalog_revision(), revision);
    assert_eq!(
        registry
            .read_catalog(None, Some(before.revision))
            .err()
            .ok_or("expected stale revision")?
            .code(),
        ErrorCode::CatalogChanged
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(fixture.0.join("sessions/catalog.json"))?
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    drop(registry);
    let reopened = fixture.registry(LegacyImport::default())?;
    let after = reopened.read_catalog(None, None)?;
    assert_eq!((after.server, after.home), (before.server, before.home));
    assert!(
        after
            .projects
            .iter()
            .any(|project| project.id == first.id && project.name == "Shared")
    );
    reopened.mutate_project(&intent(ProjectMutation::Delete(first.id)))?;
    reopened.mutate_project(&intent(ProjectMutation::Delete(second.id)))?;
    assert!(
        reopened
            .read_catalog(None, None)?
            .into_catalog()
            .map_err(|_| "catalog")?
            .projects
            .is_empty()
    );
    Ok(())
}

#[test]
fn deleting_and_recreating_home_keeps_a_usable_v2_catalog_without_restoring_the_project() -> Result
{
    let fixture = Fixture::new()?;
    let registry = fixture.registry(LegacyImport::default())?;
    let initial = registry.read_catalog(None, None)?;
    let directory = initial
        .into_catalog()
        .map_err(|_| "catalog")?
        .home_directory;
    let mut home = ProjectDescriptor::new(directory.clone(), []);
    home.name = "Personal".into();
    registry.mutate_project(&intent(ProjectMutation::Create(home.clone())))?;
    let wire = registry.read_catalog(None, None)?;
    assert_eq!(wire.home, home.id);
    assert_eq!(
        wire.into_catalog().map_err(|_| "catalog")?.projects,
        [home.clone()]
    );
    registry.mutate_project(&intent(ProjectMutation::Delete(home.id)))?;
    drop(registry);

    let registry = fixture.registry(LegacyImport::default())?;
    let wire = registry.read_catalog(None, None)?;
    wire.validate().map_err(|_| "invalid v2 catalog")?;
    assert_ne!(wire.home, home.id);
    assert!(wire.projects.iter().any(|p| p.home && p.id == wire.home));
    assert!(
        registry
            .list_project_sessions(wire.home, None, None)?
            .sessions
            .is_empty()
    );
    let catalog = wire.into_catalog().map_err(|_| "catalog")?;
    assert!(catalog.projects.is_empty());
    assert_eq!(catalog.home_directory, directory);
    let recreated = ProjectDescriptor::new(directory, []);
    registry.mutate_project(&intent(ProjectMutation::Create(recreated.clone())))?;
    let wire = registry.read_catalog(None, None)?;
    assert_eq!(wire.home, recreated.id);
    assert_eq!(
        wire.into_catalog().map_err(|_| "catalog")?.projects,
        [recreated]
    );
    Ok(())
}

#[test]
fn a_legacy_catalog_rewrite_preserves_absence_but_never_hides_an_edited_home() -> Result {
    let fixture = Fixture::new()?;
    let registry = fixture.registry(LegacyImport::default())?;
    let id = registry.read_catalog(None, None)?.home;
    drop(registry);
    let path = fixture.0.join("sessions/catalog.json");
    for edited in [false, true] {
        let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        stored
            .as_object_mut()
            .ok_or("catalog")?
            .remove("home_placeholder");
        if edited {
            stored["projects"][id.to_string()]["name"] = "Personal".into();
        }
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        let registry = fixture.registry(LegacyImport::default())?;
        let wire = registry.read_catalog(None, None)?;
        assert_eq!(wire.home, id);
        let projects = wire.into_catalog().map_err(|_| "catalog")?.projects;
        if edited {
            assert_eq!(projects[0].name, "Personal");
        } else {
            assert!(projects.is_empty());
        }
    }
    Ok(())
}

#[test]
fn failed_creation_is_replayed_after_restart_even_when_the_folder_now_exists() -> Result {
    let fixture = Fixture::new()?;
    let registry = fixture.registry(LegacyImport::default())?;
    let folder = fixture.0.join("later");
    let project = project(&folder);
    let create = intent(ProjectMutation::Create(project.clone()));
    let failure = registry.mutate_project(&create).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::BadPath);
    drop(registry);

    fs::create_dir(&folder)?;
    let registry = fixture.registry(LegacyImport::default())?;
    let revision = registry.catalog_revision();
    let replayed = registry.mutate_project(&create).unwrap_err();
    assert_eq!(replayed.to_reply(), failure.to_reply());
    assert_eq!(registry.catalog_revision(), revision);
    assert!(
        !registry
            .read_catalog(None, None)?
            .projects
            .iter()
            .any(|stored| stored.id == project.id)
    );

    let reused = ProjectIntent {
        operation: create.operation,
        mutation: ProjectMutation::Delete(ProjectId::new()),
    };
    let failure = registry.mutate_project(&reused).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::BadRequest);
    assert_eq!(
        failure.message(),
        "operation token reused with different project mutation"
    );
    registry.mutate_project(&intent(create.mutation))?;
    assert!(
        registry
            .read_catalog(None, None)?
            .projects
            .iter()
            .any(|stored| stored == &project)
    );
    Ok(())
}

#[test]
fn import_preserves_legacy_home_and_rejects_missing_membership_without_committing() -> Result {
    let fixture = Fixture::new()?;
    let mut second = project(&fixture.0);
    second.home = true;
    let session = muxy_protocol::SessionId::new(99).ok_or("ID")?;
    let first = project(&fixture.0);
    let legacy = LegacyImport {
        projects: vec![first.clone(), second.clone()],
        sessions: [(session, second.id)].into(),
    };
    let registry = fixture.registry(legacy.clone())?;
    registry.mutate_project(&intent(ProjectMutation::Delete(first.id)))?;
    drop(registry);
    let registry = fixture.registry(legacy)?;
    let wire = registry.read_catalog(None, None)?;
    wire.validate().map_err(|_| "invalid v2 catalog")?;
    assert_eq!(wire.legacy_home, Some(second.id));
    assert_eq!(
        registry
            .list_project_sessions(second.id, None, None)?
            .sessions[0]
            .info
            .id,
        session
    );
    let projects = wire.into_catalog().map_err(|_| "catalog")?.projects;
    second.home = false;
    assert_eq!(projects, vec![second]);
    drop(registry);
    let invalid = Fixture::new()?;
    assert!(
        invalid
            .registry(LegacyImport {
                projects: vec![],
                sessions: [(session, first.id)].into()
            })
            .is_err()
    );
    assert!(!invalid.0.join("sessions/catalog.json").exists());
    Ok(())
}

#[test]
fn logo_heavy_catalog_pages_fit_the_wire_and_continue_without_losing_projects() -> Result {
    let (events, _) = mpsc::channel();
    let registry = Registry::new(ServerSettings::default(), events);
    let mut logo = include_bytes!("../../muxy-protocol/tests/fixtures/project-logo.png").to_vec();
    logo.resize(muxy_protocol::MAX_PROJECT_LOGO_BYTES, 0);
    let logo: Arc<[u8]> = logo.into();
    for _ in 0..60 {
        let mut project = project(&support::folder());
        project.logo = Some(logo.clone());
        registry.mutate_project(&intent(ProjectMutation::Create(project)))?;
    }
    let mut after = None;
    let mut count = 0;
    loop {
        let page = registry.read_catalog(after, None)?;
        count += page.projects.len();
        after = page.next;
        let mut bytes = Vec::new();
        muxy_protocol::wire::encode(
            &muxy_protocol::Message::Reply {
                id: muxy_protocol::RequestId(1),
                body: muxy_protocol::ReplyBody::Catalog(page),
            },
            muxy_protocol::CONTROL,
            &mut bytes,
        )?;
        assert!(bytes.len() < 4 * 1024 * 1024);
        if after.is_none() {
            break;
        }
    }
    assert_eq!(count, 61);
    Ok(())
}
