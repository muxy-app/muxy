#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Test fixtures and assertions fail immediately"
)]

use super::*;
use crate::connection::Connection;
use muxy_protocol::{Message, OperationId, ProjectDescriptor, ProjectIntent, ProjectMutation};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) struct Repository {
    pub(super) path: PathBuf,
    registry: Registry,
    project: ProjectId,
}

impl Repository {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("muxy-git-{}", OperationId::new()));
        std::fs::create_dir(&path).unwrap();
        let path = muxy_core::files::canonicalize(&path).unwrap();
        std::fs::write(path.join(".gitignore"), "target/\n").unwrap();
        for args in [
            &["init", "--quiet", "--initial-branch=main"][..],
            &[
                "-c",
                "user.name=Muxy",
                "-c",
                "user.email=muxy@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "Start",
            ],
            &["remote", "add", "origin", "/nonexistent/muxy/origin.git"],
        ] {
            run(&path, args).unwrap();
        }
        let (send, _) = mpsc::channel();
        let registry = Registry::new(crate::ServerSettings::default(), send);
        let project = ProjectId::new();
        registry
            .mutate_project(&ProjectIntent {
                operation: OperationId::new(),
                mutation: ProjectMutation::Create(ProjectDescriptor {
                    id: project,
                    home: false,
                    directory: server_path(&path).unwrap(),
                    name: "Test".into(),
                    icon: None,
                    logo: None,
                    color: "#ffffff".into(),
                    kind: None,
                    parent_id: None,
                    hidden: false,
                }),
            })
            .unwrap();
        Self {
            path,
            registry,
            project,
        }
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn the_first_home_worktree_reserves_its_downgrade_placeholder_before_git_runs() {
    let mut repo = Repository::new();
    let target = repo.path.join("feature");
    let create = |registry: &Registry| {
        registry.git(&GitRequest {
            project: registry.read_catalog(None, None).unwrap().home,
            action: GitAction::Worktree(muxy_protocol::WorktreeIntent {
                operation: OperationId::new(),
                action: muxy_protocol::WorktreeAction::Create {
                    project: ProjectId::new(),
                    directory: server_path(&target).unwrap(),
                    branch: "feature".into(),
                    base: Some("main".into()),
                },
                options: None,
            }),
        })
    };
    repo.registry.catalog = Arc::new(crate::catalog::Catalog::with_home_and_projects(
        &repo.path,
        muxy_protocol::MAX_PROJECTS - 1,
    ));
    assert!(create(&repo.registry).is_err());
    assert!(!target.exists());
    assert_eq!(
        run(&repo.path, &["branch", "--list", "feature"]).unwrap(),
        b""
    );
    repo.registry.catalog = Arc::new(crate::catalog::Catalog::with_home_and_projects(
        &repo.path,
        muxy_protocol::MAX_PROJECTS - 2,
    ));
    let GitReply::Project(project) = create(&repo.registry).unwrap() else {
        panic!("expected a registered worktree");
    };
    assert!(target.join(".git").is_file());
    assert_eq!(repo.registry.catalog.project(project.id).unwrap(), project);
    let again = repo.registry.git(&GitRequest {
        project: repo.registry.read_catalog(None, None).unwrap().home,
        action: GitAction::Worktree(muxy_protocol::WorktreeIntent {
            operation: OperationId::new(),
            action: muxy_protocol::WorktreeAction::Register {
                project: ProjectId::new(),
                directory: server_path(&target).unwrap(),
            },
            options: None,
        }),
    });
    assert_eq!(again.unwrap(), GitReply::Project(project));
}

#[test]
fn an_unpublished_worktree_receipt_releases_the_folder_for_retry() {
    let mut repo = Repository::new();
    let profile = repo.path.join("profile");
    std::fs::create_dir(&profile).unwrap();
    repo.registry = Registry::persistent(
        crate::ServerSettings::default(),
        mpsc::channel().0,
        &profile,
    )
    .unwrap();
    repo.registry
        .mutate_project(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::Create(ProjectDescriptor {
                id: repo.project,
                ..ProjectDescriptor::new(server_path(&repo.path).unwrap(), [])
            }),
        })
        .unwrap();
    let target = repo.path.join("feature");
    let request = GitRequest {
        project: repo.project,
        action: GitAction::Worktree(muxy_protocol::WorktreeIntent {
            operation: OperationId::new(),
            action: muxy_protocol::WorktreeAction::Create {
                project: ProjectId::new(),
                directory: server_path(&target).unwrap(),
                branch: "feature".into(),
                base: Some("main".into()),
            },
            options: None,
        }),
    };
    let path = profile.join(muxy_protocol::CATALOG_FILE);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(
        repo.registry.git(&request).unwrap_err().code(),
        muxy_protocol::ErrorCode::PersistenceFailed
    );
    assert!(!target.exists());
    std::fs::remove_dir(path).unwrap();
    assert!(matches!(
        repo.registry.git(&request).unwrap(),
        GitReply::Project(_)
    ));
    assert!(target.join(".git").is_file());
}

