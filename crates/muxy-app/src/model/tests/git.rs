use super::projects::two_projects;
use super::*;
use muxy_protocol::{GitAction, GitReply, GitRequest, ServerPath};
use muxy_ui::runtime;

pub(super) fn registered_current_project() -> (AppState, ProjectId) {
    let (mut state, _, project, _, _) = two_projects();
    while let Some(intent) = state.project_intents(ServerId::local()).first().cloned() {
        state
            .complete_project_intent(ServerId::local(), intent.operation, true)
            .expect("projects registered");
    }
    (state, project)
}

#[muxy_ui::test]
fn git_refreshes_coalesce_and_disconnected_mutations_are_not_queued(cx: &mut TestAppContext) {
    let (state, _, _, _, _) = two_projects();
    let project = state.current_project_id().expect("project");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        requests.try_iter().for_each(drop);
        for _ in 0..4 {
            model.git_request(project, GitAction::Summary, cx);
        }
        assert_eq!(
            requests
                .try_iter()
                .filter(|(_, work)| matches!(work, Work::Git(_)))
                .count(),
            1
        );
        model.disconnect(ServerId::local(), cx);
        requests.try_iter().for_each(drop);
        model.git_request(project, GitAction::DeleteBranch("branch".into()), cx);
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Git(_)))
        );
    });
}

#[muxy_ui::test]
fn stale_git_mutations_and_inspections_do_not_change_a_new_form(cx: &mut TestAppContext) {
    let (state, first, second, _, _) = two_projects();
    let (boot, _) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.git_request(first, GitAction::CreateBranch("old".into()), cx);
        model.select_project(second, cx);
        model.open_git_form(second, false, cx);
        model.receive_git(
            &GitRequest {
                project: first,
                action: GitAction::CreateBranch("old".into()),
            },
            Ok(GitReply::Done),
            cx,
        );
        assert!(matches!(model.overlay, Some(Overlay::GitForm(_))));
        model.git_request(first, GitAction::InspectRemoval, cx);
        model.open_git_form(second, false, cx);
        let expected = muxy_protocol::WorktreeRemoval {
            directory: ServerPath(b"/unused".to_vec()),
            device: 1,
            inode: 1,
            dirty: false,
            status: vec![],
            head: None,
            branch: None,
        };
        model.receive_git(
            &GitRequest {
                project: first,
                action: GitAction::InspectRemoval,
            },
            Ok(GitReply::Removal(expected)),
            cx,
        );
        assert!(matches!(model.overlay, Some(Overlay::GitForm(_))));
        assert!(!model.dialogs.is_open());
    });
}

#[muxy_ui::test]
fn unavailable_pull_request_status_explains_its_own_failure(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let info = GitAction::PullRequest(muxy_protocol::GitPullRequestAction::Info);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let summary = muxy_protocol::GitSummary {
            branch: Some("feature".into()),
            head: Some("abc".into()),
            ..muxy_protocol::GitSummary::default()
        };
        model.receive_git(
            &GitRequest {
                project,
                action: GitAction::Summary,
            },
            Ok(GitReply::Summary(Some(summary))),
            cx,
        );
        model.receive_git(
            &GitRequest {
                project,
                action: GitAction::DeleteBranch("old".into()),
            },
            Err(muxy_client::ClientError::Server(
                muxy_protocol::ErrorReply {
                    code: muxy_protocol::ErrorCode::BadRequest,
                    message: "branch is checked out".into(),
                },
            )),
            cx,
        );
        let mut pending = vec![GitRequest {
            project,
            action: info.clone(),
        }];
        while let Some(request) = pending.pop() {
            model.receive_git(
                &request,
                Err(muxy_client::ClientError::Server(
                    muxy_protocol::ErrorReply {
                        code: muxy_protocol::ErrorCode::BadRequest,
                        message: "gh is not signed in".into(),
                    },
                )),
                cx,
            );
            pending.extend(requests.try_iter().filter_map(|(_, work)| match work {
                Work::Git(request) if request.action == info => Some(request),
                _ => None,
            }));
        }
    });
    cx.simulate_accessibility_activation();
    let tree = accessibility_tree(cx);
    let id = accessibility_id("git-pr-unavailable".into());
    let chip = tree["nodes"]
        .as_object()
        .expect("nodes")
        .values()
        .find(|node| node["element_id"] == id)
        .expect("unavailable chip");
    let description = chip["aria"]["description"].as_str().unwrap_or_default();
    assert!(description.contains("gh is not signed in"), "{description}");
    assert!(
        !description.contains("branch is checked out"),
        "{description}"
    );
}

