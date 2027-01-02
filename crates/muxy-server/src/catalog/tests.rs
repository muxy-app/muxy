use super::storage::StoredState;
use super::{Catalog, Creation, GitReceipt, LegacyImport, Membership, Receipt, State, expiry};
use crate::archive::Archive;
use muxy_protocol::{
    ErrorCode, ErrorReply, GitReply, OperationId, ProjectDescriptor, ProjectId, ProjectIntent,
    ProjectKind, ProjectMutation, ProjectPatch, ServerIdentity, ServerPath, SessionId, SessionInfo,
    SessionStatus, WorktreeAction, WorktreeHook, WorktreeIntent, WorktreeOptions, WorktreeRemoval,
};
use std::collections::{BTreeMap, BTreeSet};

fn logo() -> std::sync::Arc<[u8]> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&16u32.to_be_bytes());
    png.extend_from_slice(&16u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0, 1, 2, 3, 4]);
    png.into()
}

fn session(id: u64) -> SessionId {
    SessionId::new(id).expect("non-zero session id")
}

fn error(code: ErrorCode) -> ErrorReply {
    ErrorReply {
        code,
        message: format!("{code:?} message"),
    }
}

#[allow(clippy::too_many_lines, reason = "One record per saved variant")]
pub(super) fn sample() -> State {
    let home = ProjectDescriptor {
        id: ProjectId::from_u128(1),
        home: true,
        directory: ServerPath::from("/home/muxy"),
        name: "Home".into(),
        icon: None,
        logo: None,
        color: "#e5484d".into(),
        kind: None,
        parent_id: None,
        hidden: false,
    };
    let project = ProjectDescriptor {
        id: ProjectId::from_u128(2),
        home: false,
        directory: ServerPath::from("/home/muxy/app"),
        name: "App".into(),
        icon: Some("sf:folder.fill".into()),
        logo: Some(logo()),
        color: "#30a46c".into(),
        kind: None,
        parent_id: None,
        hidden: false,
    };
    let worktree = ProjectDescriptor {
        id: ProjectId::from_u128(3),
        home: false,
        directory: ServerPath::from("/home/muxy/app-feature"),
        name: "feature".into(),
        icon: Some("🌿".into()),
        logo: None,
        color: "#30a46c".into(),
        kind: Some(ProjectKind::Worktree),
        parent_id: Some(project.id),
        hidden: false,
    };
    let info = |id: u64, project: &ProjectDescriptor| SessionInfo {
        project: project.id,
        id: session(id),
        directory: project.directory.clone(),
    };
    let operation = |id: u128| OperationId::from_u128(0x100 + id);
    let removal = WorktreeRemoval {
        directory: worktree.directory.clone(),
        device: 7,
        inode: 11,
        dirty: true,
        status: b" M src/main.rs\0".to_vec(),
        head: Some("0123abcd".into()),
        branch: Some("feature".into()),
    };
    let git_receipt = |id: u128, action: WorktreeAction| GitReceipt {
        owner: project.id,
        intent: WorktreeIntent {
            operation: operation(id),
            action,
            options: None,
        },
        project: worktree.clone(),
        device: 7,
        inode: 11,
        applied: true,
        hooks_started: false,
        hooks_finished: false,
        hook_error: None,
        failed: None,
        reply: None,
        set_aside: None,
    };
    let receipt = |id: u128, mutation: ProjectMutation, error: Option<ErrorReply>| {
        (
            operation(id),
            Receipt {
                intent: ProjectIntent {
                    operation: operation(id),
                    mutation,
                },
                error,
                complete: true,
            },
        )
    };
    let finished = |ids: &[u128]| {
        ids.iter()
            .map(|id| {
                (
                    operation(*id),
                    1_700_000_000_000 + u64::try_from(*id).expect("small"),
                )
            })
            .collect::<BTreeMap<_, _>>()
    };

    let mut git = BTreeMap::new();
    let mut created = git_receipt(
        1,
        WorktreeAction::Create {
            project: project.id,
            directory: worktree.directory.clone(),
            branch: "feature".into(),
            base: Some("main".into()),
        },
    );
    created.intent.options = Some(WorktreeOptions {
        name: Some("feature".into()),
        hooks: Some(vec![WorktreeHook {
            command: "npm install".into(),
            name: Some("Install".into()),
            project: true,
        }]),
    });
    created.hooks_started = true;
    created.hooks_finished = true;
    created.reply = Some(GitReply::Project(worktree.clone()));
    let mut registered = git_receipt(
        2,
        WorktreeAction::Register {
            project: project.id,
            directory: worktree.directory.clone(),
        },
    );
    registered.hooks_started = true;
    registered.hooks_finished = true;
    registered.hook_error = Some("hook failed".into());
    registered.reply = Some(GitReply::WorktreeSetupFailed {
        project: worktree.clone(),
        message: "hook failed".into(),
    });
    let mut removed = git_receipt(3, WorktreeAction::Remove { expected: removal });
    removed.reply = Some(GitReply::Done);
    let mut checkout = git_receipt(
        4,
        WorktreeAction::CheckoutPullRequest {
            project: project.id,
            directory: worktree.directory.clone(),
            number: 42,
        },
    );
    checkout.applied = false;
    checkout.failed = Some(error(ErrorCode::BadPath));
    let pending = git_receipt(
        5,
        WorktreeAction::Register {
            project: project.id,
            directory: worktree.directory.clone(),
        },
    );
    for receipt in [created, registered, removed, checkout, pending] {
        git.insert(receipt.intent.operation, receipt);
    }

    let codes = [
        ErrorCode::UnknownProject,
        ErrorCode::CatalogChanged,
        ErrorCode::UnknownSession,
        ErrorCode::UnknownChannel,
        ErrorCode::BadSize,
        ErrorCode::BadPath,
        ErrorCode::SpawnFailed,
        ErrorCode::BadRequest,
        ErrorCode::SavedContentUnavailable,
        ErrorCode::StaleHistoryCursor,
        ErrorCode::HistoryUnavailable,
        ErrorCode::PersistenceFailed,
        ErrorCode::Unauthorized,
        ErrorCode::Unsupported,
    ];
    let mut creations: BTreeMap<_, _> = codes
        .into_iter()
        .zip(1u64..)
        .map(|(code, id)| {
            (
                operation(0x10 + u128::from(id)),
                Creation {
                    info: info(id, &project),
                    error: Some(error(code)),
                },
            )
        })
        .collect();
    creations.insert(
        operation(0x20),
        Creation {
            info: info(20, &worktree),
            error: None,
        },
    );

    let sessions = [
        (20, SessionStatus::Starting, None),
        (21, SessionStatus::Live, None),
        (22, SessionStatus::Ended, Some(1_700_000_000)),
        (23, SessionStatus::Unavailable, Some(1_700_000_001)),
    ]
    .into_iter()
    .map(|(id, status, ended_at)| {
        (
            session(id),
            Membership {
                info: info(id, &worktree),
                status,
                ended_at,
                name: None,
            },
        )
    })
    .collect();

    let receipts = [
        receipt(0x30, ProjectMutation::Create(project.clone()), None),
        receipt(
            0x31,
            ProjectMutation::Patch {
                project: project.id,
                patch: ProjectPatch::Name("App".into()),
            },
            None,
        ),
        receipt(
            0x32,
            ProjectMutation::Patch {
                project: project.id,
                patch: ProjectPatch::Icon(Some("sf:folder.fill".into())),
            },
            None,
        ),
        receipt(
            0x33,
            ProjectMutation::Patch {
                project: project.id,
                patch: ProjectPatch::Color("#30a46c".into()),
            },
            None,
        ),
        receipt(
            0x34,
            ProjectMutation::Patch {
                project: project.id,
                patch: ProjectPatch::Logo(Some(logo())),
            },
            None,
        ),
        receipt(
            0x35,
            ProjectMutation::Delete(ProjectId::from_u128(9)),
            Some(error(ErrorCode::UnknownProject)),
        ),
        receipt(0x36, ProjectMutation::PruneWorktree(worktree.id), None),
    ]
    .into_iter()
    .collect();

    State {
        git,
        preparing_worktrees: BTreeSet::new(),
        version: 1,
        server: ServerIdentity::from_u128(0xabc),
        home_directory: home.directory.clone(),
        home: home.id,
        home_placeholder: false,
        home_parent: None,
        legacy_home: Some(home.id),
        revision: 17,
        projects: [home, project, worktree]
            .into_iter()
            .map(|project| (project.id, project))
            .collect(),
        deleting: BTreeSet::new(),
        discarding: BTreeSet::from([session(23)]),
        cancelled: BTreeSet::from([operation(0x11)]),
        sessions,
        creations,
        receipts,
        closes: BTreeMap::from([(operation(0x40), (session(23), true))]),
        finished: expiry::Finished {
            creations: finished(&[0x11]),
            cancelled: finished(&[0x11]),
            receipts: finished(&[0x30, 0x31]),
            closes: finished(&[0x40]),
            git: finished(&[1, 2, 3, 4]),
        },
        worktree_tabs: BTreeMap::new(),
    }
}