#[cfg(unix)]
#[test]
fn a_pull_request_checkout_reserves_capacity_before_gh_and_releases_it_on_failure() {
    let mut repo = Repository::new();
    let cli = repo.path.join("gh");
    std::fs::write(
        &cli,
        "#!/bin/sh\n: > lookup\nwhile [ ! -f done ]; do sleep 0.02; done\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    repo.registry.git.github = github::Github::with_cli(cli);
    repo.registry.catalog = Arc::new(crate::catalog::Catalog::with_home_and_projects(
        &repo.path,
        muxy_protocol::MAX_PROJECTS - 2,
    ));
    let registry = &repo.registry;
    let checkout = GitRequest {
        project: registry.read_catalog(None, None).unwrap().home,
        action: GitAction::Worktree(muxy_protocol::WorktreeIntent {
            operation: OperationId::new(),
            action: muxy_protocol::WorktreeAction::CheckoutPullRequest {
                project: ProjectId::new(),
                directory: server_path(&repo.path.join("checkout")).unwrap(),
                number: 42,
            },
            options: None,
        }),
    };
    let create = || {
        registry.mutate_project(&ProjectIntent {
            operation: OperationId::new(),
            mutation: ProjectMutation::Create(ProjectDescriptor::new(
                server_path(&repo.path).unwrap(),
                [],
            )),
        })
    };
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| registry.git(&checkout));
        let deadline = Instant::now() + Duration::from_secs(5);
        let started = repo.path.join("lookup");
        while !started.exists() && !pending.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let competing = create();
        std::fs::write(repo.path.join("done"), "").unwrap();
        assert!(pending.join().unwrap().is_err());
        assert!(started.exists());
        assert!(competing.is_err());
    });
    create().unwrap();
}

#[test]
fn repository_locks_are_shared_by_key_until_the_last_caller_leaves() {
    let git = Git::default();
    let barrier = std::sync::Barrier::new(4);
    let locks = std::thread::scope(|scope| {
        let callers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    git.locks.get(PathBuf::from("repository"))
                })
            })
            .collect();
        callers
            .into_iter()
            .map(|caller| caller.join().unwrap())
            .collect::<Vec<_>>()
    });
    let other = git.locks.get(PathBuf::from("other"));
    let writer = locks[0].write().unwrap();
    for lock in &locks {
        assert!(lock.try_read().is_err());
        assert!(lock.try_write().is_err());
    }
    assert!(other.try_write().is_ok());
    drop(writer);
    let reader = locks[0].read().unwrap();
    assert!(locks[1].try_read().is_ok());
    assert!(locks[1].try_write().is_err());
    drop(reader);
    let released = Arc::downgrade(&locks[0]);
    drop(locks);
    assert!(released.upgrade().is_none());
    assert!(
        git.locks
            .get(PathBuf::from("repository"))
            .try_write()
            .is_ok()
    );
}