fn click_form(cx: &mut VisualTestContext, selector: &'static str) {
    redraw(cx);
    let bounds = cx.debug_bounds(selector).expect("control");
    let position = runtime::point(bounds.center().x, bounds.bottom() - px(10.0));
    cx.simulate_event(runtime::MouseDownEvent {
        position,
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.simulate_event(runtime::MouseUpEvent {
        position,
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
#[allow(
    clippy::too_many_lines,
    reason = "Exercise approval, submission, and persistence in one form lifecycle"
)]
fn worktree_form_reviews_hooks_validates_templates_and_saves_the_submitted_location(
    cx: &mut TestAppContext,
) {
    let (state, project) = registered_current_project();
    let (boot, requests) = stub_boot(state);
    let settings_path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let hooks = vec![muxy_protocol::WorktreeHook {
        command: "echo setup".into(),
        name: Some("Setup".into()),
        project: true,
    }];
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.git.projects.entry(project).or_default().disconnect();
        model.open_git_form(project, true, cx);
        model.receive_git(
            &GitRequest {
                project,
                action: GitAction::Branches,
            },
            Ok(GitReply::Branches(vec![])),
            cx,
        );
        model.receive_git(
            &GitRequest {
                project,
                action: GitAction::WorktreeHooks { teardown: false },
            },
            Ok(GitReply::WorktreeHooks(hooks.clone())),
            cx,
        );
    });
    cx.run_until_parked();
    cx.simulate_input("display-name");
    click_form(cx, "settings-field-git-branch");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("feature/custom");
    click_form(cx, "settings-field-git-name");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("Renamed worktree");
    click_form(cx, "settings-segment-worktree-location-template");
    click_form(cx, "settings-field-git-template");
    cx.simulate_input("../{branch}/../fixed");
    requests.try_iter().for_each(drop);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        !requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Git(_)))
    );
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("../trees/{branch}");
    click_form(cx, "settings-field-git-name");
    cx.simulate_keystrokes("shift-tab shift-tab shift-tab space");
    click_form(cx, "settings-field-git-name");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let request = requests
        .try_iter()
        .find_map(|(_, work)| match work {
            Work::Git(request) if matches!(request.action, GitAction::Worktree(_)) => Some(request),
            _ => None,
        })
        .expect("create worktree");
    let GitAction::Worktree(intent) = &request.action else {
        panic!("intent")
    };
    let options = intent.options.as_ref().expect("options");
    assert_eq!(options.name.as_deref(), Some("Renamed worktree"));
    assert_eq!(options.hooks.as_ref(), Some(&hooks));
    let muxy_protocol::WorktreeAction::Create {
        project: child,
        directory,
        branch,
        ..
    } = &intent.action
    else {
        panic!("create")
    };
    assert_eq!(
        branch, "feature/custom",
        "editing the name preserves a customized branch"
    );
    assert!(
        directory
            .to_path_buf()
            .expect("local path")
            .ends_with(std::path::Path::new("trees").join("feature-custom"))
    );
    let record = muxy_protocol::ProjectDescriptor {
        id: *child,
        directory: directory.clone(),
        name: "Renamed worktree".into(),
        home: false,
        icon: None,
        logo: None,
        color: "#ffffff".into(),
        kind: Some(muxy_protocol::ProjectKind::Worktree),
        parent_id: Some(project),
        hidden: false,
    };
    view.update(cx, |model, cx| {
        assert!(
            model.overlay.is_none(),
            "the form closes while the server works"
        );
        assert_eq!(model.worktree_creations(project).count(), 1);
        model.receive_git(&request, Ok(GitReply::Project(record)), cx);
        assert_eq!(model.worktree_creations(project).count(), 0);
    });
    let saved = muxy_app_core::settings::Settings::load(&settings_path).expect("settings");
    assert_eq!(
        saved.worktrees.projects[&project].path_template,
        "../trees/{branch}"
    );
}