const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/catalog-v1.json");

fn saved(state: &State) -> serde_json::Value {
    serde_json::to_value(StoredState::try_from(state).expect("storable")).expect("serializes")
}

fn load(json: &serde_json::Value) -> State {
    serde_json::from_value::<StoredState>(json.clone())
        .expect("readable")
        .into()
}

fn open(json: &serde_json::Value) -> std::io::Result<State> {
    let directory = std::env::temp_dir().join(format!("muxy-catalog-{}", OperationId::new()));
    std::fs::create_dir(&directory)?;
    std::fs::write(directory.join("catalog.json"), serde_json::to_vec(json)?)?;
    let catalog = Catalog::open(
        &directory,
        &Archive::memory(),
        LegacyImport::default(),
        std::sync::Arc::default(),
    );
    std::fs::remove_dir_all(&directory)?;
    Ok(catalog?.lock().clone())
}

fn fixture() -> serde_json::Value {
    serde_json::from_slice(FIXTURE).expect("fixture is JSON")
}

#[test]
fn saved_catalog_keeps_its_disk_format() {
    assert_eq!(saved(&sample()), fixture());
    assert_eq!(saved(&load(&fixture())), fixture());
}

#[test]
fn saved_catalog_opens() -> std::io::Result<()> {
    let state = open(&fixture())?;
    assert_eq!(
        state.projects.len() - usize::from(state.home_placeholder),
        3
    );
    assert_eq!(state.sessions.len(), 4);
    assert!(state.revision > sample().revision);
    Ok(())
}

