use super::*;
use crate::test_support::Headless;
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_desktop_core::opener::ProjectApp;

fn show(mut h: Harness) -> Headless {
    h.desktop.model.apps = ["com.apple.finder", "Zed", "Code"]
        .map(|id| ProjectApp {
            id: id.into(),
            name: id.into(),
            path: h.profile.path().join(id),
        })
        .into();
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    h
}

fn click(h: &mut Headless, key: &str) {
    h.click(key);
    h.frame(Duration::from_millis(350));
}

pub(super) fn command(h: &mut Headless, id: Id) {
    let c = crate::commands::all()
        .find(|c| c.shortcut == Some(id))
        .expect("command");
    h.post(c.message(Win::Main));
    h.frame(Duration::ZERO);
}

#[test]
fn the_launcher_persists_only_explicit_choices_and_keeps_working_when_hidden() {
    let mut h = show(Harness::new(stub_boot(terminal().0)));
    let dir =
        h.rt.state
            .model
            .state
            .current_project()
            .expect("project")
            .directory
            .clone();
    click(&mut h, "open-in-ide-primary");
    assert_eq!(
        h.rt.state.runner.project_launches,
        [(dir.clone(), "Zed".into())]
    );
    assert!(h.rt.state.model.settings.openers.project_target.is_none());
    click(&mut h, "open-in-ide-menu");
    click(&mut h, "Code");
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let saved = muxy_app_core::settings::Settings::load(&path).expect("settings");
    assert_eq!(saved.openers.project_target.as_deref(), Some("Code"));
    command(&mut h, Id::ToggleTopBarButtons);
    assert!(h.rt.find("open-in-ide-primary").is_none());
    command(&mut h, Id::OpenProjectInDefaultApp);
    assert_eq!(
        &h.rt.state.runner.project_launches[1..],
        [(dir.clone(), "Code".into()), (dir, "Code".into())]
    );
}

#[test]
fn a_failed_preference_write_still_launches_and_missing_editors_are_forgotten() {
    let h = Harness::new(stub_boot(terminal().0));
    let path = h.profile.path().join("settings.toml");
    if path.exists() {
        std::fs::remove_file(&path).expect("clear");
    }
    std::fs::create_dir(&path).expect("block");
    let mut h = show(h);
    h.post(Msg::Launch("Code".into()));
    h.frame(Duration::ZERO);
    let d = &mut h.rt.state;
    assert_eq!(d.runner.project_launches[0].1, "Code");
    assert!(d.model.settings.openers.project_target.is_none());
    assert!(d.model.problems.error.is_some());
    d.model.apps[2].path = path;
    h.post(Msg::LaunchFailed("uninstalled".into()));
    h.frame(Duration::ZERO);
    assert_eq!(
        h.rt.state.model.project_app().expect("remaining").id,
        "Code"
    );
}

#[test]
fn history_skips_failed_saves_and_changing_server_revokes_local_launches() {
    let remote = ServerId::new();
    let (catalog, id) = remote_catalog();
    let (mut state, pane) = terminal();
    state.apply_catalog(remote, &catalog).expect("remote");
    let mut h = show(Harness::new(remote_boot(state, vec![entry(remote)])));
    h.post(Msg::Project(Win::Main, ProjectCmd::Select(id)));
    h.frame(Duration::ZERO);
    h.post(Msg::Launch("Code".into()));
    command(&mut h, Id::OpenProjectInDefaultApp);
    assert_eq!(h.rt.state.runner.project_launches.len(), 0);
    assert!(h.rt.find("open-in-ide-menu").is_none());
    let names = |h: &Headless, id: ServerId| {
        let s = &h.rt.state.model;
        let server = s.settings.server(id).map_or("Server", |e| &e.name);
        let value = format!("{server} · {}", s.server_status(id).label());
        h.rt.accessibility_tree().nodes.iter().any(|(_, n)| {
            n.author_id() == Some("project-connection-status")
                && n.label().is_some_and(|label| label.starts_with(&value))
        })
    };
    assert!(names(&h, remote));
    h.rt.state.runner.fail_next_save = true;
    click(&mut h, "nav-back");
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(id));
    click(&mut h, "nav-back");
    assert_eq!(h.rt.state.model.active(Win::Main), Some(pane));
    assert!(names(&h, LOCAL));
    click(&mut h, "nav-forward");
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(id));
}