fn focused_control(cx: &mut VisualTestContext) -> String {
    let tree = accessibility_tree(cx);
    let focus = tree["gpui_focus"].as_str().expect("focused node");
    let aria = &tree["nodes"][focus]["aria"];
    let label = aria["label"].as_str().expect("label");
    if matches!(label, "Template" | "Folder") {
        return format!("{} {label}", aria["role"].as_str().expect("role"));
    }
    label.to_owned()
}

fn check_form_cycle(cx: &mut VisualTestContext, first: &'static str, controls: &[&str]) {
    cx.simulate_accessibility_activation();
    click_form(cx, first);
    for &control in controls.iter().skip(1).chain(&controls[..1]) {
        cx.simulate_keystrokes("tab");
        assert_eq!(focused_control(cx), control, "Tab in {controls:?}");
    }
    for &control in controls.iter().rev() {
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(focused_control(cx), control, "Shift-Tab in {controls:?}");
    }
}

#[muxy_ui::test]
fn tab_cycles_enabled_controls_in_ssh_and_pair_forms(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.open_server_form(None, cx));
    let name = "settings-field-server-name";
    let mut ssh = vec![
        "Name",
        "Group",
        "Custom command",
        "SSH host",
        "User",
        "Port",
        "Identity file",
        "Browse…",
        "Log in with a password",
        "Cancel",
    ];
    check_form_cycle(cx, name, &ssh);
    click_form(cx, "settings-toggle-server-password-login");
    ssh.insert(9, "Password");
    check_form_cycle(cx, name, &ssh);
    cx.simulate_keystrokes("tab tab space");
    cx.simulate_input("ssh example");
    check_form_cycle(
        cx,
        name,
        &[
            "Name",
            "Group",
            "Custom command",
            "SSH command",
            "Test Connection",
            "Cancel",
            "Save",
        ],
    );
    cx.simulate_keystrokes("shift-tab escape");
    assert!(view.read_with(cx, |model, _| model.overlay.is_none()));
    view.update(cx, |model, cx| model.open_pair_form(None, cx));
    let link = "settings-field-pair-link";
    let mut pair = vec!["Pairing Link", "Name", "Group", "Cancel"];
    check_form_cycle(cx, link, &pair);
    cx.simulate_input("link");
    pair.push("Pair");
    check_form_cycle(cx, link, &pair);
    cx.simulate_keystrokes("shift-tab shift-tab enter");
    assert!(view.read_with(cx, |model, _| model.overlay.is_none()));
}

#[muxy_ui::test]
fn worktree_dropdown_dismissal_leaves_the_form_open(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.open_git_form(project, true, cx);
        let branches = ["main", "feature"].map(|name| muxy_protocol::GitBranch {
            name: name.into(),
            current: name == "main",
            checked_out: name == "main",
            default: name == "main",
        });
        model.receive_git(
            &GitRequest {
                project,
                action: GitAction::Branches,
            },
            Ok(GitReply::Branches(branches.into())),
            cx,
        );
    });
    let focus = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let Some(Overlay::GitForm(form)) = &view.read(cx).overlay else {
                panic!("dismissing the chooser closed the worktree form");
            };
            form.focused_input(window, cx)
        })
    };
    let check = |cx: &mut VisualTestContext, trigger| {
        for target in [None, Some("git-cancel"), Some(trigger)] {
            click_form(cx, trigger);
            assert_eq!(focus(cx), Some("chooser"));
            cx.simulate_input("feat");
            cx.run_until_parked();
            if let Some(target) = target {
                click_form(cx, target);
            } else {
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }
            assert!(cx.debug_bounds("worktree-branch").is_none());
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            assert_eq!(focus(cx), Some("chooser"), "{trigger} via {target:?}");
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            assert!(cx.debug_bounds("worktree-branch").is_none());
            assert!(
                muxy_ui::testing::accessibility_tree(cx)
                    .iter()
                    .any(|node| node["role"] == "ComboBox" && node["focused"] == true)
            );
        }
    };
    check(cx, "settings-picker-git-base");
    click_form(cx, "settings-segment-worktree-branch-mode-existing");
    check(cx, "settings-picker-git-existing");
}