#[test]
fn catalogs_without_home_fields_keep_their_projects_and_sessions() -> std::io::Result<()> {
    let mut json = fixture();
    for key in ["home", "legacy_home"] {
        json.as_object_mut().unwrap().remove(key);
    }
    for project in json["projects"].as_object_mut().unwrap().values_mut() {
        project.as_object_mut().unwrap().remove("home");
    }
    let state = open(&json)?;
    assert_eq!(state.server, sample().server);
    for (id, session) in sample().sessions {
        assert_eq!(state.sessions[&id].info, session.info);
    }
    let catalog = Catalog::from_state(state, None, std::sync::Arc::default());
    let wire = catalog.page(None, None).unwrap();
    wire.validate().unwrap();
    assert_eq!(wire.into_catalog().unwrap().projects.len(), 3);
    Ok(())
}

#[test]
fn an_empty_catalog_stays_empty_if_the_home_directory_moves() {
    let mut state = State::fresh(std::path::Path::new("/old"));
    state.home_directory = ServerPath::from("/new");
    let catalog = Catalog::from_state(state, None, std::sync::Arc::default());
    let page = catalog.page(None, None).unwrap().into_catalog().unwrap();
    assert_eq!(page.projects, []);
    assert_eq!(page.home_directory, ServerPath::from("/new"));
}

fn populated_home(directory: &std::path::Path, count: usize) -> State {
    let mut state = State::fresh(directory);
    state.home_placeholder = false;
    for id in 1..count as u128 {
        let mut project =
            ProjectDescriptor::new(ServerPath::from(directory.join(id.to_string())), []);
        project.id = ProjectId::from_u128(id);
        state.projects.insert(project.id, project);
    }
    state
}

impl Catalog {
    pub(crate) fn with_home_and_projects(directory: &std::path::Path, count: usize) -> Self {
        Self::from_state(
            populated_home(directory, count),
            None,
            std::sync::Arc::default(),
        )
    }
}

#[test]
fn reopening_a_full_catalog_after_moving_home_keeps_every_project_and_the_wire_limit() {
    let directory = crate::test_support::folder().join("former-account");
    let original = populated_home(&directory, muxy_protocol::MAX_PROJECTS);
    let reopened = open(&saved(&original)).expect("open full catalog");
    let current = reopened.home_directory.clone();
    assert_ne!(original.home_directory, current);
    assert_eq!(reopened.projects, original.projects);
    let catalog = Catalog::from_state(reopened, None, std::sync::Arc::default());
    let mut wire = catalog.page(None, None).unwrap();
    while let Some(after) = wire.next {
        let page = catalog.page(Some(after), Some(wire.revision)).unwrap();
        page.validate().unwrap();
        wire.next = page.next;
        wire.projects.extend(page.projects);
    }
    assert_eq!(wire.home, original.home);
    assert_eq!(wire.projects.len(), muxy_protocol::MAX_PROJECTS);
    let visible = wire.into_catalog().unwrap();
    assert_eq!(visible.home_directory, current);
    assert_eq!(visible.projects.len(), original.projects.len());
    assert!(
        visible
            .projects
            .iter()
            .any(|p| p.id == original.home && p.directory == original.home_directory)
    );
}

fn pending_registration(parent: ProjectId) -> GitReceipt {
    let mut project = ProjectDescriptor::new(
        ServerPath::from(crate::test_support::folder().join("checkout")),
        [],
    );
    project.kind = Some(ProjectKind::Worktree);
    project.parent_id = Some(parent);
    GitReceipt {
        owner: parent,
        intent: WorktreeIntent {
            operation: OperationId::new(),
            action: WorktreeAction::Register {
                project: project.id,
                directory: project.directory.clone(),
            },
            options: None,
        },
        project,
        device: 1,
        inode: 1,
        applied: false,
        hooks_started: false,
        hooks_finished: false,
        hook_error: None,
        failed: None,
        reply: None,
        set_aside: None,
    }
}

#[test]
fn moving_home_preserves_the_final_slot_for_an_interrupted_worktree() {
    let old = crate::test_support::folder().join("former-account");
    let catalog = Catalog::with_home_and_projects(&old, muxy_protocol::MAX_PROJECTS - 1);
    let pending = pending_registration(ProjectId::from_u128(1));
    catalog.save_git(pending.clone()).unwrap();
    let reopened = open(&saved(&catalog.lock())).unwrap();
    let recovered = Catalog::from_state(reopened, None, std::sync::Arc::default());
    recovered.finish_git_project(&pending).unwrap();
    assert_eq!(
        recovered.project(pending.project.id).unwrap(),
        pending.project
    );
}

