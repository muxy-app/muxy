#![allow(
    clippy::unwrap_used,
    reason = "Test fixtures and assertions fail immediately"
)]

use super::*;
use crate::connection::Connection;
use crate::git::tests::Repository;
use muxy_protocol::{
    GitAction, GitReply, GitRequest, ProjectIntent, ProjectKind, ProjectMutation, ServerPath,
    SessionId, SessionInfo, SessionStatus, WorktreeAction, WorktreeIntent,
};
use std::sync::mpsc;

struct Setup {
    repository: Repository,
    registry: Arc<Registry>,
    project: ProjectId,
}

impl Setup {
    fn new() -> Self {
        Self::with(memory())
    }

    fn with(registry: Registry) -> Self {
        let repository = Repository::new();
        let project = add_project(&registry, &repository.path);
        Self {
            repository,
            registry: Arc::new(registry),
            project,
        }
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.repository.path.join("trees").join(name)
    }

    fn git(&self, arguments: &[&str]) {
        run(&self.repository.path, arguments).unwrap();
    }

    fn add(&self, name: &str) -> PathBuf {
        let folder = self.folder(name);
        self.git(&[
            "worktree",
            "add",
            "-b",
            name,
            "--",
            folder.to_str().unwrap(),
        ]);
        folder
    }

    fn add_registered(&self, name: &str) -> (PathBuf, ProjectId) {
        let folder = self.add(name);
        self.round();
        self.round();
        let project = self.child(&folder).unwrap().id;
        (folder, project)
    }

    fn round(&self) {
        assert!(
            self.registry
                .git
                .sync
                .round(&Arc::downgrade(&self.registry))
        );
        until(|| self.registry.git.sync.lock().checking.is_empty());
    }

    fn children(&self) -> Vec<ProjectDescriptor> {
        children(&self.registry, self.project)
    }

    fn child_ids(&self) -> Vec<ProjectId> {
        self.children().into_iter().map(|child| child.id).collect()
    }

    fn child(&self, folder: &Path) -> Option<ProjectDescriptor> {
        self.children()
            .into_iter()
            .find(|child| path_eq(child.directory.as_path(), folder))
    }

    fn worktree(&self, action: WorktreeAction) -> Result<GitReply> {
        self.registry.git(&GitRequest {
            project: self.project,
            action: GitAction::Worktree(WorktreeIntent {
                operation: OperationId::new(),
                action,
                options: None,
            }),
        })
    }

    fn failed(&self) -> bool {
        self.registry.git.sync.lock().memories[&self.project]
            .failure
            .is_some()
    }

    fn connect(&self) -> Arc<Connection> {
        let connection = Arc::new(Connection::new(Arc::clone(&self.registry.notifier)));
        self.registry.notifier.register(&connection);
        connection
    }
}

fn memory() -> Registry {
    Registry::new(crate::ServerSettings::default(), mpsc::channel().0)
}

fn add_project(registry: &Registry, folder: &Path) -> ProjectId {
    let project = ProjectDescriptor::new(ServerPath::from(folder), []);
    let id = project.id;
    create(registry, project).unwrap();
    id
}

fn create(registry: &Registry, project: ProjectDescriptor) -> Result<u64> {
    registry.mutate_project(&ProjectIntent {
        operation: OperationId::new(),
        mutation: ProjectMutation::Create(project),
    })
}

fn children(registry: &Registry, project: ProjectId) -> Vec<ProjectDescriptor> {
    let page = registry.read_catalog(None, None).unwrap();
    page.projects
        .into_iter()
        .filter(|child| child.parent_id == Some(project))
        .collect()
}

struct Finish<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

fn until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