#[muxy_ui::test]
fn activating_cancel_without_a_pointer_preserves_the_worktree_draft(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.open_git_form(project, true, cx));
    click_form(cx, "settings-field-git-name");
    cx.simulate_keystrokes("shift-tab");
    let cancel = cx.update(|window, cx| window.focused(cx).expect("cancel is focusable"));
    let activate_cancel = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| cancel.focus(window, cx));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };

    click_form(cx, "settings-field-git-name");
    cx.simulate_input("worktree-draft");
    click_form(cx, "settings-picker-git-base");
    assert!(cx.debug_bounds("worktree-branch").is_some());
    activate_cancel(cx);
    assert!(cx.debug_bounds("worktree-branch").is_none());
    assert!(
        muxy_ui::testing::accessibility_tree(cx)
            .iter()
            .any(|node| node["role"] == "TextInput" && node["value"] == "worktree-draft")
    );
    activate_cancel(cx);
    assert!(view.read_with(cx, |model, _| model.overlay.is_none()));
}

#[muxy_ui::test]
fn tab_cycles_enabled_controls_in_git_forms(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.open_git_form(project, true, cx);
    });
    let name = "settings-field-git-name";
    let mut controls = vec![
        "Name",
        "Create new branch",
        "Use existing branch",
        "Branch name",
        "Base branch",
        "Default",
        "RadioButton Template",
        "RadioButton Folder",
        "Cancel",
    ];
    check_form_cycle(cx, name, &controls);
    cx.simulate_input("feature");
    controls.push("Create");
    check_form_cycle(cx, name, &controls);
    click_form(cx, "settings-segment-worktree-location-template");
    controls.pop();
    controls.insert(8, "TextInput Template");
    check_form_cycle(cx, name, &controls);
    click_form(cx, "settings-segment-worktree-branch-mode-existing");
    click_form(cx, "settings-segment-worktree-location-folder");
    check_form_cycle(
        cx,
        name,
        &[
            "Name",
            "Create new branch",
            "Use existing branch",
            "Branch",
            "Default",
            "RadioButton Template",
            "RadioButton Folder",
            "TextInput Folder",
            "Choose Folder…",
            "Cancel",
        ],
    );
}

#[muxy_ui::test]
fn a_base_list_opened_while_branches_load_highlights_the_default_branch(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.open_git_form(project, true, cx);
    });
    cx.run_until_parked();
    click_form(cx, "settings-picker-git-base");
    view.update(cx, |model, cx| {
        let branches = ["feature", "main"].map(|name| muxy_protocol::GitBranch {
            name: name.into(),
            current: name == "main",
            checked_out: name == "main",
            default: name == "main",
        });
        model.receive_git(
            &GitRequest {
                project,
                action: GitAction::Branches,
            },
            Ok(GitReply::Branches(branches.into())),
            cx,
        );
    });
    cx.run_until_parked();
    let highlighted: Vec<_> = muxy_ui::testing::accessibility_tree(cx)
        .into_iter()
        .filter(|node| node["role"] == "MenuItem" && node["selected"] == true)
        .map(|node| node["label"].clone())
        .collect();
    assert_eq!(highlighted, ["main"]);
}

fn answer_git(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    current: &str,
) -> Vec<GitAction> {
    let mut mutations = Vec::new();
    for _ in 0..50 {
        let Some(request) = requests.try_iter().find_map(|(_, work)| match work {
            Work::Git(request) => Some(request),
            _ => None,
        }) else {
            return mutations;
        };
        let reply = match &request.action {
            GitAction::Summary => GitReply::Summary(Some(muxy_protocol::GitSummary {
                branch: Some(current.to_owned()),
                head: Some(current.to_owned()),
                ..Default::default()
            })),
            GitAction::Branches => GitReply::Branches(
                (0..40)
                    .map(|index| {
                        let name = format!("branch-{index:02}");
                        muxy_protocol::GitBranch {
                            current: name == current,
                            checked_out: name == current,
                            default: index == 0,
                            name,
                        }
                    })
                    .collect(),
            ),
            GitAction::Changes => GitReply::Changes(Vec::new()),
            GitAction::PullRequest(muxy_protocol::GitPullRequestAction::Info) => {
                GitReply::PullRequest(None)
            }
            GitAction::Watch => GitReply::Done,
            action => {
                mutations.push(action.clone());
                GitReply::Done
            }
        };
        view.update(cx, |model, cx| model.receive_git(&request, Ok(reply), cx));
        cx.run_until_parked();
    }
    panic!("Git requests kept coming")
}

