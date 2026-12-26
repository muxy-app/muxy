use super::git::registered_current_project;
use super::*;
use crate::views::workspace::commands::run_extension_command;
use muxy_protocol::{GitAction, GitPullRequestAction, GitReply, GitRequest};
use muxy_ui::runtime;

fn open_repository(model: &mut AppModel, project: ProjectId, cx: &mut Context<AppModel>) {
    model.servers.local.connection = ConnectionState::Ready;
    let summary = muxy_protocol::GitSummary {
        branch: Some("redesign-the-status-bar".into()),
        head: Some("0123abcd".into()),
        changed: 1,
        ..muxy_protocol::GitSummary::default()
    };
    let pull_request = muxy_protocol::GitPullRequest {
        number: 42,
        url: "https://example.com/pull/42".into(),
        title: "Status bar".into(),
        author: "dev".into(),
        head_branch: "redesign-the-status-bar".into(),
        head_oid: "0123abcd".into(),
        base_branch: "main".into(),
        state: "OPEN".into(),
        draft: false,
        updated_at: None,
        mergeable: Some(true),
        merge_state: "CLEAN".into(),
        cross_repository: false,
        checks: muxy_protocol::GitChecks {
            passing: 3,
            failing: 0,
            pending: 0,
        },
    };
    for (action, reply) in [
        (GitAction::Summary, GitReply::Summary(Some(summary))),
        (
            GitAction::PullRequest(GitPullRequestAction::Info),
            GitReply::PullRequest(Some(Box::new(pull_request))),
        ),
    ] {
        model.receive_git(&GitRequest { project, action }, Ok(reply), cx);
    }
}

fn run(view: &Entity<AppModel>, cx: &mut VisualTestContext, id: &'static str) {
    view.update_in(cx, |model, window, cx| {
        assert_eq!(
            run_extension_command(model, id, window, cx),
            Some(Ok(())),
            "{id}"
        );
    });
    redraw(cx);
}

#[muxy_ui::test]
fn status_bar_actions_run_from_commands_while_the_bar_is_hidden(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        open_repository(model, project, cx);
        model.toggle_status_bar(cx);
    });
    redraw(cx);
    for (id, selector) in [
        ("switch_branch", "git-picker"),
        ("git_changes", "git-picker"),
        ("show_pull_request", "pull-request-popover"),
        ("proxy_settings", "proxy-popover"),
        ("server_status", "server-popover"),
    ] {
        run(&view, cx, id);
        redraw(cx);
        view.update(cx, |model, cx| {
            assert!(model.overlay.is_some(), "{selector} stays open for {id}");
            model.dismiss_overlay(cx);
        });
        redraw(cx);
    }
}

fn bounds(
    cx: &mut VisualTestContext,
    selector: &'static str,
) -> Option<runtime::Bounds<runtime::Pixels>> {
    cx.debug_bounds(selector)
}

#[muxy_ui::test]
fn a_narrow_status_bar_never_hides_or_covers_its_actions(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| open_repository(model, project, cx));
    for scale in [1.0, 1.6] {
        view.update(cx, |model, cx| {
            model.metrics = Metrics::new(scale);
            cx.notify();
        });
        for width in [1600.0, 1000.0, 860.0, 720.0] {
            cx.simulate_resize(size(px(width), px(520.0)));
            redraw(cx);
            let bar = bounds(cx, "project-status-bar").expect("status bar");
            let server = bounds(cx, "project-connection-status").expect("server");
            assert!(server.right() <= bar.right(), "{width} at {scale}: server");
            let folded = bounds(cx, "status-more");
            for selector in ["git-branch-status", "git-changes-status", "git-pr-status"] {
                let Some(item) = bounds(cx, selector) else {
                    assert!(folded.is_some(), "{width} at {scale}: {selector} is gone");
                    continue;
                };
                assert!(
                    item.left() >= bar.left() && item.right() <= server.left(),
                    "{width} at {scale}: {selector} is cut off or covered"
                );
            }
            if let Some(more) = folded {
                assert!(more.right() <= server.left(), "{width} at {scale}: more");
            }
        }
    }
}