#[test]
fn rail_commands_survive_collapsing_disabling_and_hiding_other_controls() {
    use crate::state::{S, messages::change};
    use muxy_app_core::extensions::{Extension, Registry};
    use muxy_core::capability::{Capability, Feature};
    let mut h = Harness::new(stub_boot(terminal().0));
    h.desktop
        .model
        .capabilities
        .set(Feature::ExtensionWebviews, Capability::Supported);
    std::fs::write(h.profile.path().join("notes.html"), "Notes").expect("panel");
    let mut registry = Registry::empty(h.profile.path());
    registry.extensions.insert(
        "sample".into(),
        Extension {
            name: "sample".into(),
            version: "1.0.0".into(),
            directory: h.profile.path().into(),
            manifest: serde_json::from_value(serde_json::json!({
                "permissions": ["panels:write"],
                "panels": [{"id":"notes","entry":"notes.html","title":"Notes"}],
                "commands": [{"id":"toggle", "title":"Toggle","defaultShortcut":"f8","action":{"kind":"togglePanel","panel":"notes"}}],
                "railItems":[{"id":"notes","icon":"folder","tooltip":"Notes","command":"toggle"}],
                "statusBarItems":[{"id":"info","icon":"folder","side":"right","command":"toggle"}]
            }))
            .expect("manifest"),
        },
    );
    registry.set_enabled("sample", true).expect("enabled");
    h.desktop.model.extensions = registry;
    let mut h = show(h);
    h.rt.update(|d, tx| {
        crate::desktop::dispatch(d, change(S::refresh_extensions), tx);
    });
    h.frame(Duration::ZERO);
    command(&mut h, Id::ToggleTopBarButtons);
    click(&mut h, "toggle-rail");
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    assert!(
        muxy_app_core::settings::Settings::load(&path)
            .expect("settings")
            .appearance
            .rail_expanded
    );
    assert!(h.rt.find("rail:sample:notes").is_some());
    click(&mut h, "toggle-rail");
    assert!(h.rt.find("rail:sample:notes").is_none());
    assert!(h.rt.find("status:sample:info").is_some());
    h.rt.state.model.settings.appearance.rail_enabled = false;
    command(&mut h, Id::ToggleStatusBar);
    assert!(h.rt.find("toggle-rail").is_none());
    assert!(h.rt.find("status:sample:info").is_none());
    click(&mut h, "rail:sample:notes");
    let panel =
        h.rt.state
            .model
            .host
            .views
            .values()
            .next()
            .expect("opened panel");
    assert_eq!(panel.descriptor.owner, "sample");
    assert_eq!(panel.descriptor.kind, "notes");
    click(&mut h, "rail:sample:notes");
    assert!(h.rt.state.model.host.views.is_empty());
    h.key(rune::KeyEvent {
        key: rune::Key::Function(8),
        mods: rune::Mods::NONE,
    });
    h.frame(Duration::from_millis(350));
    assert!(
        h.rt.state
            .model
            .host
            .views
            .values()
            .any(|panel| panel.descriptor.owner == "sample" && panel.descriptor.kind == "notes")
    );
}