#[test]
fn a_pending_home_worktree_keeps_its_catalog_slots_across_other_client_creates() {
    let directory = crate::test_support::folder();
    let catalog = Catalog::with_home_and_projects(&directory, muxy_protocol::MAX_PROJECTS - 2);
    let parent = catalog.page(None, None).unwrap().home;
    let pending = pending_registration(parent);
    catalog.save_git(pending.clone()).unwrap();
    let other = ProjectDescriptor::new(ServerPath::from(&directory), []);
    assert!(
        catalog
            .begin_mutation(&ProjectIntent {
                operation: OperationId::new(),
                mutation: ProjectMutation::Create(other),
            })
            .is_err()
    );
    catalog.finish_git_project(&pending).unwrap();
    assert_eq!(
        catalog.project(pending.project.id).unwrap(),
        pending.project
    );
}

#[test]
fn replacing_the_placeholder_waits_for_preparing_and_interrupted_worktrees() {
    let directory = crate::test_support::folder();
    let catalog = Catalog::from_state(State::fresh(&directory), None, std::sync::Arc::default());
    let parent = catalog.page(None, None).unwrap().home;
    let create = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Create(ProjectDescriptor::new(ServerPath::from(&directory), [])),
    };
    let slot = catalog.reserve_worktree_slot(parent).unwrap();
    assert!(catalog.begin_mutation(&create).is_err());
    let mut pending = pending_registration(parent);
    catalog.save_git(pending.clone()).unwrap();
    drop(slot);
    assert!(catalog.begin_mutation(&create).is_err());
    assert!(catalog.project(parent).is_ok());
    pending.failed = Some(error(ErrorCode::BadRequest));
    catalog.save_git(pending).unwrap();
    assert_eq!(catalog.begin_mutation(&create), Ok(true));
    assert!(catalog.project(parent).is_err());
}

#[test]
fn a_failed_home_marker_write_is_retried_before_acknowledging_deletion() {
    let directory = std::env::temp_dir().join(format!("muxy-catalog-{}", OperationId::new()));
    let marker = directory.join("home-placeholder.json");
    std::fs::create_dir_all(&marker).unwrap();
    let state = populated_home(&directory, 1);
    let delete = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Delete(state.home),
    };
    let path = directory.join("catalog.json");
    let catalog = Catalog::from_state(state, Some(path.clone()), std::sync::Arc::default());
    assert_eq!(
        catalog.begin_mutation(&delete).unwrap_err().code(),
        ErrorCode::PersistenceFailed
    );
    assert_eq!(
        catalog.begin_mutation(&delete).unwrap_err().code(),
        ErrorCode::PersistenceFailed
    );
    std::fs::remove_dir(&marker).unwrap();
    assert_eq!(catalog.begin_mutation(&delete), Ok(false));
    catalog.finish_deletions().unwrap();
    let mut downgraded = saved(&catalog.lock());
    downgraded
        .as_object_mut()
        .unwrap()
        .remove("home_placeholder");
    let mut upgraded = load(&downgraded);
    upgraded.restore_placeholder(&path);
    assert_eq!(upgraded.placeholder(), Some(upgraded.home));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn deleting_home_at_capacity_never_remaps_it_to_an_existing_project() {
    let directory = crate::test_support::folder();
    let mut state = State::fresh(&directory);
    state.home_placeholder = false;
    let home = state.home;
    let mut duplicate = ProjectDescriptor::new(ServerPath::from(&directory), []);
    for id in 1..muxy_protocol::MAX_PROJECTS as u128 {
        duplicate.id = ProjectId::from_u128(id);
        state.projects.insert(duplicate.id, duplicate.clone());
    }
    let catalog = Catalog::from_state(state, None, std::sync::Arc::default());
    let owned = session(123);
    catalog
        .reserve(
            OperationId::new(),
            &SessionInfo {
                id: owned,
                project: home,
                directory: ServerPath::from(&directory),
            },
        )
        .unwrap();
    let delete = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Delete(home),
    };
    assert_eq!(catalog.begin_mutation(&delete), Ok(false));
    let mut interrupted = load(&saved(&catalog.lock()));
    assert_eq!(interrupted.projects.len(), muxy_protocol::MAX_PROJECTS);
    assert!(!interrupted.deleting.contains(&interrupted.home));
    assert!(interrupted.projects[&interrupted.home].home);
    interrupted.validate().unwrap();
    interrupted.home_directory = ServerPath::from(&directory);
    let catalog = Catalog::from_state(interrupted, None, std::sync::Arc::default());
    assert_eq!(catalog.discarding(), vec![owned]);
    catalog.finish_discard(owned).unwrap();
    catalog.finish_deletions().unwrap();
    assert_eq!(catalog.begin_mutation(&delete), Ok(true));
    let wire = catalog.page(None, None).unwrap();
    assert_ne!(wire.home, home);
    assert!(
        !(1..muxy_protocol::MAX_PROJECTS as u128).any(|id| ProjectId::from_u128(id) == wire.home)
    );
    let new = ProjectDescriptor::new(ServerPath::from(&directory), []);
    let id = new.id;
    let create = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Create(new),
    };
    assert_eq!(catalog.begin_mutation(&create), Ok(true));
    assert_eq!(catalog.page(None, None).unwrap().home, id);
    assert_eq!(catalog.lock().projects.len(), muxy_protocol::MAX_PROJECTS);
}