fn remove(folder: &Path) {
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_running_server_follows_worktrees_added_and_removed_with_git() {
    let setup = Setup::new();
    setup.registry.start_worktree_sync();
    let folder = setup.add("feature");
    until(|| setup.child(&folder).is_some());
    let child = setup.child(&folder).unwrap();
    assert_eq!(child.name, "feature");
    assert_eq!(child.kind, Some(ProjectKind::Worktree));
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    until(|| setup.children().is_empty());
}

#[test]
fn only_usable_linked_worktrees_are_registered() {
    let setup = Setup::new();
    let detached = setup.folder("detached");
    setup.git(&["worktree", "add", "--detach", detached.to_str().unwrap()]);
    let deleted = setup.add("deleted");
    let locked = setup.add("locked");
    setup.git(&["worktree", "lock", locked.to_str().unwrap()]);
    let link = fs::read(deleted.join(".git")).unwrap();
    fs::remove_file(deleted.join(".git")).unwrap();
    let linked = add_project(&setup.registry, &locked);
    let names = |project| {
        let mut names: Vec<_> = children(&setup.registry, project)
            .into_iter()
            .map(|child| child.name)
            .collect();
        names.sort_unstable();
        names
    };
    setup.round();
    assert_eq!(names(setup.project), ["detached", "locked"]);
    assert_eq!(names(linked), ["detached"]);

    setup.round();
    fs::write(deleted.join(".git"), link).unwrap();
    setup.round();
    assert_eq!(names(setup.project), ["deleted", "detached", "locked"]);
    assert_eq!(names(linked), ["deleted", "detached"]);
}

#[test]
fn a_deleted_folder_goes_once_git_or_its_containing_folder_confirms_it() {
    let setup = Setup::new();
    let (deleted, _) = setup.add_registered("deleted");
    remove(&deleted);
    setup.round();
    assert!(setup.child(&deleted).is_none());

    let (offline, _) = setup.add_registered("offline");
    remove(&offline);
    *setup.registry.git.sync.lock() = State::default();
    setup.round();
    assert!(setup.child(&offline).is_none(), "deleted between two runs");

    let (unmounted, _) = setup.add_registered("unmounted");
    remove(unmounted.parent().unwrap());
    *setup.registry.git.sync.lock() = State::default();
    setup.round();
    assert!(setup.child(&unmounted).is_some());
    setup.git(&["worktree", "prune"]);
    setup.round();
    assert!(setup.child(&unmounted).is_none());
}

#[test]
fn a_folder_that_left_with_its_disk_stays_until_it_is_deleted() {
    let setup = Setup::new();
    let (folder, project) = setup.add_registered("feature");
    let aside = folder.with_file_name("aside");
    fs::rename(&folder, &aside).unwrap();
    let other_disk = setup.registry.git.sync.lock().devices[&project].wrapping_add(1);
    setup
        .registry
        .git
        .sync
        .lock()
        .devices
        .insert(project, other_disk);
    setup.round();
    assert!(setup.child(&folder).is_some());
    fs::rename(&aside, &folder).unwrap();
    setup.round();
    remove(&folder);
    setup.round();
    assert!(setup.child(&folder).is_none());
}

#[test]
fn a_locked_worktree_stays_until_it_is_unlocked() {
    let setup = Setup::new();
    let (folder, _) = setup.add_registered("feature");
    setup.git(&["worktree", "lock", folder.to_str().unwrap()]);
    remove(&folder);
    setup.round();
    assert!(setup.child(&folder).is_some());
    setup.git(&["worktree", "unlock", folder.to_str().unwrap()]);
    setup.round();
    assert!(setup.child(&folder).is_none());
}

#[test]
fn a_worktree_with_terminals_stays_until_they_are_discarded() {
    let setup = Setup::new();
    let (folder, project) = setup.add_registered("feature");
    let info = SessionInfo {
        id: SessionId::new(1).unwrap(),
        project,
        directory: ServerPath::from(folder.as_path()),
    };
    let catalog = &setup.registry.catalog;
    catalog.reserve(OperationId::new(), &info).unwrap();
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    for status in [SessionStatus::Live, SessionStatus::Ended] {
        catalog.set_status(info.id, status).unwrap();
        setup.round();
        assert!(setup.child(&folder).is_some(), "{status:?}");
    }
    catalog.finish_discard(info.id).unwrap();
    setup.round();
    assert!(setup.child(&folder).is_none());
}

fn persistent(profile: &Path) -> Registry {
    Registry::persistent(crate::ServerSettings::default(), mpsc::channel().0, profile).unwrap()
}

#[test]
fn a_connected_apps_tabs_stay_saved_however_long_ago_it_reported_them() {
    let profile = std::env::temp_dir().join(format!("muxy-sync-{}", OperationId::new()));
    let mut setup = Setup::with(persistent(&profile));
    let (folder, project) = setup.add_registered("feature");
    let desktop = setup.connect();
    desktop.report_worktree_tabs(OperationId::new(), BTreeSet::from([project]));
    setup.registry.git.sync.lock().tabs_saved = None;
    setup.round();
    setup.registry = Arc::new(memory());
    setup.registry = Arc::new(persistent(&profile));
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup.round();
    setup.round();
    assert!(setup.child(&folder).is_some());
    remove(&profile);
}

#[test]
fn a_worktree_with_tabs_stays_while_its_app_is_closed_and_after_a_restart() {
    let profile = std::env::temp_dir().join(format!("muxy-sync-{}", OperationId::new()));
    let open = || persistent(&profile);
    let mut setup = Setup::with(open());
    let (folder, project) = setup.add_registered("feature");
    let app = OperationId::new();
    let desktop = setup.connect();
    desktop.identify(ClientKind::Desktop);
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup.round();
    assert!(setup.child(&folder).is_some(), "the app has not reported");
    setup
        .registry
        .report_worktree_tabs(&desktop, app, &BTreeSet::from([project]))
        .unwrap();
    setup.round();
    assert!(setup.child(&folder).is_some(), "the app has a tab");
    desktop.close();
    setup.registry.connection_closed(&desktop);
    setup.registry = Arc::new(memory());
    setup.registry = Arc::new(open());
    setup.round();
    assert!(setup.child(&folder).is_some(), "the closed app has a tab");
    let desktop = setup.connect();
    desktop.identify(ClientKind::Desktop);
    setup
        .registry
        .report_worktree_tabs(&desktop, app, &BTreeSet::new())
        .unwrap();
    setup.round();
    assert!(setup.child(&folder).is_none());
    remove(&profile);
}

#[test]
fn a_hidden_worktree_keeps_its_identity_and_stays_hidden_through_rounds_and_a_restart() {
    let profile = std::env::temp_dir().join(format!("muxy-sync-{}", OperationId::new()));
    let mut setup = Setup::with(persistent(&profile));
    let (folder, project) = setup.add_registered("feature");
    setup.registry.set_worktree_hidden(project, true).unwrap();
    setup.registry = Arc::new(memory());
    setup.registry = Arc::new(persistent(&profile));
    setup.round();
    setup.add_registered("other");
    let child = setup.child(&folder).unwrap();
    assert_eq!((child.id, child.hidden), (project, true));
    assert_eq!(setup.children().len(), 2);
    assert_eq!(
        setup.worktree(WorktreeAction::Register {
            project: ProjectId::new(),
            directory: ServerPath::from(folder.as_path()),
        }),
        Ok(GitReply::Project(child))
    );
    setup.registry.set_worktree_hidden(project, false).unwrap();
    let child = setup.child(&folder).unwrap();
    assert_eq!((child.id, child.hidden), (project, false));
    remove(&profile);
}

#[test]
fn a_hidden_worktree_removed_with_git_goes_and_comes_back_shown_under_a_new_identity() {
    let setup = Setup::new();
    let (folder, project) = setup.add_registered("feature");
    setup.registry.set_worktree_hidden(project, true).unwrap();
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup.round();
    assert!(setup.child(&folder).is_none());
    setup.git(&["worktree", "add", folder.to_str().unwrap(), "feature"]);
    setup.round();
    setup.round();
    let child = setup.child(&folder).unwrap();
    assert!(child.id != project && !child.hidden);
}

#[test]
fn a_hidden_worktree_that_is_gone_but_used_stays_hidden_until_it_exists_again() {
    let setup = Setup::new();
    let (folder, project) = setup.add_registered("feature");
    let desktop = setup.connect();
    setup
        .registry
        .report_worktree_tabs(&desktop, OperationId::new(), &BTreeSet::from([project]))
        .unwrap();
    setup.registry.set_worktree_hidden(project, true).unwrap();
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup.round();
    assert!(setup.registry.set_worktree_hidden(project, false).is_err());
    fs::create_dir_all(&folder).unwrap();
    assert!(
        setup.registry.set_worktree_hidden(project, false).is_err(),
        "a plain folder is not the worktree"
    );
    assert!(setup.child(&folder).unwrap().hidden);
    fs::remove_dir(&folder).unwrap();
    setup.git(&["worktree", "add", folder.to_str().unwrap(), "feature"]);
    setup.round();
    let child = setup.child(&folder).unwrap();
    assert_eq!((child.id, child.hidden), (project, true));
    setup.registry.set_worktree_hidden(project, false).unwrap();
    assert!(!setup.child(&folder).unwrap().hidden);
}

#[test]
fn only_worktrees_can_be_hidden() {
    let setup = Setup::new();
    assert!(
        setup
            .registry
            .set_worktree_hidden(setup.project, true)
            .is_err()
    );
    let hidden = ProjectDescriptor {
        hidden: true,
        ..ProjectDescriptor::new(ServerPath::from(std::env::temp_dir()), [])
    };
    assert!(create(&setup.registry, hidden).is_err());
    let page = setup.registry.read_catalog(None, None).unwrap();
    assert!(page.projects.iter().all(|project| !project.hidden));
}

#[test]
fn a_worktree_restored_from_a_backup_is_hidden_if_the_backup_or_the_server_hid_it() {
    for (saved, registered) in [(true, false), (false, true)] {
        let setup = Setup::new();
        let (_, project) = setup.add_registered("feature");
        let mut restored = setup.children().remove(0);
        restored.id = ProjectId::new();
        restored.hidden = saved;
        setup
            .registry
            .set_worktree_hidden(project, registered)
            .unwrap();
        create(&setup.registry, restored.clone()).unwrap();
        restored.hidden = true;
        assert_eq!(setup.children(), [restored]);
    }
}

#[test]
fn a_reconnected_app_keeps_its_newest_tabs_whichever_connection_closes_last() {
    for closes_last in 0..2 {
        let setup = Setup::new();
        let (folder, project) = setup.add_registered("feature");
        let app = OperationId::new();
        let mut connections = [setup.connect(), setup.connect()];
        for (connection, tabs) in connections.iter().zip([None, Some(project)]) {
            setup
                .registry
                .report_worktree_tabs(connection, app, &tabs.into_iter().collect())
                .unwrap();
        }
        connections.rotate_left(closes_last);
        for connection in &connections {
            connection.close();
            setup.registry.connection_closed(connection);
        }
        setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
        setup.round();
        assert!(setup.child(&folder).is_some());
    }
}

#[test]
fn nothing_changes_while_git_or_its_records_cannot_be_read() {
    let setup = Setup::new();
    let (folder, _) = setup.add_registered("feature");
    let git = setup.repository.path.join(".git");
    let (records, aside) = (git.join("worktrees"), git.join("aside"));
    remove(&folder);
    fs::rename(&records, &aside).unwrap();
    fs::write(&records, "").unwrap();
    setup.round();
    assert!(setup.child(&folder).is_some());
    assert!(setup.failed());
    fs::remove_file(&records).unwrap();
    fs::rename(&aside, &records).unwrap();

    let (head, moved) = (git.join("HEAD"), git.join("HEAD.aside"));
    fs::rename(&head, &moved).unwrap();
    setup.round();
    assert!(setup.child(&folder).is_some());
    fs::rename(&moved, &head).unwrap();

    let project = setup.repository.path.with_extension("moved");
    fs::rename(&setup.repository.path, &project).unwrap();
    setup.round();
    assert!(setup.child(&folder).is_some());
    fs::rename(&project, &setup.repository.path).unwrap();
    setup.round();
    assert!(setup.child(&folder).is_none());
}

#[test]
fn git_only_runs_after_a_change_and_a_failure_waits() {
    let setup = Setup::new();
    setup.add_registered("feature");
    setup.round();
    let revision = setup.registry.catalog_revision();
    let head = setup.repository.path.join(".git/HEAD");
    let moved = head.with_extension("aside");
    fs::rename(&head, &moved).unwrap();
    setup.round();
    assert!(!setup.failed(), "Git ran although nothing changed");
    fs::create_dir(setup.repository.path.join(".git/worktrees/other")).unwrap();
    setup.round();
    assert!(setup.failed());
    fs::rename(&moved, &head).unwrap();
    setup.round();
    assert!(setup.failed(), "Git ran again before the wait was over");
    assert_eq!(setup.registry.catalog_revision(), revision);
}

#[test]
fn worktrees_created_in_muxy_and_with_git_at_once_are_each_registered_once() {
    let setup = Setup::new();
    let mut expected = Vec::new();
    let done = std::sync::atomic::AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Acquire) {
                setup.round();
            }
        });
        let _finish = Finish(&done);
        for index in 0..4 {
            let folder = setup.folder(&format!("muxy-{index}"));
            let reply = setup.worktree(WorktreeAction::Create {
                project: ProjectId::new(),
                directory: ServerPath::from(folder.as_path()),
                branch: format!("muxy-{index}"),
                base: Some("main".into()),
            });
            assert!(matches!(reply, Ok(GitReply::Project(_))), "{reply:?}");
            expected.push(folder);
            expected.push(setup.add(&format!("git-{index}")));
        }
    });
    setup.round();
    let mut folders: Vec<_> = setup
        .children()
        .into_iter()
        .map(|child| child.directory.as_path().to_path_buf())
        .collect();
    folders.sort_unstable();
    expected.sort_unstable();
    assert_eq!(folders, expected);
}