fn highlighted_branch(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |model, cx| match &model.overlay {
        Some(Overlay::Git(picker)) => picker
            .picker
            .read(cx)
            .selected_row_id()
            .map(ToOwned::to_owned),
        _ => None,
    })
}

#[muxy_ui::test]
fn switching_branches_keeps_the_highlight_and_a_second_return_switches_nothing_else(
    cx: &mut TestAppContext,
) {
    let (state, project) = registered_current_project();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.git.branch_anchor.set(Some(runtime::Bounds::new(
            runtime::point(px(300.0), px(700.0)),
            size(px(40.0), px(20.0)),
        )));
        requests.try_iter().for_each(drop);
        model.open_git_picker(project, crate::views::git::Kind::Branches, cx);
    });
    cx.run_until_parked();
    assert_eq!(answer_git(&view, cx, &requests, "branch-00"), []);
    cx.simulate_keystrokes("up up up");
    cx.run_until_parked();
    assert_eq!(highlighted_branch(&view, cx).as_deref(), Some("branch-37"));

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(highlighted_branch(&view, cx).as_deref(), Some("branch-37"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        answer_git(&view, cx, &requests, "branch-37"),
        [GitAction::SwitchBranch("branch-37".into())]
    );
    assert_eq!(highlighted_branch(&view, cx).as_deref(), Some("branch-37"));

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(answer_git(&view, cx, &requests, "branch-37"), []);
}

#[muxy_ui::test]
fn a_press_on_a_git_status_item_can_be_cancelled_by_releasing_elsewhere(cx: &mut TestAppContext) {
    let (state, project) = registered_current_project();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        requests.try_iter().for_each(drop);
        model.open_git_picker(project, crate::views::git::Kind::Branches, cx);
    });
    cx.run_until_parked();
    assert_eq!(answer_git(&view, cx, &requests, "branch-00"), []);
    view.update(cx, AppModel::dismiss_overlay);

    for item in ["git-branch-status", "git-changes-status"] {
        redraw(cx);
        let at = cx.debug_bounds(item).expect(item).center();
        let away = at - runtime::point(px(0.0), px(200.0));
        for button in [runtime::MouseButton::Left, runtime::MouseButton::Right] {
            cx.simulate_mouse_down(at, button, Modifiers::none());
            cx.simulate_mouse_move(away, Some(button), Modifiers::none());
            cx.simulate_mouse_up(away, button, Modifiers::none());
            cx.simulate_keystrokes("space");
            cx.run_until_parked();
            view.read_with(cx, |model, _| {
                assert!(model.overlay.is_none(), "{item} {button:?}");
            });
        }

        click(cx, item);
        view.update(cx, |model, cx| {
            assert!(matches!(model.overlay, Some(Overlay::Git(_))), "{item}");
            model.dismiss_overlay(cx);
        });
    }
}

#[muxy_ui::test]
fn the_status_bar_opens_the_branch_list_while_git_works_and_ignores_commit_until_it_ends(
    cx: &mut TestAppContext,
) {
    let (state, project) = registered_current_project();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        requests.try_iter().for_each(drop);
        model.open_git_picker(project, crate::views::git::Kind::Branches, cx);
    });
    cx.run_until_parked();
    assert_eq!(answer_git(&view, cx, &requests, "branch-00"), []);
    view.update(cx, |model, cx| {
        model.dismiss_overlay(cx);
        let action = GitAction::Stage(vec![ServerPath::from("README.md")]);
        assert!(model.git_request(project, action, cx));
        assert!(model.git.projects[&project].busy());
    });

    click(cx, "git-branch-status");
    view.read_with(cx, |model, _| {
        assert!(matches!(
            &model.overlay,
            Some(Overlay::Git(picker)) if picker.kind == crate::views::git::Kind::Branches
        ));
    });
    cx.update(|window, cx| {
        view.update(cx, |model, cx| {
            model.dismiss_overlay(cx);
            model.open_ai_action(
                muxy_desktop_core::repository_actions::Action::Commit,
                window,
                cx,
            );
            assert_eq!(model.visible_error(), None);
            assert!(model.git.projects[&project].busy());
        });
    });
    assert_eq!(
        answer_git(&view, cx, &requests, "branch-00"),
        [GitAction::Stage(vec![ServerPath::from("README.md")])]
    );
}
