use super::worktrees::{Sent, announce, connected, pruning_fixture};
use super::*;
use crate::views::menu::{Command, Item};
use crate::views::session_picker::LISTING_RETRIES;
use muxy_client::ClientError;
use muxy_core::shortcuts::ShortcutId;
use muxy_protocol::{ErrorCode, ErrorReply, Feature, ProjectSession, SessionStatus};
use muxy_ui::picker::Picker;

pub(super) fn apply_hidden(model: &mut AppModel, hidden: &[ProjectId], cx: &mut Context<AppModel>) {
    let revision = model.servers.local.catalog.dirty.max(1) + 1;
    let projects = model
        .state
        .projects()
        .iter()
        .filter(|project| project.server_id.is_local())
        .map(|project| {
            let mut descriptor = project.descriptor();
            descriptor.hidden = hidden.contains(&project.id);
            descriptor
        })
        .collect();
    let page = muxy_protocol::CatalogPage {
        server: muxy_protocol::ServerIdentity::from_u128(1),
        home_directory: local_home_directory(),
        revision,
        projects,
        next: None,
    };
    let generation = model.generation(ServerId::local());
    model.receive(local(generation, Update::Catalog(Ok(page))), cx);
}

pub(super) fn list_terminals(
    model: &mut AppModel,
    project: ProjectId,
    revision: u64,
    sessions: &[u64],
    cx: &mut Context<AppModel>,
) {
    let sessions = sessions
        .iter()
        .map(|id| ProjectSession {
            info: SessionInfo {
                id: SessionId::new(*id).expect("session"),
                project,
                directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
            },
            status: SessionStatus::Live,
            attached: true,
            owner: None,
            name: None,
        })
        .collect();
    let page = muxy_protocol::ProjectSessions {
        revision,
        sessions,
        next: None,
    };
    let update = Update::ProjectSessions {
        project,
        result: Ok(page),
    };
    let generation = model.generation(ServerId::local());
    model.receive(local(generation, update), cx);
}

fn requests(sent: &mut Sent) -> Vec<(ProjectId, bool)> {
    sent.take()
        .iter()
        .filter_map(|work| match work {
            Work::HideWorktree { project, hidden } => Some((*project, *hidden)),
            _ => None,
        })
        .collect()
}

fn answer(
    model: &mut AppModel,
    project: ProjectId,
    hidden: bool,
    result: Result<u64, ClientError>,
    cx: &mut Context<AppModel>,
) {
    let update = Update::WorktreeHidden {
        project,
        hidden,
        result,
    };
    let generation = model.generation(ServerId::local());
    model.receive(local(generation, update), cx);
}