#[test]
fn a_project_that_is_a_linked_worktree_follows_its_whole_repository() {
    let setup = Setup::new();
    let linked = add_project(&setup.registry, &setup.add("linked"));
    setup.round();
    setup.round();
    let folder = setup.add("feature");
    setup.round();
    let [child] = children(&setup.registry, linked).try_into().unwrap();
    assert!(path_eq(child.directory.as_path(), &folder));
}

#[test]
fn a_change_made_while_git_was_listing_wins_over_the_sync() {
    let setup = Setup::new();
    let folder = setup.add("feature");
    let registry = &setup.registry;
    let root = registry.worktree_root(setup.project).unwrap();
    let listed = read::worktrees(&setup.repository.path).unwrap();
    let plan = registry.git.sync.plan(&root, &listed).unwrap();
    assert_eq!(plan.added.len(), 1);
    let busy = registry.git.operations.reserve(vec![setup.project], None);
    assert!(!registry.apply_worktree_plan(&root, &plan).unwrap());
    assert_eq!(setup.children(), []);
    drop(busy);
    let registered = setup.worktree(WorktreeAction::Register {
        project: ProjectId::new(),
        directory: ServerPath::from(folder.as_path()),
    });
    assert!(registered.is_ok());
    assert!(!registry.apply_worktree_plan(&root, &plan).unwrap());
    assert_eq!(setup.children().len(), 1);
}

