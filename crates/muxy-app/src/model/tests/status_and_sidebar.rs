use super::git::registered_current_project;
use super::worktrees::pruning_fixture;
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
fn status_popovers_keep_their_place_while_the_bar_is_hidden(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1400.0), px(900.0)));
    view.update(cx, |model, cx| open_repository(model, project, cx));
    redraw(cx);
    for (id, selector) in [
        ("switch_branch", "git-picker"),
        ("git_changes", "git-picker"),
        ("show_pull_request", "pull-request-popover"),
        ("proxy_settings", "proxy-popover"),
        ("server_status", "server-popover"),
    ] {
        let mut places = Vec::new();
        for _ in 0..2 {
            run(&view, cx, id);
            redraw(cx);
            places.push((
                cx.debug_bounds(selector).unwrap_or_else(|| panic!("{id}")),
                cx.debug_bounds("project-status-bar").is_some(),
            ));
            view.update(cx, |model, cx| {
                model.dismiss_overlay(cx);
                model.toggle_status_bar(cx);
            });
            redraw(cx);
        }
        let [(shown, bar_shown), (hidden, bar_drawn)] = places[..] else {
            panic!("{id}");
        };
        assert!(bar_shown && !bar_drawn, "{id}: the hidden bar is drawn");
        assert_eq!(hidden.left(), shown.left(), "{id} moved sideways");
        assert!(
            hidden.bottom() > px(880.0),
            "{id} is not at the bottom edge: {hidden:?}"
        );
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
fn a_missing_project_opens_while_one_of_its_worktrees_is_current(cx: &mut TestAppContext) {
    let (mut state, root, [worktree, ..], directory) = pruning_fixture();
    let projects = state
        .projects()
        .iter()
        .map(|project| {
            let mut descriptor = project.descriptor();
            if project.id == root {
                descriptor.directory = directory.path().join("gone").into();
            }
            descriptor
        })
        .collect();
    state
        .apply_catalog(
            ServerId::local(),
            &muxy_protocol::CatalogPage {
                server: muxy_protocol::ServerIdentity::from_u128(1),
                home_directory: local_home_directory(),
                revision: 2,
                projects,
                next: None,
            },
        )
        .expect("catalog");
    state.refresh_project_statuses();
    state.select_project(worktree).expect("worktree");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let index = view.read_with(cx, |model, _| {
        model
            .listed_parents()
            .iter()
            .position(|project| project.id == root)
            .expect("listed")
    });
    click(cx, format!("project-row-{index}").leak());
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), Some(root));
    });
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
mod remote_server {
    use super::super::servers::{connect_remote, entry};
    use super::*;
    use crate::views::workspace::RestartServer;
    use muxy_app_core::settings::SidebarView;

    #[muxy_ui::test]
    fn the_restart_shortcut_leaves_a_paired_computer_running(cx: &mut TestAppContext) {
        let remote = ServerId::new();
        let project = ProjectId::new();
        let (boot, _, _remotes) = remote_boot(state_with_project(), vec![entry(remote, "box")]);
        let (view, cx) = launch(boot, cx);
        view.update_in(cx, |model, window, cx| {
            connect_local(model, cx);
            connect_remote(model, remote, vec![], &[(project, "/srv/app")], cx);
            model.select_project(project, cx);
            model.settings.servers[0].paired = Some(muxy_app_core::settings::PairedServer {
                hosts: vec!["studio.local".into()],
                port: 4097,
                fingerprint: "00".repeat(32),
                device: muxy_protocol::DeviceId::from_u128(3),
            });
            model.focus_active(window, cx);
        });
        redraw(cx);
        cx.dispatch_action(RestartServer);
        cx.run_until_parked();
        assert!(
            !cx.has_pending_prompt(),
            "a paired computer is not restarted"
        );
        view.update(cx, |model, _| model.settings.servers[0].paired = None);
        cx.dispatch_action(RestartServer);
        cx.run_until_parked();
        assert!(cx.has_pending_prompt(), "another server still asks");
    }