fn hidden_picker(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Option<Entity<Picker>> {
    view.read_with(cx, |model, _| match &model.overlay {
        Some(Overlay::HiddenWorktrees(open)) => Some(open.picker.clone()),
        _ => None,
    })
}

fn find(items: &[Item], wanted: impl Fn(Command) -> bool + Copy) -> Option<bool> {
    items.iter().find_map(|item| {
        item.command()
            .is_some_and(wanted)
            .then(|| item.is_enabled())
            .or_else(|| find(item.submenu_items()?, wanted))
    })
}

#[muxy_ui::test]
fn a_hidden_worktree_leaves_every_list_except_while_it_is_open(cx: &mut TestAppContext) {
    let (state, root, [hidden, shown, _], _directory) = pruning_fixture();
    let (view, cx, _sent) = connected(state, cx);
    let switched_to = |worktree: ProjectId, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| model.select_project(root, cx));
        cx.simulate_keystrokes(ShortcutId::SwitchProject.definition().keys[0]);
        cx.simulate_input(&worktree.to_string());
        cx.simulate_keystrokes("enter");
        view.update(cx, |model, cx| {
            model.dismiss_overlay(cx);
            model.state.current_project_id() == Some(worktree)
        })
    };
    let listed = |worktree: ProjectId, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            let project = model.state.project(root).expect("project");
            [
                model
                    .listed_worktrees(root)
                    .iter()
                    .any(|child| child.id == worktree),
                model
                    .worktree_switcher_order(project)
                    .iter()
                    .any(|(child, _)| child.id == worktree),
                model
                    .move_destinations(root)
                    .iter()
                    .any(|(id, _)| *id == worktree),
            ]
        })
    };
    assert_eq!(listed(hidden, cx), [true; 3]);
    view.update(cx, |model, cx| apply_hidden(model, &[hidden], cx));
    assert_eq!(listed(hidden, cx), [false; 3]);
    assert_eq!(listed(shown, cx), [true; 3]);
    assert!(!switched_to(hidden, cx));
    assert!(switched_to(shown, cx));

    view.update(cx, |model, cx| model.select_project(hidden, cx));
    assert_eq!(
        listed(hidden, cx),
        [true; 3],
        "listed until the user leaves"
    );
    view.update(cx, |model, cx| {
        model.select_project(root, cx);
        let elsewhere = model.state.projects()[0].id;
        assert_ne!(elsewhere, root);
        model.select_project(elsewhere, cx);
        model.appearance.worktree_recent = vec![hidden, shown];
        assert_eq!(model.preferred_worktree(root), shown);
        model.navigate(false, cx);
        assert_eq!(model.state.current_project_id(), Some(root));
        model.navigate(false, cx);
        assert_eq!(
            model.state.current_project_id(),
            Some(shown),
            "going back skips the hidden worktree"
        );
        apply_hidden(model, &[], cx);
    });
    assert_eq!(listed(hidden, cx), [true; 3]);
    assert!(switched_to(hidden, cx));
}

#[muxy_ui::test]
fn hiding_the_open_worktree_goes_to_the_main_checkout_and_ends_nothing(cx: &mut TestAppContext) {
    let (mut state, root, [open, other, third], _directory) = pruning_fixture();
    state.open_terminal_tab(open).expect("tab");
    let pane = state.project(open).expect("worktree").tabs[0].panes[0].id;
    let session = SessionId::new(9).expect("session");
    state.set_pane_session(pane, Some(session)).expect("pane");
    state.select_project(open).expect("worktree");
    let (view, cx, mut sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        model.set_worktree_hidden(open, true, cx);
        assert_eq!(model.state.current_project_id(), Some(open), "not yet");
        assert_eq!(requests(&mut sent), [(open, true)]);

        let refused = ErrorReply {
            code: ErrorCode::PersistenceFailed,
            message: "disk full".into(),
        };
        answer(model, open, true, Err(ClientError::Server(refused)), cx);
        assert_eq!(model.state.current_project_id(), Some(open));
        assert_eq!(model.error.as_deref(), Some("disk full"));
        assert_eq!(model.notice, None);

        answer(model, open, true, Ok(2), cx);
        apply_hidden(model, &[open], cx);
        assert_eq!(model.state.current_project_id(), Some(root));
        assert!(model.notice.is_some() && model.notice_body.is_some());
        let tabs = &model.state.project(open).expect("kept").tabs;
        assert_eq!(tabs[0].panes[0].session(), Some(session));
        assert!(!sent.take().iter().any(|work| matches!(
            work,
            Work::Discard(..) | Work::MutateProject(_) | Work::EndAll(_)
        )));

        model.select_project(third, cx);
        answer(model, other, true, Ok(3), cx);
        assert_eq!(
            model.state.current_project_id(),
            Some(third),
            "hiding another worktree moves nobody"
        );
    });
}