#[test]
fn an_interrupted_registration_is_left_to_finish_under_its_own_identity() {
    let setup = Setup::new();
    let folder = setup.add("feature");
    let project = ProjectId::new();
    let intent = WorktreeIntent {
        operation: OperationId::new(),
        action: WorktreeAction::Register {
            project,
            directory: ServerPath::from(folder.as_path()),
        },
        options: None,
    };
    let catalog = &setup.registry.catalog;
    let parent = catalog.project(setup.project).unwrap();
    let receipt = setup
        .registry
        .prepare_worktree_receipt(setup.project, &intent, &parent)
        .unwrap();
    let root = setup.registry.worktree_root(setup.project).unwrap();
    let listed = read::worktrees(&setup.repository.path).unwrap();
    let earlier = setup.registry.git.sync.plan(&root, &listed).unwrap();
    catalog.save_git(receipt).unwrap();
    setup.round();
    assert!(!setup.registry.apply_worktree_plan(&root, &earlier).unwrap());
    assert_eq!(setup.children(), []);
    setup.registry.resume_git();
    setup.round();
    let registered: Vec<_> = setup.children().iter().map(|child| child.id).collect();
    assert_eq!(registered, [project]);
}

#[test]
fn an_older_app_that_also_syncs_finds_every_worktree_registered() {
    let setup = Setup::new();
    let folder = setup.add("feature");
    let GitReply::Worktrees(listed) = setup
        .registry
        .git(&GitRequest {
            project: setup.project,
            action: GitAction::Worktrees,
        })
        .unwrap()
    else {
        unreachable!();
    };
    let child = setup.child(&folder).unwrap();
    assert_eq!(listed[1].registered, Some(child.id));
    let late = setup.worktree(WorktreeAction::Register {
        project: ProjectId::new(),
        directory: ServerPath::from(folder.as_path()),
    });
    assert_eq!(late.unwrap(), GitReply::Project(child.clone()));
    assert_eq!(setup.children().len(), 1);

    let updated = setup.connect();
    setup
        .registry
        .report_worktree_tabs(&updated, OperationId::new(), &BTreeSet::from([child.id]))
        .unwrap();
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup
        .registry
        .mutate_project(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::PruneWorktree(child.id),
        })
        .unwrap();
    assert!(setup.child(&folder).is_some(), "another app has a tab");
}