    #[muxy_ui::test]
    fn the_servers_list_stays_by_its_button_while_the_bar_is_hidden(cx: &mut TestAppContext) {
        let remote = ServerId::new();
        let (boot, _, _remotes) = remote_boot(state_with_project(), vec![entry(remote, "box")]);
        let (view, cx) = launch(boot, cx);
        cx.simulate_resize(size(px(1400.0), px(900.0)));
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            model.toggle_status_bar(cx);
        });
        click(cx, "remote-servers-section");
        redraw(cx);
        let button = cx.debug_bounds("remote-servers-section").expect("button");
        let list = cx.debug_bounds("remote-servers-popover").expect("list");
        assert!(
            list.left() <= button.right() && list.bottom() <= button.top(),
            "the list opens away from its button: {list:?} {button:?}"
        );
    }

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

    fn centre_x(cx: &mut VisualTestContext, selector: &str) -> runtime::Pixels {
        cx.debug_bounds(selector.to_string().leak())
            .unwrap_or_else(|| panic!("{selector}"))
            .center()
            .x
    }

    fn near(left: runtime::Pixels, right: runtime::Pixels) -> bool {
        (f32::from(left) - f32::from(right)).abs() <= 0.5
    }

    fn offline_beside_worktrees(
        cx: &mut TestAppContext,
    ) -> (
        Entity<AppModel>,
        &mut VisualTestContext,
        ServerId,
        ProjectId,
        tempfile::TempDir,
    ) {
        let (state, root, _, directory) = pruning_fixture();
        let remote = ServerId::new();
        let (boot, _, _remotes) = remote_boot(state, vec![entry(remote, "Build server")]);
        let (view, cx) = launch(boot, cx);
        cx.simulate_resize(size(px(1400.0), px(900.0)));
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            connect_remote(model, remote, vec![], &[], cx);
            model.set_host_filter(muxy_app_core::settings::HostFilter::All, cx);
            model.appearance.sidebar_expanded = true;
            model.appearance.agents_panel_visible = true;
            let generation = model.generation(remote);
            model.receive(
                (remote, generation, Update::Event(ClientEvent::Disconnected)),
                cx,
            );
        });
        redraw(cx);
        (view, cx, remote, root, directory)
    }

    #[muxy_ui::test]
    fn the_sidebar_controls_on_the_right_share_one_line(cx: &mut TestAppContext) {
        let (view, cx, remote, root, _directory) = offline_beside_worktrees(cx);
        for scale in [1.0, 1.4] {
            view.update(cx, |model, cx| {
                model.metrics = Metrics::new(scale);
                cx.notify();
            });
            redraw(cx);
            let line = centre_x(cx, &format!("project-worktrees-toggle-{root}"));
            for selector in [
                format!("sidebar-server-reconnect-{remote}"),
                "settings-button".into(),
                "agents-panel-hide".into(),
            ] {
                let x = centre_x(cx, &selector);
                assert!(
                    near(x, line),
                    "{selector} at {scale}: {x:?} beside {line:?}"
                );
            }
        }
    }

    #[muxy_ui::test]
    fn a_server_row_keeps_the_project_columns(cx: &mut TestAppContext) {
        let (view, cx, remote, root, _directory) = offline_beside_worktrees(cx);
        for scale in [1.0, 1.4] {
            view.update(cx, |model, cx| {
                model.metrics = Metrics::new(scale);
                cx.notify();
            });
            redraw(cx);
            let tile = cx
                .debug_bounds(format!("project-tile-{root}").leak())
                .expect("tile");
            let icon = cx
                .debug_bounds(format!("sidebar-server-icon-{remote}").leak())
                .expect("server icon");
            let name = cx
                .debug_bounds(format!("sidebar-server-name-{remote}").leak())
                .expect("server name");
            let gap = view.read_with(cx, |model, _| model.metrics.spacing3());
            assert!(near(icon.center().x, tile.center().x), "icon at {scale}");
            assert!(near(name.left(), tile.right() + gap), "name at {scale}");
        }
    }

    #[muxy_ui::test]
    fn a_server_row_keeps_its_name_by_dropping_the_state_word(cx: &mut TestAppContext) {
        let (view, cx, remote, root, _directory) = offline_beside_worktrees(cx);
        let mut word_dropped = Vec::new();
        for (scale, window, width) in [
            (1.0, 1400.0, Some(320.0)),
            (1.4, 720.0, None),
            (1.0, 720.0, Some(200.0)),
        ] {
            cx.simulate_resize(size(px(window), px(520.0)));
            let natural = cx.update(|window, cx| {
                view.update(cx, |model, cx| {
                    model.metrics = Metrics::new(scale);
                    model.appearance.sidebar_expanded_width = width;
                    cx.notify();
                    muxy_ui::testing::text_width(
                        window,
                        "Build server",
                        model.metrics.font_footnote(),
                        ".SystemUIFont",
                        runtime::FontWeight::SEMIBOLD,
                    )
                })
            });
            redraw(cx);
            let name = cx
                .debug_bounds(format!("sidebar-server-name-{remote}").leak())
                .expect("server name");
            let state = cx
                .debug_bounds(format!("sidebar-server-state-{remote}").leak())
                .expect("state");
            assert!(
                name.size.width >= natural,
                "at {scale} in {window}: {name:?} needs {natural:?}"
            );
            word_dropped.push(state.size.width < px(30.0 * scale));
        }
        assert_eq!(word_dropped, [false, true, true]);
        view.update(cx, |model, cx| model.reconnect_remote_server(remote, cx));
        redraw(cx);
        let dot = centre_x(cx, &format!("sidebar-server-state-{remote}"));
        let line = centre_x(cx, &format!("project-worktrees-toggle-{root}"));
        assert!(near(dot, line), "connecting: {dot:?} beside {line:?}");
    }

    #[muxy_ui::test]
    fn the_sidebar_footer_starts_on_the_project_column(cx: &mut TestAppContext) {
        let (view, cx, _remote, root, _directory) = offline_beside_worktrees(cx);
        for scale in [1.0, 1.4] {
            view.update(cx, |model, cx| {
                model.metrics = Metrics::new(scale);
                cx.notify();
            });
            redraw(cx);
            let column = centre_x(cx, &format!("project-tile-{root}"));
            let views = centre_x(cx, "sidebar-host-filter");
            assert!(
                near(views, column),
                "at {scale}: {views:?} beside {column:?}"
            );
            let button = cx.debug_bounds("sidebar-filter").expect("filter button");
            view.update_in(cx, AppModel::open_sidebar_filter);
            cx.executor().advance_clock(Duration::from_millis(1));
            redraw(cx);
            let field = cx
                .debug_bounds("sidebar-filter-field")
                .expect("filter field");
            assert!(
                (field.left() - button.left()).abs() <= px(1.0)
                    && (field.size.width - button.size.width).abs() <= px(2.0),
                "at {scale}: field {field:?} grows from {button:?}"
            );
            view.update(cx, AppModel::close_sidebar_filter);
            cx.executor().advance_clock(Duration::from_secs(1));
            redraw(cx);
        }
    }

    #[muxy_ui::test]
    fn the_filter_label_starts_where_the_names_do(cx: &mut TestAppContext) {
        let (view, cx, _remote, root, _directory) = offline_beside_worktrees(cx);
        for (tabs, name) in [
            (false, format!("project-name-{root}")),
            (true, format!("sidebar-server-name-{}", ServerId::local())),
        ] {
            view.update(cx, |model, cx| {
                model.appearance.sidebar_view = if tabs {
                    SidebarView::Tabs
                } else {
                    SidebarView::Projects
                };
                cx.notify();
            });
            for (scale, width) in [(1.0, None), (1.4, None), (1.0, Some(200.0))] {
                view.update(cx, |model, cx| {
                    model.metrics = Metrics::new(scale);
                    model.appearance.sidebar_expanded_width = width;
                    cx.notify();
                });
                redraw(cx);
                let name = cx.debug_bounds(name.clone().leak()).expect("name");
                let label = cx.debug_bounds("sidebar-filter-label").expect("label");
                assert!(
                    near(label.left(), name.left()),
                    "tabs {tabs} at {scale} {width:?}: {label:?} beside {name:?}"
                );
            }
        }
    }

    #[muxy_ui::test]
    fn the_offline_dot_sits_on_the_corner_of_the_server_icon(cx: &mut TestAppContext) {
        let (view, cx, remote, _root, _directory) = offline_beside_worktrees(cx);
        view.update_in(cx, AppModel::toggle_sidebar);
        for scale in [1.0, 1.4] {
            view.update(cx, |model, cx| {
                model.metrics = Metrics::new(scale);
                cx.notify();
            });
            redraw(cx);
            let icon = cx
                .debug_bounds(format!("sidebar-server-icon-{remote}").leak())
                .expect("server icon");
            let dot = cx
                .debug_bounds(format!("sidebar-server-lamp-{remote}").leak())
                .expect("dot");
            assert!(
                near(dot.center().x, icon.right()) && near(dot.center().y, icon.top()),
                "at {scale}: dot {dot:?} beside icon {icon:?}"
            );
        }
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