#[test]
fn every_subscriber_shares_one_watch_until_the_last_leaves() {
    let repository = Repository::new();
    let registry = &repository.registry;
    let connections = [
        Arc::new(Connection::new(Arc::default())),
        Arc::new(Connection::new(Arc::default())),
    ];
    let mut subscriptions: Vec<_> = connections
        .iter()
        .map(|connection| {
            registry
                .watch_git(repository.project, connection)
                .unwrap()
                .unwrap()
        })
        .collect();
    assert_eq!(registry.git.watches.watching(), 1);

    std::fs::write(repository.path.join("notes.txt"), "changed").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut notified = [false; 2];
    while notified.contains(&false) && Instant::now() < deadline {
        for (connection, notified) in connections.iter().zip(&mut notified) {
            *notified |= connection
                .take_control()
                .iter()
                .any(|message| matches!(message, Message::GitChanged { .. }));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(notified, [true; 2]);

    subscriptions.pop();
    assert_eq!(registry.git.watches.watching(), 1);
    subscriptions.clear();
    assert_eq!(registry.git.watches.watching(), 0);
}

#[test]
fn a_watch_follows_its_project_to_a_new_folder() {
    let repository = Repository::new();
    let registry = &repository.registry;
    let moved = Repository::new();
    let connection = Arc::new(Connection::new(Arc::default()));
    let _subscription = registry
        .watch_git(repository.project, &connection)
        .unwrap()
        .unwrap();

    registry
        .set_project_directory(repository.project, &server_path(&moved.path).unwrap())
        .unwrap();
    assert!(
        connection
            .take_control()
            .iter()
            .any(|message| matches!(message, Message::GitChanged { .. })),
        "subscribers are told to refresh"
    );

    std::fs::write(moved.path.join("notes.txt"), "changed").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut notified = false;
    while !notified && Instant::now() < deadline {
        notified = connection
            .take_control()
            .iter()
            .any(|message| matches!(message, Message::GitChanged { .. }));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(notified, "edits in the new folder reach the subscriber");
}

#[test]
fn a_project_moved_to_a_plain_folder_is_watched_once_git_starts_there() {
    let repository = Repository::new();
    let registry = &repository.registry;
    let plain = std::env::temp_dir().join(format!("muxy-plain-{}", OperationId::new()));
    std::fs::create_dir(&plain).unwrap();
    let plain = muxy_core::files::canonicalize(&plain).unwrap();
    let connection = Arc::new(Connection::new(Arc::default()));
    let _subscription = registry
        .watch_git(repository.project, &connection)
        .unwrap()
        .unwrap();

    registry
        .set_project_directory(repository.project, &server_path(&plain).unwrap())
        .unwrap();
    run(&plain, &["init", "--quiet"]).unwrap();
    registry.revive_git_watch(repository.project);
    connection.take_control();

    std::fs::write(plain.join("notes.txt"), "changed").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut notified = false;
    while !notified && Instant::now() < deadline {
        notified = connection
            .take_control()
            .iter()
            .any(|message| matches!(message, Message::GitChanged { .. }));
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&plain);
    assert!(notified, "edits reach the subscriber once Git exists there");
}

#[cfg(unix)]
#[test]
fn a_failed_remote_lookup_waits_before_asking_again() {
    let mut repository = Repository::new();
    let calls = repository.path.join("gh-calls");
    let cli = repository.path.join("gh");
    std::fs::write(
        &cli,
        format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n", calls.display()),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    repository.registry.git.github = github::Github::with_cli(cli);
    let status = |fresh| {
        let GitReply::Status(status) = repository
            .registry
            .git(&GitRequest {
                project: repository.project,
                action: GitAction::Status {
                    local: false,
                    fresh,
                },
            })
            .unwrap()
        else {
            panic!("expected a status");
        };
        assert!(status.pull_request.is_none());
        assert!(status.default_branch.is_none());
    };
    let asked = || {
        std::fs::read_to_string(&calls)
            .unwrap_or_default()
            .lines()
            .count()
    };

    status(false);
    let first = asked();
    assert!(first > 0);
    status(false);
    assert_eq!(asked(), first);
    status(true);
    assert!(asked() > first);
}

#[cfg(unix)]
#[test]
fn output_past_the_limit_fails_unless_it_may_be_cut_short() {
    let flood = || {
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "head -c 5000000 /dev/zero"]);
        command
    };
    let failed = command::capture(flood()).unwrap_err();
    assert_eq!(failed.message(), "Git output exceeds the limit");
    let (kept, truncated) =
        command::capture_with(flood(), Duration::from_secs(20), Some(10), false).unwrap();
    assert_eq!((kept, truncated), (vec![0; 10], true));
}

#[cfg(unix)]
#[test]
fn a_failing_hook_reports_the_hook_not_git() {
    let repository = Repository::new();
    let project = ProjectDescriptor {
        id: ProjectId::new(),
        home: false,
        directory: server_path(&repository.path).unwrap(),
        name: "Test".into(),
        icon: None,
        logo: None,
        color: "#ffffff".into(),
        kind: None,
        parent_id: None,
        hidden: false,
    };
    let failure = |command: &str| {
        let hook = muxy_protocol::WorktreeHook {
            command: command.into(),
            name: Some("Setup".into()),
            project: true,
        };
        hooks::run(&repository.path, &project, "main", &[hook])
            .unwrap_err()
            .message()
            .to_owned()
    };
    assert_eq!(
        failure("echo broken >&2; exit 3"),
        "Worktree hook failed (Setup): broken"
    );
    assert_eq!(
        failure("exit 3"),
        "Worktree hook failed (Setup): it exited with code 3"
    );
    assert_eq!(
        failure("head -c 5000000 /dev/zero"),
        "Worktree hook failed (Setup): its output exceeds 4 MiB"
    );
}