#[test]
fn a_tab_reported_before_its_worktree_is_registered_keeps_it_from_an_older_app() {
    let setup = Setup::new();
    let (folder, project) = (setup.add("feature"), ProjectId::new());
    let desktop = setup.connect();
    setup
        .registry
        .report_worktree_tabs(&desktop, OperationId::new(), &BTreeSet::from([project]))
        .unwrap();
    let registered = setup.worktree(WorktreeAction::Register {
        project,
        directory: ServerPath::from(folder.as_path()),
    });
    assert!(registered.is_ok());
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup
        .registry
        .mutate_project(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::PruneWorktree(project),
        })
        .unwrap();
    assert!(setup.child(&folder).is_some());
}

#[test]
fn a_registration_survives_a_restore_that_fails_or_might_drop_an_older_apps_tabs() {
    let setup = Setup::new();
    let other = add_project(&setup.registry, &std::env::temp_dir());
    setup.add_registered("feature");
    let registered = setup.children();
    let restored = |id| ProjectDescriptor {
        id,
        ..registered[0].clone()
    };
    assert!(create(&setup.registry, restored(other)).is_err());
    assert_eq!(setup.children(), registered);

    let older = setup.connect();
    older.identify(ClientKind::Desktop);
    assert!(create(&setup.registry, restored(ProjectId::new())).is_err());
    assert_eq!(setup.children(), registered);
}