#[test]
fn status_exposes_the_active_folder_branch_changes_and_checks_and_rejects_late_replies() {
    use muxy_protocol::{
        GitAction, GitChecks, GitPullRequest, GitPullRequestAction, GitReply, GitRequest,
        GitSummary,
    };
    let mut h = ready(terminal().0, &[42]);
    let project = h.current().id;
    let summary = |project, branch: &str| Update::Git {
        request: GitRequest {
            project,
            action: GitAction::Summary,
        },
        result: Ok(GitReply::Summary(Some(GitSummary {
            branch: Some(branch.into()),
            changed: 3,
            ..GitSummary::default()
        }))),
    };
    h.local(summary(project, "work"));
    h.local(Update::Git {
        request: GitRequest {
            project,
            action: GitAction::PullRequest(GitPullRequestAction::Info),
        },
        result: Ok(GitReply::PullRequest(Some(Box::new(GitPullRequest {
            number: 12,
            state: "OPEN".into(),
            checks: GitChecks {
                failing: 1,
                ..GitChecks::default()
            },
            url: String::new(),
            title: String::new(),
            author: String::new(),
            head_branch: "work".into(),
            head_oid: String::new(),
            base_branch: "main".into(),
            draft: false,
            updated_at: None,
            mergeable: None,
            merge_state: String::new(),
            cross_repository: false,
        })))),
    });
    h.local(summary(ProjectId::new(), "other"));
    let mut h = show(h);
    let tree = h.rt.accessibility_tree();
    for (key, value) in [
        ("status-path", "~"),
        ("git-branch-status", "work"),
        ("git-changes-status", "3 Changes"),
        ("git-pr-status", "#12 · 1 failing"),
    ] {
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.author_id() == Some(key)
                    && n.label().is_some_and(|s| s.contains(value))),
            "{key} should include {value}"
        );
    }
    click(&mut h, "git-pr-status");
    assert!(h.rt.state.model.windows[&Win::Main].route.is_open());
}

#[test]
fn server_stop_requires_confirmation_for_the_selected_server() {
    let mut h = show(ready(terminal().0, &[42]));
    click(&mut h, "project-connection-status");
    click(&mut h, "stop-project-server");
    let s = &h.rt.state.model;
    assert!(!s.servers[&LOCAL].stopping);
    assert!(matches!(
        s.windows[&Win::Main].prompts.front(),
        Some((_, super::super::projects::Prompt::Server(LOCAL, false)))
    ));
}

#[test]
fn proxy_password_is_private_and_cancel_leaves_the_saved_profile_untouched() {
    let mut h = show(Harness::new(stub_boot(terminal().0)));
    let path = h.rt.state.runner.state_path.with_file_name("proxy.toml");
    let existing = muxy_app_core::settings::ProxySettings {
        host: "localhost".into(),
        port: 3128,
        username: "test".into(),
        password: "old-proxy-secret".into(),
        ..Default::default()
    };
    existing.save(&path).expect("fixture");
    h.rt.state.model.proxy = Some(existing.clone());
    click(&mut h, "proxy-status");
    click(&mut h, "proxy-password");
    h.rt.paste("new-proxy-secret");
    h.frame(Duration::ZERO);
    let secure = h.rt.accessibility_tree();
    assert!(
        !secure
            .nodes
            .iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.contains("proxy-secret")))
    );
    h.key(rune::Key::Escape.into());
    h.frame(Duration::from_millis(350));
    assert!(h.rt.state.model.proxy_form.is_none());
    assert_eq!(h.rt.state.model.proxy.as_ref(), Some(&existing));
    assert_eq!(
        muxy_app_core::settings::ProxySettings::load(&path).expect("profile"),
        Some(existing)
    );
}

#[test]
fn proxy_restarts_a_pinned_terminal_in_place_and_preserves_explicit_opt_out() {
    let (mut h, pane) = new_tab();
    h.attached(LOCAL, pane, session(42), true);
    let proxy = muxy_app_core::settings::ProxySettings {
        host: "localhost".into(),
        port: 3128,
        global: true,
        ..Default::default()
    };
    let environment = proxy.environment();
    h.desktop.model.proxy = Some(proxy);
    h.desktop.model.settings.window.confirm_running_process = false;
    let tab = h.state().pane_tab(pane).expect("tab");
    h.tab(TabCmd::Pin(tab));
    h.take_work(LOCAL);
    assert!(!h.desktop.model.can_detach(pane, Some(true)));
    h.local(Update::ServerInfo(
        muxy_protocol::ServerInfo::current(),
        vec![muxy_protocol::Feature::SESSION_ENVIRONMENT],
    ));
    h.session(SessionCmd::Restart(pane, true));
    let new = h.active();
    assert_eq!(h.state().pane_tab(new), Some(tab));
    assert!(
        sent!(h,Work::Attach{environment:env,directory,..} if env==environment && directory==std::path::Path::new("/tmp"))
    );
    h.attached(LOCAL, new, session(43), true);
    h.session(SessionCmd::Restart(new, false));
    assert!(sent!(h,Work::Attach{environment:env,..} if env.is_empty()));
    assert_eq!(h.saved().starting_proxy(h.active()), Some(false));
}