#[muxy_ui::test]
fn hiding_is_offered_for_worktrees_of_a_connected_server_that_can_do_it(cx: &mut TestAppContext) {
    let (state, root, [worktree, hidden, _], _directory) = pruning_fixture();
    let (view, cx, mut sent) = connected(state, cx);
    let offered = |model: &AppModel, project: ProjectId| {
        let menu = model.project_menu(model.state.project(project).expect("project"));
        find(
            &menu,
            |command| matches!(command, Command::HideWorktree(id, true) if id == project),
        )
    };
    view.update(cx, |model, cx| {
        model.select_project(worktree, cx);
        announce(model, Vec::new(), cx);
        assert_eq!(offered(model, worktree), None);
        assert_eq!(model.hideable_worktree(), None);

        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        assert_eq!(offered(model, worktree), Some(true));
        assert_eq!(model.hideable_worktree(), Some(worktree));
        assert_eq!(offered(model, root), None);
        let list = |model: &AppModel| {
            let menu = model.project_menu(model.state.project(root).expect("project"));
            find(
                &menu,
                |command| matches!(command, Command::HiddenWorktrees(id) if id == root),
            )
        };
        assert_eq!(list(model), Some(false), "nothing is hidden yet");
        apply_hidden(model, &[hidden], cx);
        assert_eq!(list(model), Some(true));
        assert_eq!(offered(model, hidden), None, "it offers to unhide instead");

        model.disconnect(ServerId::local(), cx);
        assert_eq!(offered(model, worktree), Some(false));
        sent.take();
        model.set_worktree_hidden(worktree, true, cx);
        assert_eq!(requests(&mut sent), []);
    });
}

#[muxy_ui::test]
fn the_project_counts_terminals_in_hidden_worktrees_while_they_run(cx: &mut TestAppContext) {
    let (state, root, [first, second, shown], _directory) = pruning_fixture();
    let (view, cx, mut sent) = connected(state, cx);
    let mark: &'static str = format!("hidden-terminals-{root}").leak();
    let counted = |model: &AppModel| {
        model
            .hidden_terminals(root)
            .map(|hidden| (hidden.terminals, hidden.worktrees))
    };
    let mut asked = |model: &mut AppModel, revision, cx: &mut Context<AppModel>| {
        sent.take();
        model.receive_event(
            ServerId::local(),
            ClientEvent::SessionsChanged { revision },
            cx,
        );
        sent.take()
            .iter()
            .any(|work| matches!(work, Work::ProjectSessions { project } if *project == first))
    };
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        apply_hidden(model, &[first, second], cx);
        list_terminals(model, first, 1, &[], cx);
        assert_eq!(counted(model), None);
        assert!(asked(model, 5, cx), "a terminal started somewhere");
        list_terminals(model, first, 5, &[1, 2], cx);
        list_terminals(model, second, 5, &[3], cx);
        list_terminals(model, shown, 5, &[4], cx);
        assert_eq!(counted(model), Some((3, 2)));
    });
    for expanded in [false, true] {
        for wide in [false, true] {
            view.update(cx, |model, cx| {
                model.appearance.sidebar_expanded = wide;
                model.expanded_worktrees.clear();
                if expanded {
                    model.expanded_worktrees.insert(root);
                }
                cx.notify();
            });
            redraw(cx);
            assert!(cx.debug_bounds(mark).is_some(), "{expanded} {wide}");
        }
    }
    click(cx, mark);
    assert!(hidden_picker(&view, cx).is_some());
    view.update(cx, |model, cx| {
        assert_eq!(model.state.current_project_id(), Some(root));
        model.dismiss_overlay(cx);
        assert!(asked(model, 6, cx), "a terminal ended somewhere");
        list_terminals(model, first, 6, &[], cx);
        assert_eq!(counted(model), Some((1, 1)));
        assert!(asked(model, 7, cx), "a terminal changed somewhere");
        let failed = Err(ClientError::VersionUnsupported);
        model.receive_session_page(second, failed, cx);
        assert_eq!(
            counted(model),
            Some((1, 1)),
            "a failed count keeps the last"
        );
        apply_hidden(model, &[first], cx);
        assert_eq!(counted(model), None);
    });
    redraw(cx);
    assert!(cx.debug_bounds(mark).is_none());
}