#[test]
fn registering_while_the_sync_adds_the_same_worktree_returns_its_project() {
    let setup = Setup::new();
    let folder = setup.add("feature");
    let registry = &setup.registry;
    let root = registry.worktree_root(setup.project).unwrap();
    let listed = read::worktrees(&setup.repository.path).unwrap();
    let plan = registry.git.sync.plan(&root, &listed).unwrap();
    let lock = registry.git.lock_for(&setup.repository.path).unwrap();
    let registered = thread::scope(|scope| {
        let operation = registry.session_operation();
        let registering = scope.spawn(|| {
            setup.worktree(WorktreeAction::Register {
                project: ProjectId::new(),
                directory: ServerPath::from(folder.as_path()),
            })
        });
        until(|| lock.try_read().is_err());
        thread::sleep(Duration::from_millis(100));
        let open = HashSet::new();
        let added = registry
            .catalog
            .sync_worktrees(&root, &plan.added, &[], Some(&open));
        assert!(added.unwrap());
        drop(operation);
        registering.join().unwrap()
    });
    assert_eq!(
        registered.unwrap(),
        GitReply::Project(plan.added[0].clone())
    );
    assert_eq!(setup.children().len(), 1);
}

#[test]
fn a_restored_project_takes_over_its_unused_registration_and_keeps_its_tabs() {
    let setup = Setup::new();
    let (folder, registered) = setup.add_registered("feature");
    let mut restored = setup.children().remove(0);
    restored.id = ProjectId::new();
    let (desktop, app) = (setup.connect(), OperationId::new());
    let report = |tabs: BTreeSet<ProjectId>| {
        setup
            .registry
            .report_worktree_tabs(&desktop, app, &tabs)
            .unwrap();
    };
    report(BTreeSet::from([registered]));
    assert!(create(&setup.registry, restored.clone()).is_err());
    report(BTreeSet::from([restored.id]));
    create(&setup.registry, restored.clone()).unwrap();
    assert_eq!(setup.children(), [restored]);

    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    setup.round();
    assert!(setup.child(&folder).is_some(), "the app has a tab");
    desktop.close();
    setup.registry.connection_closed(&desktop);
    setup.round();
    assert!(setup.child(&folder).is_some(), "the closed app has a tab");
}

#[test]
fn a_stopping_server_leaves_the_catalog_alone() {
    let setup = Setup::new();
    setup.add("feature");
    let sync = &setup.registry.git.sync;
    sync.begin(setup.registry.worktree_roots().unwrap());
    let checks: Vec<_> = std::iter::from_fn(|| sync.next()).collect();
    setup.registry.shutdown();
    for mut check in checks {
        check.run(&Arc::downgrade(&setup.registry));
    }
    assert_eq!(setup.children(), []);
    assert!(!sync.round(&Arc::downgrade(&setup.registry)));
}

#[cfg(unix)]
#[test]
fn an_unreachable_project_delays_neither_the_others_nor_clients() {
    let setup = Setup::new();
    let unreachable: Vec<_> = (0..3)
        .map(|index| {
            let folder = setup.repository.path.join(format!("unreachable-{index}"));
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join(".git"), "gitdir: .").unwrap();
            let pipe = folder.join("commondir");
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(&pipe)
                    .status()
                    .unwrap()
                    .success()
            );
            add_project(&setup.registry, &folder);
            pipe
        })
        .collect();
    let folder = setup.add("feature");
    let sync = &setup.registry.git.sync;
    let round = || {
        let (sync, registry) = (Arc::clone(sync), Arc::downgrade(&setup.registry));
        thread::spawn(move || sync.round(&registry));
    };
    round();
    until(|| setup.child(&folder).is_some());
    until(|| sync.lock().checking.len() == unreachable.len());
    add_project(&setup.registry, &setup.repository.path);
    setup.git(&["worktree", "remove", "--", folder.to_str().unwrap()]);
    round();
    until(|| setup.child(&folder).is_none());
    for pipe in unreachable {
        fs::remove_file(pipe.with_file_name(".git")).unwrap();
        fs::write(pipe, "").unwrap();
    }
    until(|| sync.lock().checking.is_empty());
}

fn moved_to(folder: &Path, name: &str) -> PathBuf {
    let parent = std::env::temp_dir().join(format!("muxy-move-{}", OperationId::new()));
    fs::create_dir(&parent).unwrap();
    let parent = canonicalize(&parent).unwrap();
    let target = parent.join(name);
    fs::rename(folder, &target).unwrap();
    target
}

fn directory(setup: &Setup, id: ProjectId) -> PathBuf {
    setup.registry.catalog.project(id).unwrap().directory.into()
}

#[test]
fn moving_a_repository_takes_its_worktrees_along_and_repairs_git() {
    let setup = Setup::new();
    let (_, child) = setup.add_registered("feature");
    let (_, gone) = setup.add_registered("gone");
    let gone_folder = directory(&setup, gone);
    let target = moved_to(&setup.repository.path, "app");
    let new_tree = target.join("trees/feature");
    fs::remove_dir_all(target.join("trees/gone")).unwrap();

    setup
        .registry
        .set_project_directory(setup.project, &ServerPath::from(target.clone()))
        .unwrap();

    assert_eq!(directory(&setup, setup.project), target);
    assert_eq!(directory(&setup, child), new_tree);
    assert_eq!(directory(&setup, gone), gone_folder);
    let listed = read::worktrees(&target).unwrap();
    assert!(
        listed
            .iter()
            .any(|worktree| worktree.directory.as_path() == new_tree)
    );
    fs::create_dir_all(&setup.repository.path).unwrap();
    let _ = fs::remove_dir_all(target.parent().unwrap());
}