#[test]
fn home_worktrees_preserve_the_old_clients_home_and_session_owner() {
    let directory = crate::test_support::folder();
    let catalog = Catalog::with_home_and_projects(&directory, 2);
    let parent = catalog.page(None, None).unwrap().home;
    catalog
        .reserve(
            OperationId::new(),
            &SessionInfo {
                id: session(21),
                project: parent,
                directory: ServerPath::from(&directory),
            },
        )
        .unwrap();
    let mut project = ProjectDescriptor::new(ServerPath::from(&directory), []);
    project.kind = Some(ProjectKind::Worktree);
    project.parent_id = Some(parent);
    let child = project.id;
    catalog
        .begin_mutation(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::Create(project),
        })
        .unwrap();
    let mut stored = load(&saved(&catalog.lock()));
    stored.home_directory = ServerPath::from(&directory);
    assert!(
        stored
            .projects
            .values()
            .all(|project| project.parent_id != Some(stored.home))
    );
    let catalog = Catalog::from_state(stored, None, std::sync::Arc::default());
    let wire = catalog.page(None, None).unwrap();
    wire.validate().unwrap();
    assert_eq!(wire.home, parent);
    assert!(
        wire.projects
            .iter()
            .any(|project| project.id == parent && project.home)
    );
    assert!(
        wire.projects
            .iter()
            .all(|project| project.parent_id != Some(parent))
    );
    assert_eq!(catalog.session_project(session(21)), Some(parent));
    let visible = wire.into_catalog().unwrap();
    assert_eq!(visible.projects.len(), 3);
    assert!(
        visible
            .projects
            .iter()
            .any(|project| project.id == parent && !project.home)
    );
    assert!(
        visible
            .projects
            .iter()
            .any(|project| project.id == child && project.parent_id == Some(parent))
    );
}

#[test]
fn a_session_from_an_older_client_makes_the_placeholder_visible_and_durable() {
    let catalog = Catalog::memory(std::sync::Arc::default());
    let page = catalog.page(None, None).unwrap();
    let id = page.home;
    let directory = page.into_catalog().unwrap().home_directory;
    let info = SessionInfo {
        project: id,
        id: session(42),
        directory,
    };
    catalog.reserve(OperationId::new(), &info).unwrap();
    let saved = saved(&catalog.lock());
    let reopened = Catalog::from_state(load(&saved), None, std::sync::Arc::default());
    let catalog = reopened.page(None, None).unwrap().into_catalog().unwrap();
    assert_eq!(catalog.projects[0].id, id);
    assert_eq!(reopened.session_project(info.id), Some(id));
    reopened.finish_discard(info.id).unwrap();
    assert_eq!(
        reopened
            .page(None, None)
            .unwrap()
            .into_catalog()
            .unwrap()
            .projects[0]
            .id,
        id
    );
}

#[test]
fn values_from_a_newer_build_do_not_stop_startup() -> std::io::Result<()> {
    let mut json = fixture();
    let worktree = ProjectId::from_u128(3).to_string();
    let creation = OperationId::from_u128(0x111).to_string();
    let mutation = OperationId::from_u128(0x130).to_string();
    let patch = OperationId::from_u128(0x131).to_string();
    let action = OperationId::from_u128(0x101).to_string();
    let reply = OperationId::from_u128(0x103).to_string();
    json["projects"][&worktree]["kind"] = "sandbox".into();
    json["sessions"]["21"]["status"] = "Paused".into();
    json["creations"][&creation]["error"]["code"] = "Throttled".into();
    json["receipts"][&mutation]["intent"]["mutation"] =
        serde_json::json!({ "Archive": { "project": worktree } });
    json["receipts"][&patch]["intent"]["mutation"]["Patch"]["patch"] =
        serde_json::json!({ "Pinned": true });
    json["git"][&action]["intent"]["action"] = serde_json::json!({ "Move": { "to": [47] } });
    json["git"][&reply]["reply"] = "Merged".into();

    open(&json)?;
    let state = load(&json);

    let unknown = |id: &str| id.parse::<OperationId>().expect("operation id");
    assert_eq!(
        state.projects[&ProjectId::from_u128(3)].kind,
        Some(ProjectKind::Unrecognized(u32::MAX))
    );
    assert_eq!(
        state.creations[&unknown(&creation)]
            .error
            .as_ref()
            .map(|error| error.code),
        Some(ErrorCode::Unrecognized(u32::MAX))
    );
    assert!(state.sessions.contains_key(&session(21)));
    for operation in [&mutation, &patch] {
        assert!(!state.receipts.contains_key(&unknown(operation)));
    }
    for operation in [&action, &reply] {
        assert!(!state.git.contains_key(&unknown(operation)));
    }
    assert_eq!(state.receipts.len(), 5);
    assert_eq!(state.git.len(), 3);
    Ok(())
}