#[muxy_ui::test]
fn a_failed_terminal_count_is_asked_for_again_a_few_times(cx: &mut TestAppContext) {
    let (state, root, [hidden, ..], _directory) = pruning_fixture();
    let (view, cx, mut sent) = connected(state, cx);
    let mut asked = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        sent.take()
            .iter()
            .filter(|work| matches!(work, Work::ProjectSessions { project } if *project == hidden))
            .count()
    };
    let fail = |cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            model.receive_session_page(hidden, Err(ClientError::VersionUnsupported), cx);
        });
    };
    let change = |revision, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            model.receive_event(
                ServerId::local(),
                ClientEvent::SessionsChanged { revision },
                cx,
            );
        });
    };
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        apply_hidden(model, &[hidden], cx);
        list_terminals(model, hidden, 1, &[1], cx);
    });
    asked(cx);
    change(5, cx);
    assert_eq!(asked(cx), 1);
    for delay in LISTING_RETRIES {
        fail(cx);
        assert_eq!(asked(cx), 0, "not at once");
        cx.executor().advance_clock(delay);
        assert_eq!(asked(cx), 1);
    }
    fail(cx);
    cx.executor().advance_clock(LISTING_RETRIES[2] * 10);
    assert_eq!(asked(cx), 0, "it gives up");

    change(6, cx);
    assert_eq!(asked(cx), 1);
    fail(cx);
    cx.executor().advance_clock(LISTING_RETRIES[0]);
    assert_eq!(asked(cx), 1, "a later change starts over");
    fail(cx);
    cx.executor().advance_clock(LISTING_RETRIES[1] / 2);
    change(7, cx);
    assert_eq!(asked(cx), 1);
    fail(cx);
    cx.executor().advance_clock(LISTING_RETRIES[0]);
    assert_eq!(asked(cx), 1);
    fail(cx);
    cx.executor().advance_clock(LISTING_RETRIES[1] / 2);
    assert_eq!(asked(cx), 0, "the earlier failure's timer is gone");
    cx.executor().advance_clock(LISTING_RETRIES[1] / 2);
    assert_eq!(asked(cx), 1);
    view.update(cx, |model, cx| {
        assert!(model.hidden_terminals(root).is_some());
        list_terminals(model, hidden, 7, &[], cx);
        assert_eq!(model.hidden_terminals(root), None);
    });
    cx.executor().advance_clock(LISTING_RETRIES[2] * 10);
    assert_eq!(asked(cx), 0, "an answer ends the retries");
}

#[muxy_ui::test]
fn return_does_not_unhide_a_worktree_whose_folder_is_gone(cx: &mut TestAppContext) {
    let (state, root, [hidden, ..], _directory) = pruning_fixture();
    let (view, cx, mut sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        apply_hidden(model, &[hidden], cx);
        let folder = &model.state.project(hidden).expect("worktree").directory;
        std::fs::remove_dir_all(folder).expect("delete the folder");
        model.open_hidden_worktrees(root, cx);
    });
    cx.run_until_parked();
    sent.take();
    cx.simulate_keystrokes("enter");
    assert_eq!(requests(&mut sent), []);
    assert!(hidden_picker(&view, cx).is_some());
    cx.simulate_keystrokes("alt-enter");
    assert!(
        hidden_picker(&view, cx).is_none(),
        "removing still works without the folder"
    );
}

#[muxy_ui::test]
fn opening_the_hidden_list_notices_a_deleted_folder(cx: &mut TestAppContext) {
    let (state, root, [hidden, ..], _directory) = pruning_fixture();
    let (view, cx, _sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        apply_hidden(model, &[hidden], cx);
        let status = |model: &AppModel| model.state.project(hidden).expect("worktree").status();
        assert_eq!(status(model), ProjectStatus::Available);
        let folder = &model.state.project(hidden).expect("worktree").directory;
        std::fs::remove_dir_all(folder).expect("delete the folder");

        model.open_hidden_worktrees(root, cx);

        assert_eq!(status(model), ProjectStatus::Missing);
    });
}