#[test]
fn a_moved_repository_that_is_not_a_repository_keeps_everything_as_it_was() {
    let setup = Setup::new();
    let (_, child) = setup.add_registered("feature");
    let plain = std::env::temp_dir().join(format!("muxy-plain-{}", OperationId::new()));
    fs::create_dir(&plain).unwrap();
    let plain = canonicalize(&plain).unwrap();
    let before = (directory(&setup, setup.project), directory(&setup, child));

    assert!(
        setup
            .registry
            .set_project_directory(setup.project, &ServerPath::from(plain.clone()))
            .is_err()
    );
    assert_eq!(
        (directory(&setup, setup.project), directory(&setup, child)),
        before
    );
    let _ = fs::remove_dir_all(&plain);
}

#[test]
fn a_worktree_moved_by_hand_is_repointed_only_when_git_accepts_the_new_folder() {
    let setup = Setup::new();
    let (tree, child) = setup.add_registered("feature");
    let plain = std::env::temp_dir().join(format!("muxy-plain-{}", OperationId::new()));
    fs::create_dir(&plain).unwrap();
    let plain = canonicalize(&plain).unwrap();
    assert!(
        setup
            .registry
            .set_project_directory(child, &ServerPath::from(plain.clone()))
            .is_err()
    );
    assert_eq!(directory(&setup, child), tree);

    let target = moved_to(&tree, "renamed");
    setup
        .registry
        .set_project_directory(child, &ServerPath::from(target.clone()))
        .unwrap();
    assert_eq!(directory(&setup, child), target);
    assert_eq!(directory(&setup, setup.project), setup.repository.path);
    let _ = fs::remove_dir_all(&plain);
    let _ = fs::remove_dir_all(target.parent().unwrap());
}

#[test]
fn a_worktree_folder_follows_the_repository_only_where_it_really_exists() {
    use crate::git::worktree::relocated;
    let old = Path::new("/work/app");
    let new = Path::new("/elsewhere/app");
    let inside = std::env::temp_dir().join(format!("muxy-rel-{}", OperationId::new()));
    let new_inside = inside.join("new");
    fs::create_dir_all(new_inside.join("trees/a")).unwrap();
    assert_eq!(
        relocated(
            &inside.join("old"),
            &new_inside,
            &inside.join("old/trees/a")
        ),
        Some(new_inside.join("trees/a"))
    );
    assert_eq!(
        relocated(
            &inside.join("old"),
            &new_inside,
            &inside.join("old/trees/b")
        ),
        None
    );
    assert_eq!(relocated(old, new, Path::new("/unrelated/a")), None);
    fs::create_dir_all(inside.join("sibling")).unwrap();
    fs::create_dir_all(inside.join("other/sibling")).unwrap();
    assert_eq!(
        relocated(
            &inside.join("old"),
            &inside.join("other/app"),
            &inside.join("sibling")
        ),
        None,
        "a sibling still on disk is left alone"
    );
    let _ = fs::remove_dir_all(&inside);
}

#[test]
fn another_repositorys_worktree_is_never_taken_over_by_a_folder_change() {
    let setup = Setup::new();
    let (_, child) = setup.add_registered("feature");
    let other = Setup::new();
    let foreign = other.add("feature");
    let link = fs::read(foreign.join(".git")).unwrap();
    let before = directory(&setup, child);

    assert!(
        setup
            .registry
            .set_project_directory(child, &ServerPath::from(foreign.clone()))
            .is_err()
    );
    assert_eq!(directory(&setup, child), before);
    assert_eq!(fs::read(foreign.join(".git")).unwrap(), link);
}

#[test]
fn a_counterpart_that_belongs_to_another_repository_stays_out_of_the_move() {
    let setup = Setup::new();
    let (_, child) = setup.add_registered("feature");
    let kept = directory(&setup, child);
    let other = Setup::new();
    let foreign = other.add("feature");
    let link = fs::read(foreign.join(".git")).unwrap();
    let target = moved_to(&setup.repository.path, "app");
    fs::remove_dir_all(target.join("trees/feature")).unwrap();
    fs::rename(&foreign, target.join("trees/feature")).unwrap();

    setup
        .registry
        .set_project_directory(setup.project, &ServerPath::from(target.clone()))
        .unwrap();

    assert_eq!(directory(&setup, setup.project), target);
    assert_eq!(directory(&setup, child), kept);
    assert_eq!(fs::read(target.join("trees/feature/.git")).unwrap(), link);
    fs::create_dir_all(&setup.repository.path).unwrap();
    let _ = fs::remove_dir_all(target.parent().unwrap());
}