#[test]
fn a_parent_of_a_kind_from_a_newer_build_does_not_stop_startup() -> std::io::Result<()> {
    let mut json = fixture();
    json["projects"][ProjectId::from_u128(2).to_string()]["kind"] = "repository".into();
    let state = open(&json)?;
    assert_eq!(
        state.projects[&ProjectId::from_u128(3)].parent_id,
        Some(ProjectId::from_u128(2))
    );
    Ok(())
}

#[test]
fn an_unreadable_catalog_is_moved_aside_and_startup_continues() -> std::io::Result<()> {
    let mut invalid = fixture();
    invalid["version"] = 2.into();
    for contents in [b"damaged {".to_vec(), serde_json::to_vec(&invalid)?] {
        let directory = std::env::temp_dir().join(format!("muxy-catalog-{}", OperationId::new()));
        std::fs::create_dir(&directory)?;
        let path = directory.join("catalog.json");
        std::fs::write(&path, &contents)?;
        let legacy = LegacyImport {
            projects: vec![load(&fixture()).projects[&ProjectId::from_u128(2)].clone()],
            sessions: BTreeMap::new(),
        };
        let catalog = Catalog::open(
            &directory,
            &Archive::memory(),
            legacy,
            std::sync::Arc::default(),
        )?;
        let kept = catalog
            .unreadable()
            .map(|file| std::path::PathBuf::from(file.kept_as.clone()))
            .ok_or_else(|| std::io::Error::other("the unreadable catalog is not reported"))?;
        assert_eq!(std::fs::read(kept)?, contents);
        assert!(path.exists(), "the fresh catalog is saved");
        let page = catalog.page(None, None).expect("wire catalog");
        assert_eq!(page.into_catalog().expect("catalog").projects, []);
        std::fs::remove_dir_all(&directory)?;
    }
    Ok(())
}

#[test]
fn a_catalog_that_cannot_be_read_at_all_stops_startup_and_stays_in_place() -> std::io::Result<()> {
    let directory = std::env::temp_dir().join(format!("muxy-catalog-{}", OperationId::new()));
    let path = directory.join("catalog.json");
    std::fs::create_dir_all(&path)?;
    let opened = Catalog::open(
        &directory,
        &Archive::memory(),
        LegacyImport::default(),
        std::sync::Arc::default(),
    );
    assert!(opened.is_err());
    assert!(path.is_dir());
    assert_eq!(std::fs::read_dir(&directory)?.count(), 1);
    std::fs::remove_dir_all(&directory)
}

#[test]
fn session_names_are_listed_saved_and_cleared() -> Result<(), crate::ServerError> {
    let catalog = Catalog::from_state(sample(), None, std::sync::Arc::default());
    let named = session(21);
    let project = catalog.lock().sessions[&named].info.project;
    let name = |catalog: &Catalog| {
        catalog.list_project(project, None, None).map(|page| {
            page.sessions
                .into_iter()
                .find(|listed| listed.info.id == named)
                .and_then(|listed| listed.name)
        })
    };

    catalog.set_session_name(named, Some("API server".into()), None)?;
    assert_eq!(name(&catalog)?, Some("API server".into()));
    let json = saved(&catalog.lock());
    assert_eq!(json["sessions"]["21"]["name"], "API server");
    assert_eq!(
        load(&json).sessions[&named].name.as_deref(),
        Some("API server")
    );

    let revision = catalog.revision();
    catalog.set_session_name(named, Some("API server".into()), None)?;
    assert_eq!(
        catalog.revision(),
        revision,
        "an unchanged name is not a change"
    );

    catalog.set_session_name(named, Some("Worker".into()), None)?;
    catalog.set_session_name(named, None, Some("API server"))?;
    assert_eq!(
        name(&catalog)?,
        Some("Worker".into()),
        "clearing an older name keeps the one given since"
    );

    catalog.set_session_name(named, None, Some("Worker"))?;
    assert_eq!(name(&catalog)?, None);
    assert!(
        saved(&catalog.lock())["sessions"]["21"]
            .get("name")
            .is_none()
    );

    let unknown = catalog.set_session_name(session(99), Some("gone".into()), None);
    assert_eq!(
        unknown.map_err(|error| error.to_reply().code),
        Err(ErrorCode::UnknownSession)
    );
    Ok(())
}

#[test]
fn a_saved_session_name_that_is_not_valid_is_dropped() {
    let mut json = fixture();
    json["sessions"]["21"]["name"] = "two\nlines".into();
    json["sessions"]["22"]["name"] = "kept".into();
    let state = load(&json);
    assert_eq!(state.sessions[&session(21)].name, None);
    assert_eq!(state.sessions[&session(22)].name.as_deref(), Some("kept"));
}