#[muxy_ui::test]
fn the_hidden_list_unhides_and_removes_with_the_keyboard(cx: &mut TestAppContext) {
    let (state, root, [first, second, _], _directory) = pruning_fixture();
    let (view, cx, mut sent) = connected(state, cx);
    let (first, second) = view.update(cx, |model, cx| {
        announce(model, vec![Feature::HIDDEN_WORKTREES], cx);
        apply_hidden(model, &[first, second], cx);
        model.select_project(root, cx);
        let hidden = model.hidden_worktrees(root);
        (hidden[0].id, hidden[1].id)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
    cx.simulate_input("hidden worktrees");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let picker = hidden_picker(&view, cx).expect("list");
    let rows: Vec<_> = picker.read_with(cx, |picker, _| {
        picker
            .items()
            .iter()
            .filter_map(|item| item.clone().row_data())
            .map(|row| row.id.to_string())
            .collect()
    });
    assert_eq!(rows, [first.to_string(), second.to_string()]);
    sent.take();
    cx.simulate_keystrokes("down enter");
    assert_eq!(requests(&mut sent), [(second, false)]);
    view.update(cx, |model, cx| {
        answer(model, second, false, Ok(3), cx);
        assert_eq!(model.notice, None);
        apply_hidden(model, &[first], cx);
    });
    cx.run_until_parked();
    assert!(hidden_picker(&view, cx).is_some());
    sent.take();
    cx.simulate_keystrokes("alt-enter");
    assert!(sent.take().iter().any(|work| matches!(
        work,
        Work::Git(muxy_protocol::GitRequest {
            project,
            action: muxy_protocol::GitAction::InspectRemoval
        }) if *project == first
    )));
    assert!(hidden_picker(&view, cx).is_none());

    view.update(cx, |model, cx| model.open_hidden_worktrees(root, cx));
    cx.run_until_parked();
    assert!(hidden_picker(&view, cx).is_some());
    view.update(cx, |model, cx| apply_hidden(model, &[], cx));
    cx.run_until_parked();
    assert!(
        hidden_picker(&view, cx).is_none(),
        "the list closes with its last worktree"
    );
}

#[muxy_ui::test]
fn an_expanded_project_still_reports_agents_in_its_hidden_worktrees(cx: &mut TestAppContext) {
    let (mut state, root, [worktree, ..], _directory) = pruning_fixture();
    state.open_terminal_tab(worktree).expect("tab");
    let pane = state.project(worktree).expect("worktree").tabs[0].panes[0].id;
    let session = SessionId::new(9).expect("session");
    state.set_pane_session(pane, Some(session)).expect("pane");
    state.select_project(root).expect("project");
    let (view, cx, _sent) = connected(state, cx);
    let dot: &'static str = format!("project-activity-{root}-blocked").leak();
    let reported = |hidden: &[ProjectId], cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            model.appearance.sidebar_expanded = true;
            model.expanded_worktrees.insert(root);
            apply_hidden(model, hidden, cx);
            model.servers.local.activity.loaded = true;
            model.receive_activity(
                ServerId::local(),
                Ok(muxy_protocol::ActivitySnapshot {
                    agents: vec![muxy_protocol::AgentActivity {
                        session,
                        project: worktree,
                        provider: muxy_protocol::AgentProvider::Claude,
                        state: muxy_protocol::AgentState::Blocked,
                        title: None,
                    }],
                    ..Default::default()
                }),
                cx,
            );
            cx.notify();
        });
        redraw(cx);
        cx.debug_bounds(dot).is_some()
    };
    assert!(!reported(&[], cx), "its own row shows it");
    assert!(reported(&[worktree], cx));
}