#[test]
fn a_worktree_cannot_be_pointed_at_its_repository_itself() {
    let setup = Setup::new();
    let (tree, child) = setup.add_registered("feature");

    assert!(
        setup
            .registry
            .set_project_directory(child, &ServerPath::from(setup.repository.path.clone()))
            .is_err()
    );
    assert_eq!(directory(&setup, child), tree);
}

#[cfg(unix)]
#[test]
fn a_copy_of_the_repository_is_refused_before_git_can_relink_the_original() {
    let setup = Setup::new();
    let (tree, child) = setup.add_registered("feature");
    let link = fs::read(tree.join(".git")).unwrap();
    let parent = std::env::temp_dir().join(format!("muxy-copy-{}", OperationId::new()));
    fs::create_dir(&parent).unwrap();
    let copy = canonicalize(&parent).unwrap().join("app");
    assert!(
        std::process::Command::new("cp")
            .arg("-R")
            .arg(&setup.repository.path)
            .arg(&copy)
            .status()
            .unwrap()
            .success()
    );
    let before = (directory(&setup, setup.project), directory(&setup, child));

    assert!(
        setup
            .registry
            .set_project_directory(setup.project, &ServerPath::from(copy.clone()))
            .is_err()
    );
    assert_eq!(fs::read(tree.join(".git")).unwrap(), link);
    assert_eq!(
        (directory(&setup, setup.project), directory(&setup, child)),
        before
    );
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn two_worktrees_never_end_up_on_the_same_folder() {
    let setup = Setup::new();
    let (first, a) = setup.add_registered("first");
    let (second, _) = setup.add_registered("second");

    let refused = setup
        .registry
        .set_project_directory(a, &ServerPath::from(second))
        .unwrap_err();
    assert_eq!(
        refused.message(),
        "Another worktree already uses that folder"
    );
    assert_eq!(directory(&setup, a), first);
    setup
        .registry
        .set_project_directory(a, &ServerPath::from(first.clone()))
        .unwrap();
}

#[test]
fn a_folder_that_does_not_exist_is_refused_plainly_with_or_without_worktrees() {
    let setup = Setup::new();
    setup.add_registered("feature");
    let missing = ServerPath::from("/no/such/folder");

    for project in [setup.project, setup.child_ids()[0]] {
        let refused = setup
            .registry
            .set_project_directory(project, &missing)
            .unwrap_err();
        assert_eq!(refused.code(), muxy_protocol::ErrorCode::BadPath);
        assert_eq!(refused.message(), "project folder does not exist");
    }
}

#[test]
fn the_home_project_keeps_its_folder() {
    let setup = Setup::new();
    let home = setup
        .registry
        .read_catalog(None, None)
        .unwrap()
        .projects
        .into_iter()
        .find(|project| project.home)
        .unwrap()
        .id;
    let refused = setup
        .registry
        .set_project_directory(home, &ServerPath::from(setup.repository.path.clone()))
        .unwrap_err();
    assert_eq!(
        refused.message(),
        "The Home project's folder cannot be changed"
    );
}

#[cfg(unix)]
#[test]
fn a_folder_reached_through_a_symbolic_link_is_stored_by_its_real_path() {
    let setup = Setup::new();
    let links = std::env::temp_dir().join(format!("muxy-links-{}", OperationId::new()));
    fs::create_dir(&links).unwrap();
    let real = canonicalize(&links).unwrap().join("real");
    fs::create_dir(&real).unwrap();
    let link = links.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    setup
        .registry
        .set_project_directory(setup.project, &ServerPath::from(link))
        .unwrap();
    assert_eq!(directory(&setup, setup.project), real);
    let _ = fs::remove_dir_all(&links);
}

#[test]
fn a_plain_folder_where_a_worktree_should_be_does_not_block_the_move() {
    let setup = Setup::new();
    let (_, child) = setup.add_registered("feature");
    let kept = directory(&setup, child);
    let target = moved_to(&setup.repository.path, "app");
    fs::remove_dir_all(target.join("trees/feature")).unwrap();
    fs::create_dir(target.join("trees/feature")).unwrap();

    setup
        .registry
        .set_project_directory(setup.project, &ServerPath::from(target.clone()))
        .unwrap();
    assert_eq!(directory(&setup, setup.project), target);
    assert_eq!(directory(&setup, child), kept);
    fs::create_dir_all(&setup.repository.path).unwrap();
    let _ = fs::remove_dir_all(target.parent().unwrap());
}