#[test]
fn last_tab_removal_keeps_running_sessions_in_worktrees_and_can_retry_with_a_new_intent() {
    let catalog = Catalog::from_state(sample(), None, std::sync::Arc::default());
    let first = ProjectId::from_u128(1);
    let parent = ProjectId::from_u128(2);
    let child = ProjectId::from_u128(3);
    let missing = ProjectId::from_u128(99);
    let missing_error = catalog
        .begin_mutation(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::DeleteIfIdle(missing),
        })
        .unwrap_err();
    assert_eq!(missing_error.code(), ErrorCode::UnknownProject);
    assert_eq!(
        catalog.begin_mutation(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::DeleteIfIdle(first),
        }),
        Ok(false)
    );
    for id in catalog.owned(first) {
        catalog.finish_discard(id).unwrap();
    }
    catalog.finish_deletions().unwrap();
    assert!(!catalog.lock().projects.contains_key(&first));
    let request = || ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::DeleteIfIdle(parent),
    };
    let refused = request();
    assert!(catalog.begin_mutation(&refused).is_err());
    assert_eq!(catalog.deleting(), []);
    assert!(catalog.owned(child).contains(&session(21)));
    for id in [20, 21] {
        catalog
            .set_status(session(id), SessionStatus::Ended)
            .unwrap();
    }
    assert!(catalog.begin_mutation(&refused).is_err());
    let accepted = request();
    assert_eq!(catalog.begin_mutation(&accepted), Ok(false));
    assert_eq!(catalog.deleting(), vec![parent, child]);
    for id in catalog.owned(child) {
        catalog.finish_discard(id).unwrap();
    }
    catalog.finish_deletions().unwrap();
    assert_eq!(catalog.begin_mutation(&accepted), Ok(true));
    assert!(!catalog.lock().projects.contains_key(&parent));
}

#[test]
fn last_tab_removal_treats_unpersisted_pending_exits_as_ended() {
    let dir = std::env::temp_dir().join(format!("muxy-catalog-{}", OperationId::new()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog.json");
    let catalog = std::sync::Arc::new(Catalog::from_state(
        sample(),
        Some(path.clone()),
        std::sync::Arc::default(),
    ));
    let parent = ProjectId::from_u128(2);
    let child = ProjectId::from_u128(3);
    catalog
        .set_status(session(20), SessionStatus::Ended)
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, b"blocked").unwrap();
    catalog.record_exit(session(21), SessionStatus::Ended);
    assert_eq!(
        catalog.lock().sessions[&session(21)].status,
        SessionStatus::Live
    );
    std::fs::remove_file(&dir).unwrap();
    std::fs::create_dir(&dir).unwrap();
    let accepted = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::DeleteIfIdle(parent),
    };
    assert_eq!(catalog.begin_mutation(&accepted), Ok(false));
    assert_eq!(catalog.deleting(), vec![parent, child]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn project_deletion_stays_pending_until_child_sessions_are_discarded() {
    let catalog = Catalog::from_state(sample(), None, std::sync::Arc::default());
    let parent = ProjectId::from_u128(2);
    let child = ProjectId::from_u128(3);
    let delete = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Delete(parent),
    };
    assert_eq!(catalog.begin_mutation(&delete), Ok(false));
    assert_eq!(catalog.begin_mutation(&delete), Ok(false));
    assert_eq!(catalog.deleting(), vec![parent, child]);

    let patch = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Patch {
            project: child,
            patch: ProjectPatch::Name("Changed".into()),
        },
    };
    assert_eq!(
        catalog.begin_mutation(&patch).unwrap_err().code(),
        ErrorCode::UnknownProject
    );
    let mut sibling = catalog.lock().projects[&child].clone();
    sibling.id = ProjectId::new();
    sibling.directory = ServerPath::from(crate::test_support::folder());
    let create = ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Create(sibling.clone()),
    };
    assert_eq!(
        catalog.begin_mutation(&create).unwrap_err().code(),
        ErrorCode::UnknownProject
    );
    assert!(!catalog.lock().projects.contains_key(&sibling.id));
    assert_eq!(
        catalog.finish_deletions().unwrap_err().message(),
        "project still owns session content"
    );
    assert!(catalog.lock().projects.contains_key(&parent));
    assert!(catalog.lock().projects.contains_key(&child));
    assert_eq!(catalog.begin_mutation(&delete), Ok(false));

    for owned in catalog.owned(child) {
        catalog.finish_discard(owned).unwrap();
    }
    catalog.finish_deletions().unwrap();
    assert!(!catalog.lock().projects.contains_key(&parent));
    assert!(!catalog.lock().projects.contains_key(&child));
    assert_eq!(catalog.deleting(), []);
    assert_eq!(catalog.begin_mutation(&delete), Ok(true));
}