#[muxy_ui::test]
fn a_missing_project_can_be_opened_and_removed_from_its_page(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("folder");
    let gone = folder.path().join("gone");
    std::fs::create_dir(&gone).expect("project folder");
    let mut state = state_with_project();
    let missing = state
        .add_project(ServerId::local(), gone.clone())
        .expect("project");
    std::fs::remove_dir(&gone).expect("delete the folder");
    state.refresh_project_statuses();
    let other = state.projects()[0].id;
    state.select_project(other).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    click(cx, "project-row-1");
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), Some(missing));
    });
    click(cx, "empty-remove-project");
    assert!(cx.has_pending_prompt() || view.read_with(cx, |model, _| model.dialogs.is_open()));
}

#[muxy_ui::test]
fn closing_a_pinned_tab_says_why_it_stays(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = state.current_project_id().expect("project");
    state.open_terminal_tab(project).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let tab = model.active_tab().expect("tab");
        model.toggle_active_tab_pin(cx);
        model.close_tab(tab, cx);
        assert_eq!(model.active_tab(), Some(tab));
        let notice = model.notice.clone().unwrap_or_default();
        assert!(notice.contains("Unpin"), "nothing says why: {notice}");
    });
}

#[muxy_ui::test]
fn new_worktree_is_offered_before_worktrees_are_shown(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        open_repository(model, project, cx);
        model.appearance.worktrees_off.insert(project);
        let record = model.state.project(project).expect("project");
        let offered = model
            .project_menu(record)
            .iter()
            .filter_map(|item| item.submenu_items())
            .flatten()
            .any(|item| {
                matches!(
                    item.command(),
                    Some(crate::views::menu::Command::NewWorktree(id)) if id == project
                )
            });
        assert!(offered, "the menu hides New Worktree…");
    });
}

#[cfg(not(windows))]
mod offline_server {
    use super::super::servers::{connect_remote, entry};
    use super::*;

    fn offline_remote(
        cx: &mut TestAppContext,
    ) -> (Entity<AppModel>, &mut VisualTestContext, ServerId, Remotes) {
        let remote = ServerId::new();
        let (boot, _, remotes) = remote_boot(state_with_project(), vec![entry(remote, "box")]);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            connect_remote(model, remote, vec![], &[], cx);
            model.set_host_filter(muxy_app_core::settings::HostFilter::All, cx);
            let generation = model.generation(remote);
            model.receive(
                (remote, generation, Update::Event(ClientEvent::Disconnected)),
                cx,
            );
        });
        redraw(cx);
        (view, cx, remote, remotes)
    }

    fn connect_requests(remotes: &Remotes, server: ServerId) -> usize {
        remotes.borrow().get(&server).map_or(0, |requests| {
            drain_work(requests)
                .iter()
                .filter(|work| matches!(work, Work::Connect))
                .count()
        })
    }

    #[muxy_ui::test]
    fn both_sidebar_widths_show_an_offline_server_and_offer_to_reconnect(cx: &mut TestAppContext) {
        let (view, cx, remote, remotes) = offline_remote(cx);
        for collapsed in [true, false] {
            if !collapsed {
                view.update_in(cx, AppModel::toggle_sidebar);
                redraw(cx);
            }
            let state: &'static str = format!("sidebar-server-state-{remote}").leak();
            assert!(cx.debug_bounds(state).is_some(), "collapsed: {collapsed}");
            connect_requests(&remotes, remote);
            click(cx, format!("sidebar-server-reconnect-{remote}").leak());
            assert_eq!(
                connect_requests(&remotes, remote),
                1,
                "collapsed: {collapsed}"
            );
            view.update(cx, |model, cx| {
                let generation = model.generation(remote);
                model.receive(
                    (
                        remote,
                        generation,
                        Update::ConnectFailed("offline".into(), None),
                    ),
                    cx,
                );
            });
            redraw(cx);
        }
    }

    #[muxy_ui::test]
    fn adding_a_project_on_an_offline_server_says_what_happens(cx: &mut TestAppContext) {
        let (view, cx, remote, _remotes) = offline_remote(cx);
        view.update_in(cx, |model, window, cx| {
            model.open_project_picker_on(remote, window, cx);
            let notice = model.notice.clone().unwrap_or_default();
            assert!(notice.contains("box"), "nothing says it is connecting");
            let generation = model.generation(remote);
            model.receive(
                (
                    remote,
                    generation,
                    Update::ConnectFailed("no route to host".into(), None),
                ),
                cx,
            );
            assert!(
                model
                    .error
                    .as_ref()
                    .is_some_and(|error| error.contains("box")),
                "the failure is dropped without a word"
            );
        });
    }
}