#[test]
fn a_session_moves_only_to_a_project_that_stays_and_never_while_discarded() {
    let mut state = State::fresh(std::path::Path::new("/home/muxy"));
    let project = |id: u128| ProjectDescriptor {
        id: ProjectId::from_u128(id),
        home: false,
        directory: ServerPath::from("/home/muxy/app"),
        name: "App".into(),
        icon: None,
        logo: None,
        color: "#30a46c".into(),
        kind: None,
        parent_id: None,
        hidden: false,
    };
    let (origin, app, leaving) = (project(1), project(2), project(3));
    let home = origin.id;
    state.projects.insert(origin.id, origin);
    state.projects.insert(app.id, app.clone());
    state.projects.insert(leaving.id, leaving.clone());
    state.deleting.insert(leaving.id);
    for id in [1, 2] {
        state.sessions.insert(
            session(id),
            Membership {
                info: SessionInfo {
                    id: session(id),
                    project: home,
                    directory: ServerPath::from("/home/muxy"),
                },
                status: SessionStatus::Ended,
                ended_at: None,
                name: None,
            },
        );
    }
    state.discarding.insert(session(2));
    let catalog = Catalog::from_state(state, None, std::sync::Arc::default());
    let revision = catalog.revision();
    let code = |result: Result<bool, crate::ServerError>| result.map_err(|error| error.code());

    assert_eq!(
        code(catalog.move_session(session(1), leaving.id)),
        Err(ErrorCode::UnknownProject)
    );
    assert_eq!(
        code(catalog.move_session(session(1), ProjectId::from_u128(9))),
        Err(ErrorCode::UnknownProject)
    );
    assert_eq!(
        code(catalog.move_session(session(2), app.id)),
        Err(ErrorCode::UnknownSession)
    );
    assert_eq!(
        code(catalog.move_session(session(3), app.id)),
        Err(ErrorCode::UnknownSession)
    );
    assert_eq!(code(catalog.move_session(session(1), home)), Ok(false));
    assert_eq!(catalog.revision(), revision);

    assert_eq!(code(catalog.move_session(session(1), app.id)), Ok(true));
    assert!(catalog.revision() > revision);
    assert_eq!(catalog.owned(app.id), vec![session(1)]);
    assert_eq!(catalog.owned(home), vec![session(2)]);
    assert_eq!(
        catalog
            .list_project(app.id, None, None)
            .map(|page| page.sessions.len()),
        Ok(1)
    );
}

#[test]
fn projects_move_to_new_folders_together_or_not_at_all() {
    let catalog = Catalog::from_state(sample(), None, std::sync::Arc::default());
    let home = ProjectId::from_u128(1);
    let parent = ProjectId::from_u128(2);
    let worktree = ProjectId::from_u128(3);
    let target = crate::test_support::folder().join(format!("moved-{}", ProjectId::new()));
    std::fs::create_dir(&target).unwrap();
    let moved = ServerPath::from(target.clone());
    let directory = |id: ProjectId| catalog.lock().projects[&id].directory.clone();
    let before = (directory(parent), directory(worktree), directory(home));

    let missing = ServerPath::from("/no/such/folder");
    assert_eq!(
        catalog
            .set_project_directories(&[(parent, moved.clone()), (worktree, missing)])
            .unwrap_err()
            .code(),
        ErrorCode::BadPath
    );
    assert_eq!(
        catalog
            .set_project_directories(&[(parent, moved.clone()), (ProjectId::new(), moved.clone())])
            .unwrap_err()
            .code(),
        ErrorCode::UnknownProject
    );
    assert_eq!(
        (directory(parent), directory(worktree), directory(home)),
        before
    );

    let revision = catalog.revision();
    catalog
        .set_project_directories(&[
            (parent, moved.clone()),
            (worktree, moved.clone()),
            (home, moved.clone()),
        ])
        .unwrap();
    assert_eq!(
        (directory(parent), directory(worktree), directory(home)),
        (moved.clone(), moved.clone(), moved)
    );
    assert!(catalog.revision() > revision);
    let _ = std::fs::remove_dir(&target);
}

#[test]
fn the_untouched_home_project_keeps_a_folder_it_was_pointed_at() {
    let catalog = Catalog::from_state(
        State::fresh(std::path::Path::new("/tmp")),
        None,
        std::sync::Arc::default(),
    );
    let home = catalog.lock().home;
    assert!(catalog.lock().home_placeholder);
    let target = crate::test_support::folder().join(format!("home-{}", ProjectId::new()));
    std::fs::create_dir(&target).unwrap();
    let moved = ServerPath::from(target.clone());

    catalog
        .set_project_directories(&[(home, moved.clone())])
        .unwrap();
    catalog
        .begin_mutation(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::Patch {
                project: home,
                patch: ProjectPatch::Name("Base".into()),
            },
        })
        .unwrap();
    assert_eq!(catalog.lock().projects[&home].directory, moved);
    let _ = std::fs::remove_dir(&target);
}

#[test]
fn a_project_being_deleted_cannot_be_pointed_at_a_new_folder() {
    let catalog = Catalog::from_state(sample(), None, std::sync::Arc::default());
    let parent = ProjectId::from_u128(2);
    catalog
        .begin_mutation(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::Delete(parent),
        })
        .unwrap();
    let moved = ServerPath::from(crate::test_support::folder());
    assert_eq!(
        catalog
            .set_project_directories(&[(parent, moved)])
            .unwrap_err()
            .code(),
        ErrorCode::UnknownProject
    );
}
