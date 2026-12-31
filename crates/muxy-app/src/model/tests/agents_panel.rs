use super::worktrees::{Sent, connected, pruning_fixture};
use super::*;
use crate::model::agents_panel::{
    AgentStatus, Entry, EntryKey, Placement, RunningAgent, starts_project_group,
};
use crate::model::webviews::panel_sessions::SavedPanel;
use muxy_app_core::settings::{
    AgentsPanelDensity, AgentsPanelDock, AgentsPanelGrouping, AgentsPanelIcon,
};
use muxy_core::shortcuts::ShortcutId;
use muxy_protocol::{
    ActivityEvent, ActivityKind, ActivitySnapshot, AgentActivity, AgentProvider, AgentState,
};
use muxy_ui::runtime::{self, Modifiers};

struct Fixture {
    root: ProjectId,
    worktree: ProjectId,
    panes: [PaneId; 4],
    sent: Sent,
}

fn agents(cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext, Fixture) {
    let (mut state, root, [worktree, ..], _directory) = pruning_fixture();
    let home = state
        .add_project(ServerId::local(), crate::test_support::directory())
        .expect("project");
    let operation = state.project_intents(ServerId::local())[0].operation;
    state
        .complete_project_intent(ServerId::local(), operation, true)
        .expect("acknowledged project");
    state.move_project(home, 0).expect("home first");
    let first_pane = |state: &AppState, project: ProjectId, tab: TabId| {
        state
            .project(project)
            .and_then(|project| project.tabs.iter().find(|entry| entry.id == tab))
            .map(|tab| tab.panes[0].id)
            .expect("pane")
    };
    let root_tab = state.open_terminal_tab(root).expect("tab");
    let root_pane = first_pane(&state, root, root_tab);
    let mirror = state
        .split_pane(root_pane, Direction::Right)
        .expect("split");
    let worktree_tab = state.open_terminal_tab(worktree).expect("tab");
    let worktree_pane = first_pane(&state, worktree, worktree_tab);
    let home_tab = state.open_terminal_tab(home).expect("tab");
    let home_pane = first_pane(&state, home, home_tab);
    state.select_project(root).expect("root");
    state.select_tab(root, root_tab).expect("tab");
    let session = |id| SessionId::new(id).expect("session");
    let agent = |id, state| AgentActivity {
        session: session(id),
        project: root,
        provider: AgentProvider::Claude,
        state,
        title: None,
    };
    let finished = |id, session, read| ActivityEvent {
        id,
        session,
        project: home,
        provider: AgentProvider::Claude,
        timestamp: 0,
        kind: ActivityKind::Completed,
        read,
    };
    let (view, cx, sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        let local = ServerId::local();
        model.receive_attached(local, root_pane, session(1), attachment(), true, cx);
        model.receive_attached(local, mirror, session(1), attachment(), false, cx);
        model.receive_attached(local, worktree_pane, session(2), attachment(), false, cx);
        model.receive_attached(local, home_pane, session(3), attachment(), false, cx);
        model.servers.local.activity.loaded = true;
        model.receive_activity(
            local,
            Ok(ActivitySnapshot {
                agents: vec![
                    agent(1, AgentState::Working),
                    agent(2, AgentState::Blocked),
                    agent(3, AgentState::Idle),
                    agent(4, AgentState::Blocked),
                ],
                events: vec![
                    finished(1, session(1), false),
                    finished(2, session(3), false),
                ],
                ..ActivitySnapshot::default()
            }),
            cx,
        );
    });
    (
        view,
        cx,
        Fixture {
            root,
            worktree,
            panes: [root_pane, mirror, worktree_pane, home_pane],
            sent,
        },
    )
}

#[muxy_ui::test]
fn the_panel_lists_each_shown_session_once_grouped_by_project(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let [root_pane, _, worktree_pane, home_pane] = fixture.panes;
    view.read_with(cx, |model, _| {
        let agents: Vec<_> = model
            .running_agents()
            .into_iter()
            .map(|agent| (agent.pane, agent.status))
            .collect();
        assert_eq!(
            agents,
            [
                (worktree_pane, AgentStatus::Blocked),
                (root_pane, AgentStatus::Working),
                (home_pane, AgentStatus::Completed),
            ],
            "a session in two panes counts once, a working agent's old finish is not \
             Completed, and an agent no pane shows is left out"
        );
    });
    view.update(cx, |model, _| {
        let home = project_id(&model.state);
        let entries = model.agents_panel_entries();
        let panes: Vec<_> = entries
            .iter()
            .map(|entry| match entry {
                Entry::Agent(agent) => agent.pane,
                Entry::Worktree { .. } | Entry::Group { .. } => unreachable!("agent rows"),
            })
            .collect();
        assert_eq!(
            panes,
            [home_pane, root_pane, worktree_pane],
            "agents follow sidebar order, with a worktree after its project"
        );
        assert!(
            (0..entries.len()).all(|index| starts_project_group(&entries, index)),
            "each project gets its own heading"
        );

        let resting = |pane, project, session, status| RunningAgent {
            server: ServerId::local(),
            session: SessionId::new(session).expect("session"),
            project,
            tab: model.state.project(project).expect("project").tabs[0].id,
            pane,
            provider: AgentProvider::Codex,
            status,
            finished_at: None,
            hidden: None,
            order: (0, 0),
        };
        let entries = model.agents_panel_entries_from(vec![
            resting(root_pane, fixture.root, 1, AgentStatus::Idle),
            resting(home_pane, home, 3, AgentStatus::Idle),
            resting(worktree_pane, fixture.root, 2, AgentStatus::Blocked),
        ]);
        let order: Vec<_> = entries
            .iter()
            .map(|entry| match entry {
                Entry::Agent(agent) => (agent.project, agent.status),
                Entry::Worktree { .. } | Entry::Group { .. } => unreachable!("agent rows"),
            })
            .collect();
        assert_eq!(
            order,
            [
                (home, AgentStatus::Idle),
                (fixture.root, AgentStatus::Blocked),
                (fixture.root, AgentStatus::Idle),
            ],
            "the most urgent agent leads its project"
        );
        assert_eq!(
            (0..entries.len())
                .map(|index| starts_project_group(&entries, index))
                .collect::<Vec<_>>(),
            [true, true, false]
        );

        model.appearance.agents_panel_grouping = AgentsPanelGrouping::Worktrees;
        let entries = model.agents_panel_entries();
        assert!(matches!(
            entries.as_slice(),
            [
                Entry::Worktree { project: first, counts: [0, 0, 1, 0] },
                Entry::Worktree { project: second, counts: [0, 1, 0, 0] },
                Entry::Worktree { project: third, counts: [1, 0, 0, 0] },
            ] if *first == home && *second == fixture.root && *third == fixture.worktree
        ));
        assert!(
            !starts_project_group(&entries, 0),
            "project rows have no headings"
        );
    });
}

#[muxy_ui::test]
fn a_collapsed_project_folds_its_agents_into_one_heading_with_their_counts(
    cx: &mut TestAppContext,
) {
    let (view, cx, fixture) = agents(cx);
    let shape = |model: &AppModel| {
        model
            .agents_panel_entries()
            .into_iter()
            .map(|entry| match entry {
                Entry::Agent(agent) => (agent.project, None),
                Entry::Group { project, counts } => (project, Some(counts)),
                Entry::Worktree { .. } => unreachable!("agent rows"),
            })
            .collect::<Vec<_>>()
    };
    view.update(cx, |model, cx| {
        let home = project_id(&model.state);
        model.toggle_agents_group(fixture.worktree, cx);
        assert_eq!(
            shape(model),
            [
                (home, None),
                (fixture.root, None),
                (fixture.worktree, Some([1, 0, 0, 0])),
            ],
            "a folded project still shows that its agent needs input"
        );
        assert!(
            model
                .settings
                .appearance
                .agents_panel_collapsed
                .contains(&fixture.worktree),
            "the fold is saved"
        );

        model.appearance.agents_panel_grouped = false;
        assert!(
            shape(model).iter().all(|(_, counts)| counts.is_none()),
            "without headings nothing can fold"
        );
        model.appearance.agents_panel_grouped = true;
    });
    view.update_in(cx, |model, window, cx| {
        let pane = model.active_pane();
        model.open_agents_entry(EntryKey::Group(fixture.worktree), window, cx);
        assert_eq!(
            model.active_pane(),
            pane,
            "opening a folded heading unfolds it without moving focus"
        );
        assert!(
            shape(model).iter().all(|(_, counts)| counts.is_none()),
            "the agents are back"
        );
        assert!(
            !model
                .appearance
                .agents_panel_collapsed
                .contains(&fixture.worktree)
        );
    });
}

#[muxy_ui::test]
fn a_heading_that_could_not_be_saved_unfolded_stays_selected(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update_in(cx, |model, window, cx| {
        model.toggle_agents_group(fixture.worktree, cx);
        std::fs::write(
            model.path.with_file_name("settings.toml"),
            "invalid settings",
        )
        .expect("corrupt file");
        model.open_agents_selection(window, cx);
        assert!(
            model
                .appearance
                .agents_panel_collapsed
                .contains(&fixture.worktree),
            "the failed save folds the project again"
        );
        assert_eq!(
            model.selected_agents_entry(&model.agents_panel_entries()),
            Some(EntryKey::Group(fixture.worktree)),
            "Return retries the same heading instead of opening another agent"
        );
    });
}

#[muxy_ui::test]
fn clicking_a_heading_folds_it_and_returns_focus_to_the_pane(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        model.focus_owner.request_active_pane();
        cx.notify();
    });
    for folded in [true, false] {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let heading = cx
            .debug_bounds(format!("agents-panel-heading-{}", fixture.worktree).leak())
            .expect("heading");
        cx.simulate_click(heading.center(), Modifiers::default());
        view.update_in(cx, |model, window, cx| {
            assert_eq!(
                model
                    .appearance
                    .agents_panel_collapsed
                    .contains(&fixture.worktree),
                folded
            );
            assert!(
                !model.agents_panel.focus.contains_focused(window, cx),
                "typing goes to the pane, not the panel"
            );
            assert_eq!(
                model.agents_panel.selected, None,
                "the clicked heading is not left highlighted beside the active one"
            );
        });
    }
}

#[muxy_ui::test]
fn idle_time_comes_from_the_last_finish_of_resting_agents(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let [root_pane, _, worktree_pane, home_pane] = fixture.panes;
    let finished_at = |model: &AppModel| {
        model
            .running_agents()
            .into_iter()
            .map(|agent| (agent.pane, agent.status, agent.finished_at))
            .collect::<Vec<_>>()
    };
    view.read_with(cx, |model, _| {
        assert_eq!(
            finished_at(model),
            [
                (worktree_pane, AgentStatus::Blocked, None),
                (root_pane, AgentStatus::Working, None),
                (home_pane, AgentStatus::Completed, Some(0)),
            ],
            "a working agent's earlier finish is not its idle time"
        );
    });
    let receive = |view: &Entity<AppModel>,
                   cx: &mut VisualTestContext,
                   revision,
                   home: AgentState,
                   events: Vec<ActivityEvent>| {
        view.update(cx, |model, cx| {
            let agent = |id, state| AgentActivity {
                session: SessionId::new(id).expect("session"),
                project: fixture.root,
                provider: AgentProvider::Claude,
                state,
                title: None,
            };
            model.receive_activity(
                ServerId::local(),
                Ok(ActivitySnapshot {
                    revision,
                    agents: vec![
                        agent(1, AgentState::Idle),
                        agent(2, AgentState::Idle),
                        agent(3, home),
                    ],
                    events,
                    tabs: Vec::new(),
                }),
                cx,
            );
        });
    };
    let attention = ActivityEvent {
        id: 3,
        session: SessionId::new(1).expect("session"),
        project: fixture.root,
        provider: AgentProvider::Claude,
        timestamp: 300,
        kind: ActivityKind::Attention,
        read: false,
    };
    receive(&view, cx, 2, AgentState::Idle, vec![attention]);
    view.read_with(cx, |model, _| {
        assert_eq!(
            finished_at(model),
            [
                (home_pane, AgentStatus::Idle, Some(0)),
                (root_pane, AgentStatus::Idle, None),
                (worktree_pane, AgentStatus::Idle, None),
            ],
            "an acknowledged finish keeps its time, and an attention request is not a finish"
        );
    });
    receive(&view, cx, 3, AgentState::Working, Vec::new());
    receive(&view, cx, 4, AgentState::Idle, Vec::new());
    view.read_with(cx, |model, _| {
        assert_eq!(
            finished_at(model).first(),
            Some(&(home_pane, AgentStatus::Idle, None)),
            "work that ends without a finish does not reuse the previous one"
        );
    });
}

#[muxy_ui::test]
fn the_collapsed_button_reports_the_most_urgent_agent(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let receive = |cx: &mut VisualTestContext, states: [AgentState; 3]| {
        view.update(cx, |model, cx| {
            let agents = states
                .into_iter()
                .zip(1..)
                .map(|(state, id)| AgentActivity {
                    session: SessionId::new(id).expect("session"),
                    project: fixture.root,
                    provider: AgentProvider::Claude,
                    state,
                    title: None,
                })
                .collect();
            let finished = ActivityEvent {
                id: 9,
                session: SessionId::new(2).expect("session"),
                project: fixture.root,
                provider: AgentProvider::Claude,
                timestamp: 0,
                kind: ActivityKind::Completed,
                read: false,
            };
            model.receive_activity(
                ServerId::local(),
                Ok(ActivitySnapshot {
                    agents,
                    events: vec![finished],
                    ..ActivitySnapshot::default()
                }),
                cx,
            );
            model.collapsed_agents_status()
        })
    };
    assert_eq!(
        receive(cx, [AgentState::Idle, AgentState::Idle, AgentState::Idle]),
        Some(AgentStatus::Completed),
        "an idle agent listed first does not hide a finished one"
    );
    assert_eq!(
        receive(
            cx,
            [AgentState::Blocked, AgentState::Idle, AgentState::Idle]
        ),
        Some(AgentStatus::Blocked),
        "a waiting agent outranks the others"
    );
}

#[muxy_ui::test]
fn the_active_card_prefers_the_focused_session_in_a_split_tab(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update(cx, |model, cx| {
        let active = |model: &AppModel| model.active_agents_entry(&model.agents_panel_entries());
        let local = ServerId::local();
        let session = |id| SessionId::new(id).expect("session");
        let key = |id| EntryKey::Agent(local, session(id));
        let [root_pane, mirror, ..] = fixture.panes;
        model.focus_pane(mirror, cx);
        assert_eq!(active(model), Some(key(1)), "mirrored panes share a card");
        model.receive_attached(local, mirror, session(4), attachment(), false, cx);
        assert_eq!(active(model), Some(key(4)));
        model.focus_pane(root_pane, cx);
        assert_eq!(
            active(model),
            Some(key(1)),
            "focus takes priority over urgency"
        );
        model.detach_terminal(mirror, cx);
        model.focus_pane(mirror, cx);
        assert_eq!(
            active(model),
            Some(key(1)),
            "a non-agent split still follows its tab"
        );
    });
}

#[muxy_ui::test]
fn the_active_card_follows_a_mirrored_session_from_another_tab(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update(cx, |model, cx| {
        let active = |model: &AppModel| model.active_agents_entry(&model.agents_panel_entries());
        let local = ServerId::local();
        let session = SessionId::new(1).expect("session");
        model.state.open_terminal_tab(fixture.root).expect("tab");
        let mirror = model.active_pane().expect("pane");
        model.receive_attached(local, mirror, session, attachment(), true, cx);
        assert_eq!(active(model), Some(EntryKey::Agent(local, session)));

        let plain = model
            .state
            .split_pane(mirror, Direction::Right)
            .expect("split");
        model.receive_attached(
            local,
            plain,
            SessionId::new(5).expect("session"),
            attachment(),
            true,
            cx,
        );
        assert_eq!(model.active_pane(), Some(plain));
        assert_eq!(
            active(model),
            Some(EntryKey::Agent(local, session)),
            "the active tab's sessions take priority over the card's representative tab"
        );
    });
}

#[muxy_ui::test]
fn the_shortcut_shows_and_focuses_then_hides_and_keys_open_only_live_panes(
    cx: &mut TestAppContext,
) {
    let (view, cx, fixture) = agents(cx);
    let [root_pane, _, worktree_pane, _] = fixture.panes;
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = false;
        model.focus_owner.request_active_pane();
        cx.notify();
    });
    cx.run_until_parked();
    let focused = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.update_in(cx, |model, window, cx| {
            model.agents_panel.focus.contains_focused(window, cx)
        })
    };

    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    view.read_with(cx, |model, _| {
        assert_eq!(model.agents_panel_placement(), Placement::Docked);
        assert!(model.agents_panel_shown());
    });
    assert!(focused(&view, cx), "a hidden panel shows with focus");
    cx.run_until_parked();
    assert!(
        focused(&view, cx),
        "focus is not handed back on the next frame"
    );

    cx.simulate_keystrokes("up down enter");
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), Some(fixture.root));
        assert_eq!(model.active_pane(), Some(root_pane));
    });
    assert!(!focused(&view, cx), "opening an agent focuses its pane");

    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    assert!(focused(&view, cx), "a shown panel takes focus first");
    view.read_with(cx, |model, _| assert!(model.agents_panel_shown()));
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    view.read_with(cx, |model, _| {
        assert!(!model.agents_panel_shown(), "a focused panel hides");
        assert!(!model.appearance.agents_panel_visible);
    });

    view.update(cx, |model, cx| {
        model.select_project(fixture.root, cx);
        model.detach_terminal(worktree_pane, cx);
    });
    view.update_in(cx, |model, window, cx| {
        model.open_agents_entry(
            EntryKey::Agent(ServerId::local(), SessionId::new(2).expect("session")),
            window,
            cx,
        );
        assert_eq!(
            model.state.current_project_id().expect("project"),
            fixture.root,
            "an agent whose pane is gone opens nothing"
        );
    });
}

#[muxy_ui::test]
fn an_auto_hiding_sidebar_docks_the_panel_and_the_shortcut_reveals_it(cx: &mut TestAppContext) {
    let (view, cx, _fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.sidebar_auto_hide = true;
        model.appearance.agents_panel_visible = false;
        model.focus_owner.request_active_pane();
        cx.notify();
    });
    cx.run_until_parked();

    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.agents_panel_placement(), Placement::Docked);
        assert!(model.sidebar_peeking(), "the shortcut reveals the sidebar");
        assert!(model.agents_panel_shown());
        assert!(model.overlay.is_none());
    });
    let island = cx.debug_bounds("sidebar-island").expect("island");
    let panel = cx
        .debug_bounds("agents-panel-docked-resize")
        .expect("the panel docks in the revealed sidebar");
    assert!(island.contains(&panel.center()));
    assert!(view.update_in(cx, |model, window, cx| {
        model.agents_panel.focus.contains_focused(window, cx)
    }));
}

#[muxy_ui::test]
fn a_collapsed_sidebar_opens_the_panel_as_a_popup_that_escape_closes(cx: &mut TestAppContext) {
    let (view, cx, _fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = false;
        cx.notify();
    });
    redraw(cx);
    assert!(
        cx.debug_bounds("agents-panel-button").is_some(),
        "the visible panel has a button while the sidebar is collapsed"
    );
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    view.read_with(cx, |model, _| {
        assert_eq!(model.agents_panel_placement(), Placement::Popup);
        assert!(matches!(model.overlay, Some(Overlay::Agents)));
        assert!(
            model.appearance.agents_panel_visible,
            "showing the popup keeps its button until the panel is hidden"
        );
    });
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |model, _| assert!(model.overlay.is_none()));

    redraw(cx);
    assert!(
        cx.debug_bounds("agents-panel-button").is_some(),
        "escape keeps the button after the first popup opening"
    );
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert!(
            model.appearance.agents_panel_visible,
            "escape closes the popup but keeps the button"
        );
    });
    view.update_in(cx, AppModel::hide_agents_panel);
    view.read_with(cx, |model, _| {
        assert!(
            !model.appearance.agents_panel_visible,
            "hiding the panel removes the button"
        );
    });
    view.update(cx, |model, cx| {
        model.change_preference(crate::model::preferences::Change::AgentsPanel(true), cx);
        assert!(model.overlay.is_none());
    });
    redraw(cx);
    let button = cx
        .debug_bounds("agents-panel-button")
        .expect("button")
        .center();
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    view.update(cx, |model, cx| {
        assert!(model.agents_panel_shown());
        model.change_preference(crate::model::preferences::Change::AgentsPanel(false), cx);
        assert!(!model.agents_panel_shown());
        assert!(model.overlay.is_none());
    });
    redraw(cx);
    cx.simulate_click(button, Modifiers::none());
    view.read_with(cx, |model, _| {
        assert!(!model.appearance.agents_panel_visible);
        assert!(
            !model.agents_panel_shown(),
            "the hidden button cannot reopen the popup"
        );
    });
}

#[muxy_ui::test]
fn right_agents_share_the_panel_host_without_losing_the_composer_draft(cx: &mut TestAppContext) {
    use muxy_app_core::settings::ComposerPresentation;
    use muxy_ui::panel::{PanelId, PanelMode, PanelPlacement, PanelPosition};

    let (view, cx, fixture) = agents(cx);
    view.update_in(cx, |model, window, cx| {
        model.set_agents_panel_dock(AgentsPanelDock::Right, window, cx);
        model.settings.composer.presentation = ComposerPresentation::Panel;
        model.toggle_composer(window, cx);
        assert!(!model.agents_panel_shown());
        assert!(!model.settings.appearance.agents_panel_visible);
    });
    cx.run_until_parked();
    cx.simulate_input("keep this draft");
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    view.update_in(cx, |model, window, cx| {
        assert!(model.agents_panel_shown());
        assert!(model.composer.view.is_none());
        assert_eq!(model.panels.len(), 1);
        model.toggle_composer(window, cx);
        let composer = model
            .composer
            .view
            .as_ref()
            .expect("reopened composer")
            .read(cx);
        assert_eq!(composer.input.read(cx).text(), "keep this draft");
        model.toggle_agents_panel(window, cx);
        let extension =
            PanelPlacement::new("test-extension", PanelPosition::Right, PanelMode::Pinned);
        model.place_panel(extension, cx);
        assert!(!model.agents_panel_shown());
        assert!(!model.appearance.agents_panel_visible);
        model.toggle_agents_panel(window, cx);
        assert!(
            model
                .panels
                .placement(&PanelId::new("test-extension"))
                .is_none()
        );
        assert!(model.agents_panel.focus.contains_focused(window, cx));
        model.select_project(fixture.worktree, cx);
        assert!(
            model.agents_panel_shown(),
            "Agents is global across project switches"
        );
        let home = project_id(&model.state);
        let saved = SavedPanel {
            owner: "test-extension".into(),
            kind: "right".into(),
            instance: None,
            position: PanelPosition::Right,
            data: serde_json::Value::Null,
        };
        model.webviews.panel_sessions.save(home, saved.clone());
        model.select_project(home, cx);
        assert!(model.agents_panel_shown());
        assert!(model.webviews.panel_sessions.pending.is_none());
        assert_eq!(model.webviews.panel_sessions.take(home), Some(saved));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    cx.simulate_keystrokes(ShortcutId::ToggleAgentsPanel.definition().keys[0]);
    view.read_with(cx, |model, _| {
        assert!(!model.agents_panel_shown());
        assert!(model.panels.is_empty());
    });
}

#[muxy_ui::test]
fn appearance_merges_keep_the_panel_host_in_sync_with_another_windows_dock_choice(
    cx: &mut TestAppContext,
) {
    let (view, cx, _fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.save_appearance(cx);
        for dock in [AgentsPanelDock::Right, AgentsPanelDock::Left] {
            let mut other = model.appearance.clone();
            other.agents_panel_dock = dock;
            other
                .save(&model.path.with_file_name("settings.toml"))
                .expect("other window's choice");
            model.appearance.tips_visible = !model.appearance.tips_visible;
            model.save_appearance(cx);
            assert_eq!(model.appearance.agents_panel_dock, dock);
            assert!(
                model.agents_panel_shown(),
                "merging a dock choice must not lose the panel"
            );
            assert_eq!(model.panels.is_empty(), dock == AgentsPanelDock::Left);
        }
    });
}

#[muxy_ui::test]
fn a_saved_floating_frame_stays_inside_a_smaller_window(cx: &mut TestAppContext) {
    let (view, cx, _fixture) = agents(cx);
    cx.simulate_resize(size(px(500.0), px(400.0)));
    view.update_in(cx, |model, window, cx| {
        model.set_agents_panel_detached(true, window, cx);
        assert_eq!(model.agents_panel_placement(), Placement::Floating);
        model.appearance.agents_panel_frame = Some([2000.0, -50.0, 5000.0, 10.0]);
        let [x, y, width, height] = model.agents_panel_frame(window.viewport_size());
        assert!(x >= 0.0 && y >= 0.0);
        assert!(x + width <= 500.0 && y + height <= 400.0);
        assert!(height >= crate::model::agents_panel::MIN_HEIGHT);

        model.appearance.agents_panel_frame = Some([f32::NAN, 0.0, f32::NAN, f32::INFINITY]);
        let frame = model.agents_panel_frame(window.viewport_size());
        assert!(
            frame.iter().all(|value| value.is_finite()),
            "a hand-edited nan in settings.toml falls back instead of crashing: {frame:?}"
        );
        model.appearance.agents_panel_frame = Some([2000.0, -50.0, 5000.0, 10.0]);

        let origin = runtime::point(px(100.0), px(100.0));
        model.begin_agents_panel_drag(None, origin, window, cx);
        model.move_agents_panel_drag(runtime::point(px(-900.0), px(900.0)), window, cx);
        model.finish_agents_panel_drag(cx);
        let [x, y, _, height] = model.agents_panel_frame(window.viewport_size());
        assert!(x.abs() < 0.01, "dragged past the left edge, it stops there");
        assert!(
            (y + height - 400.0).abs() < 0.01,
            "dragged past the edge, it stops there"
        );
        assert_eq!(
            model.settings.appearance.agents_panel_frame, model.appearance.agents_panel_frame,
            "the dropped frame is saved"
        );

        model.set_agents_panel_detached(false, window, cx);
        assert!(!model.settings.appearance.agents_panel_detached);
    });
}

#[muxy_ui::test]
fn the_floating_panel_moves_by_its_header_and_resizes_by_its_corner(cx: &mut TestAppContext) {
    let (view, cx, _fixture) = agents(cx);
    view.update_in(cx, |model, window, cx| {
        model.set_agents_panel_detached(true, window, cx);
        model.appearance.agents_panel_frame = Some([100.0, 100.0, 300.0, 300.0]);
    });
    let drag = |selector: &'static str,
                by: runtime::Point<runtime::Pixels>,
                cx: &mut VisualTestContext| {
        redraw(cx);
        let bounds = cx.debug_bounds(selector).expect(selector);
        let start = bounds.center();
        cx.simulate_mouse_down(start, runtime::MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            start + by,
            Some(runtime::MouseButton::Left),
            Modifiers::none(),
        );
        cx.simulate_mouse_up(start + by, runtime::MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    };
    let frame = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| model.settings.appearance.agents_panel_frame)
            .expect("saved frame")
    };
    drag(
        "agents-panel-resize",
        runtime::point(px(80.0), px(40.0)),
        cx,
    );
    let [x, y, width, height] = frame(&view, cx);
    assert!(
        (x - 100.0).abs() < 0.5 && (y - 100.0).abs() < 0.5,
        "resizing keeps the origin"
    );
    assert!(
        (width - 380.0).abs() < 0.5 && (height - 340.0).abs() < 0.5,
        "the corner resizes: {width}x{height}"
    );
    drag(
        "agents-panel-header",
        runtime::point(px(50.0), px(20.0)),
        cx,
    );
    let [x, y, width, _] = frame(&view, cx);
    assert!(
        (x - 150.0).abs() < 0.5 && (y - 120.0).abs() < 0.5,
        "the header moves it: {x},{y}"
    );
    assert!((width - 380.0).abs() < 0.5, "moving keeps the size");
}

#[muxy_ui::test]
fn normal_rows_add_a_details_line_and_compact_rows_fit_on_one(cx: &mut TestAppContext) {
    let (view, cx, _fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        cx.notify();
    });
    redraw(cx);
    let key = EntryKey::Agent(ServerId::local(), SessionId::new(1).expect("session"));
    let bounds = |cx: &mut VisualTestContext, selector: String| {
        cx.debug_bounds(selector.leak()).expect("bounds")
    };
    let row = bounds(cx, format!("agents-panel-row-{key}"));
    let title = bounds(cx, format!("agents-panel-title-{key}"));
    let details = bounds(cx, format!("agents-panel-details-{key}"));
    let status = bounds(cx, format!("agents-panel-status-{key}"));
    assert!(
        title.bottom() <= details.top(),
        "details sit under the title"
    );
    assert!(status.left() >= title.right() && status.right() <= row.right());
    assert!(
        cx.debug_bounds(format!("agents-panel-{key}-progress").leak())
            .is_some(),
        "a working agent shows the tab's progress glyph"
    );
    let normal = row.size.height;

    view.update(cx, |model, cx| {
        model.appearance.agents_panel_density = AgentsPanelDensity::Compact;
        cx.notify();
    });
    redraw(cx);
    let row = bounds(cx, format!("agents-panel-row-{key}"));
    let title = bounds(cx, format!("agents-panel-title-{key}"));
    assert!(
        row.size.height <= px(24.0) && row.size.height < normal,
        "compact rows are one short line: {row:?}"
    );
    assert!(
        title.size.width > row.size.width * 0.5,
        "the title gets the row's room: {title:?} in {row:?}"
    );
}

#[muxy_ui::test]
fn every_row_option_lays_out_the_same_at_either_density(cx: &mut TestAppContext) {
    let (view, cx, _fixture) = agents(cx);
    let local = ServerId::local();
    let working = EntryKey::Agent(local, SessionId::new(1).expect("session"));
    let finished = EntryKey::Agent(local, SessionId::new(3).expect("session"));
    let bounds = |cx: &mut VisualTestContext, selector: String| cx.debug_bounds(selector.leak());
    let render = |cx: &mut VisualTestContext,
                  update: &dyn Fn(&mut muxy_app_core::settings::Appearance)| {
        view.update(cx, |model, cx| {
            model.appearance.sidebar_expanded = true;
            model.appearance.agents_panel_visible = true;
            update(&mut model.appearance);
            cx.notify();
        });
        redraw(cx);
    };
    let mut headers = Vec::new();
    let mut glyphs = Vec::new();
    for density in [AgentsPanelDensity::Normal, AgentsPanelDensity::Compact] {
        render(cx, &|appearance| {
            appearance.agents_panel_density = density;
            appearance.agents_panel_icon = AgentsPanelIcon::Agent;
            appearance.agents_panel_project_colors = false;
            appearance.agents_panel_idle_time = true;
        });
        let plain = bounds(cx, format!("agents-panel-icon-{finished}")).expect("icon");
        render(cx, &|appearance| {
            appearance.agents_panel_project_colors = true;
        });
        let row = bounds(cx, format!("agents-panel-row-{finished}")).expect("row");
        let icon = bounds(cx, format!("agents-panel-icon-{finished}")).expect("icon");
        let status = bounds(cx, format!("agents-panel-status-{finished}")).expect("status");
        let idle = bounds(cx, format!("agents-panel-idle-{finished}")).expect("idle time");
        assert_eq!(
            icon, plain,
            "{density:?}: the color leaves the icon in place"
        );
        if density == AgentsPanelDensity::Normal {
            let color = bounds(cx, format!("agents-panel-color-{finished}")).expect("color");
            assert!(
                color.right() < icon.left(),
                "the color sits apart from the icon: {color:?} {icon:?}"
            );
            assert_eq!(
                color.top() - row.top(),
                row.bottom() - color.bottom(),
                "the color is centered on the row"
            );
            assert!(
                color.size.height > row.size.height * 0.5,
                "the color spans the row: {color:?} in {row:?}"
            );
            let details = bounds(cx, format!("agents-panel-details-{finished}")).expect("details");
            assert!(
                details.right() <= idle.left(),
                "the idle time isn't part of the details"
            );
        }
        assert!(
            status.right() <= idle.left(),
            "{density:?}: the idle time follows the status"
        );
        let edge = row.right() - idle.right();
        assert!(
            edge > px(0.0) && edge <= px(8.0),
            "{density:?}: the idle time sits at the far right: {idle:?} in {row:?}"
        );
        let working_status = bounds(cx, format!("agents-panel-status-{working}")).expect("glyph");
        assert_eq!(
            row.right() - working_status.right(),
            edge,
            "{density:?}: a glyph without a time sits as far right as a time"
        );
        headers.push(
            bounds(cx, "agents-panel-header".into())
                .expect("header")
                .size,
        );
        glyphs.push(status.size);
    }
    assert_eq!(headers[0], headers[1], "density only changes the rows");
    assert_eq!(glyphs[0], glyphs[1], "status glyphs keep one size");
}

#[muxy_ui::test]
fn a_compact_row_shows_only_its_icon(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        model.appearance.agents_panel_density = AgentsPanelDensity::Compact;
        model.appearance.agents_panel_grouped = false;
        model.appearance.agents_panel_project_colors = true;
        cx.notify();
    });
    redraw(cx);
    let key = EntryKey::Agent(ServerId::local(), SessionId::new(1).expect("session"));
    let bounds = |cx: &mut VisualTestContext, part: &str| {
        cx.debug_bounds(format!("agents-panel-{part}-{key}").leak())
    };
    assert!(bounds(cx, "icon").is_some(), "the agent icon shows");
    assert!(bounds(cx, "color").is_none(), "no color beside the icon");
    assert!(bounds(cx, "details").is_none(), "no second line");
    assert!(
        cx.debug_bounds(format!("agents-panel-heading-{}", fixture.root).leak())
            .is_none(),
        "ungrouped agents have no headings"
    );
}

#[muxy_ui::test]
fn an_idle_agents_time_sits_as_far_right_as_a_glyph(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let [_, _, _, home_pane] = fixture.panes;
    let local = ServerId::local();
    let working = EntryKey::Agent(local, SessionId::new(1).expect("session"));
    let finished = EntryKey::Agent(local, SessionId::new(3).expect("session"));
    let bounds = |cx: &mut VisualTestContext, selector: String| cx.debug_bounds(selector.leak());
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        model.appearance.agents_panel_idle_time = true;
        let mut snapshot = model.servers.local.activity.snapshot.clone();
        snapshot.revision += 1;
        for event in &mut snapshot.events {
            event.read = true;
        }
        model.receive_activity(local, Ok(snapshot), cx);
        model.set_pane_completed(home_pane, false);
        cx.notify();
    });
    redraw(cx);
    let row = bounds(cx, format!("agents-panel-row-{finished}")).expect("row");
    let idle = bounds(cx, format!("agents-panel-idle-{finished}")).expect("idle time");
    let working_status = bounds(cx, format!("agents-panel-status-{working}")).expect("glyph");
    assert!(
        bounds(cx, format!("agents-panel-status-{finished}")).is_none(),
        "an idle agent shows no glyph"
    );
    assert_eq!(
        row.right() - idle.right(),
        row.right() - working_status.right(),
        "with no glyph, the idle time takes the far right"
    );
}

#[muxy_ui::test]
fn rows_sit_under_their_project_heading_with_status_on_the_right(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        cx.notify();
    });
    redraw(cx);
    let key = EntryKey::Agent(ServerId::local(), SessionId::new(1).expect("session"));
    let bounds = |cx: &mut VisualTestContext, selector: String| {
        cx.debug_bounds(selector.leak()).expect("bounds")
    };
    let heading = bounds(cx, format!("agents-panel-heading-{}", fixture.root));
    let title = bounds(cx, format!("agents-panel-title-{key}"));
    let status = bounds(cx, format!("agents-panel-status-{key}"));
    assert!(heading.bottom() <= title.top());
    assert!(
        status.left() >= title.right(),
        "status sits right of the title"
    );
    let name = bounds(cx, "agents-panel-name".into());
    let hide = bounds(cx, "agents-panel-hide".into());
    assert_eq!(
        heading.left(),
        name.left(),
        "headings line up with the panel name"
    );
    assert_eq!(
        status.center().x,
        hide.center().x,
        "status lines up with the hide button"
    );
}

#[muxy_ui::test]
fn pressing_a_row_highlights_it_instead_of_the_agent_being_left(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let [root_pane, _, _, home_pane] = fixture.panes;
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        model.focus_pane(root_pane, cx);
        cx.notify();
    });
    redraw(cx);
    let home = EntryKey::Agent(ServerId::local(), SessionId::new(3).expect("session"));
    let row = cx
        .debug_bounds(format!("agents-panel-row-{home}").leak())
        .expect("row")
        .center();
    cx.simulate_mouse_down(row, runtime::MouseButton::Left, Modifiers::none());
    view.read_with(cx, |model, _| {
        let entries = model.agents_panel_entries();
        assert_eq!(
            model.selected_agents_entry(&entries),
            Some(home),
            "the pressed row lights up, not the active agent"
        );
    });
    cx.simulate_mouse_up(row, runtime::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_pane(), Some(home_pane));
        assert_eq!(
            model.active_agents_entry(&model.agents_panel_entries()),
            Some(home)
        );
    });
}

#[muxy_ui::test]
fn return_opens_the_agent_the_pointer_lights(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let [root_pane, _, _, home_pane] = fixture.panes;
    view.update_in(cx, |model, window, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        model.focus_pane(root_pane, cx);
        model.focus_agents_panel(window, cx);
        cx.notify();
    });
    redraw(cx);
    let home = EntryKey::Agent(ServerId::local(), SessionId::new(3).expect("session"));
    let row = cx
        .debug_bounds(format!("agents-panel-row-{home}").leak())
        .expect("row")
        .center();
    cx.simulate_keystrokes("down");
    cx.simulate_mouse_move(row, None, Modifiers::none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_pane(), Some(home_pane));
    });
}

#[muxy_ui::test]
fn reading_a_finish_keeps_the_row_in_place(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let local = ServerId::local();
    let session = |id| SessionId::new(id).expect("session");
    view.update(cx, |model, cx| {
        let tab = model.state.open_terminal_tab(fixture.root).expect("tab");
        let pane = model
            .state
            .project(fixture.root)
            .and_then(|project| project.tabs.iter().find(|entry| entry.id == tab))
            .expect("tab")
            .panes[0]
            .id;
        model.receive_attached(local, pane, session(5), attachment(), false, cx);
        let mut snapshot = model.servers.local.activity.snapshot.clone();
        snapshot.revision += 1;
        snapshot.agents = vec![
            AgentActivity {
                session: session(1),
                project: fixture.root,
                provider: AgentProvider::Claude,
                state: AgentState::Idle,
                title: None,
            },
            AgentActivity {
                session: session(5),
                project: fixture.root,
                provider: AgentProvider::Claude,
                state: AgentState::Idle,
                title: None,
            },
        ];
        snapshot.events = vec![ActivityEvent {
            id: 9,
            session: session(5),
            project: fixture.root,
            provider: AgentProvider::Claude,
            timestamp: 0,
            kind: ActivityKind::Completed,
            read: false,
        }];
        model.receive_activity(local, Ok(snapshot), cx);
    });
    let order = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            model
                .agents_panel_entries()
                .iter()
                .map(Entry::key)
                .collect::<Vec<_>>()
        })
    };
    let before = order(&view, cx);
    assert_eq!(
        before,
        [
            EntryKey::Agent(local, session(1)),
            EntryKey::Agent(local, session(5))
        ],
        "a finished agent doesn't jump ahead of a resting one"
    );
    view.update(cx, |model, cx| {
        let mut snapshot = model.servers.local.activity.snapshot.clone();
        snapshot.revision += 1;
        snapshot.events[0].read = true;
        model.receive_activity(local, Ok(snapshot), cx);
    });
    assert_eq!(order(&view, cx), before, "reading the finish moves nothing");
}

#[muxy_ui::test]
fn worktree_rows_expose_their_own_agent_counts(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_visible = true;
        model.appearance.agents_panel_grouping = AgentsPanelGrouping::Worktrees;
        cx.notify();
    });
    cx.simulate_accessibility_activation();
    let tree = accessibility_tree(cx);
    let nodes = tree["nodes"].as_object().expect("nodes");
    for (project, expected) in [
        (fixture.root, "1 Working"),
        (fixture.worktree, "1 Needs input"),
    ] {
        let id = format!("agents-panel-row-{}", EntryKey::Worktree(project));
        let id = accessibility_id(id);
        let row = nodes
            .values()
            .find(|node| node["element_id"] == id)
            .expect("worktree row");
        assert_eq!(row["aria"]["description"], expected);
    }
}

fn with_background_tabs(view: &Entity<AppModel>, cx: &mut VisualTestContext, root: ProjectId) {
    use muxy_protocol::AgentTab;
    let host = SessionId::new(1).expect("session");
    let gone = SessionId::new(99).expect("session");
    let tab = |id: &str, index: u16, state| AgentTab {
        id: id.into(),
        project: root,
        provider: AgentProvider::OpenCode,
        title: format!("Tab {id}"),
        state,
        shown_by: None,
        index: Some(index),
        hosts: vec![host],
        switch: Some(vec![0x18, b'1' + u8::try_from(index).expect("small")]),
        resume: Some(format!("opencode -s {id}")),
    };
    view.update(cx, |model, cx| {
        let mut snapshot = model.servers.local.activity.snapshot.clone();
        snapshot.revision += 1;
        snapshot.agents[0].provider = AgentProvider::OpenCode;
        snapshot.agents[0].title = Some("Tab ses_shown".into());
        snapshot.tabs = vec![
            AgentTab {
                shown_by: Some(host),
                ..tab("ses_shown", 0, AgentState::Working)
            },
            tab("ses_near", 1, AgentState::Working),
            AgentTab {
                switch: None,
                ..tab("ses_far", 12, AgentState::Idle)
            },
            AgentTab {
                switch: None,
                resume: None,
                ..tab("ses_stuck", 13, AgentState::Idle)
            },
            AgentTab {
                shown_by: Some(gone),
                hosts: vec![gone, host],
                ..tab("ses_handed", 3, AgentState::Idle)
            },
            AgentTab {
                hosts: vec![gone],
                ..tab("ses_unhosted", 2, AgentState::Working)
            },
        ];
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
    });
}

fn panel_titles(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |model, _| {
        model
            .agents_panel_entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Agent(agent) => Some(model.agent_title(agent)),
                Entry::Worktree { .. } | Entry::Group { .. } => None,
            })
            .collect()
    })
}

fn show_tab(view: &Entity<AppModel>, cx: &mut VisualTestContext, shown: &str) {
    view.update(cx, |model, cx| {
        let host = SessionId::new(1).expect("session");
        let mut snapshot = model.servers.local.activity.snapshot.clone();
        snapshot.revision += 1;
        snapshot.agents[0].title = Some(format!("Tab {shown}"));
        for tab in &mut snapshot.tabs {
            if tab.shown_by == Some(host) {
                tab.shown_by = None;
            }
            if tab.id == shown {
                tab.shown_by = Some(host);
            }
        }
        model.receive_activity(ServerId::local(), Ok(snapshot), cx);
    });
}

#[muxy_ui::test]
fn background_tabs_join_their_host_in_tab_bar_order(cx: &mut TestAppContext) {
    let (view, cx, fixture) = agents(cx);
    let [root_pane, ..] = fixture.panes;
    with_background_tabs(&view, cx, fixture.root);
    view.update(cx, |model, cx| {
        let rows: Vec<_> = model
            .running_agents()
            .into_iter()
            .filter(|agent| agent.pane == root_pane)
            .map(|agent| {
                (
                    model.agent_title(&agent),
                    agent.hidden.is_some(),
                    agent.status,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Tab ses_shown".to_owned(), false, AgentStatus::Working),
                ("Tab ses_near".to_owned(), true, AgentStatus::Working),
                ("Tab ses_handed".to_owned(), true, AgentStatus::Idle),
                ("Tab ses_far".to_owned(), true, AgentStatus::Idle),
                ("Tab ses_stuck".to_owned(), true, AgentStatus::Idle),
            ],
            "the shown tab is the pane's own row, a lost terminal's tab moves under the host, \
             a tab no pane here can reach is left out, and urgency then tab order sorts them"
        );
        model.focus_pane(root_pane, cx);
        assert_eq!(
            model.active_agents_entry(&model.agents_panel_entries()),
            Some(EntryKey::Agent(
                ServerId::local(),
                SessionId::new(1).expect("session")
            )),
            "the focused pane marks the tab it shows, not its background tabs"
        );
    });
    let before = panel_titles(&view, cx);
    show_tab(&view, cx, "ses_near");
    assert_eq!(
        panel_titles(&view, cx),
        before,
        "the host showing another tab moves no row"
    );
}

#[muxy_ui::test]
fn background_tabs_open_with_the_input_or_command_their_server_gives(cx: &mut TestAppContext) {
    use crate::boot::Work;
    use crate::model::agents_panel::hidden_key;

    let (view, cx, mut fixture) = agents(cx);
    let [root_pane, ..] = fixture.panes;
    with_background_tabs(&view, cx, fixture.root);
    fixture.sent.take();
    let local = ServerId::local();
    let tabs = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            model.state.project(fixture.root).expect("root").tabs.len()
        })
    };
    let before = tabs(&view, cx);
    let open = |view: &Entity<AppModel>, cx: &mut VisualTestContext, id: &str| {
        view.update_in(cx, |model, window, cx| {
            let key = hidden_key(AgentProvider::OpenCode, fixture.root, id);
            model.open_agents_entry(EntryKey::Hidden(local, key), window, cx);
        });
    };

    open(&view, cx, "ses_near");
    assert!(
        fixture
            .sent
            .take()
            .iter()
            .any(|work| matches!(work, Work::Input(_, keys) if keys == &[0x18, b'2'])),
        "the host types the switch input"
    );
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_pane(), Some(root_pane));
        assert_eq!(
            model.active_agents_entry(&model.agents_panel_entries()),
            Some(EntryKey::Hidden(
                local,
                hidden_key(AgentProvider::OpenCode, fixture.root, "ses_near")
            )),
            "the clicked tab stays active while its host still shows the old one"
        );
        let entries = model.agents_panel_entries();
        let switching = model.switching_agent_tab(&entries);
        let background: Vec<_> = entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Agent(agent) if agent.pane == root_pane => Some((
                    model.agent_title(agent),
                    crate::model::agents_panel::in_background(agent, switching.as_ref()),
                )),
                _ => None,
            })
            .filter(|(title, _)| title == "Tab ses_shown" || title == "Tab ses_near")
            .collect();
        assert_eq!(
            background,
            [
                ("Tab ses_shown".to_owned(), true),
                ("Tab ses_near".to_owned(), false)
            ],
            "the rows swap which one reads as shown as soon as the switch starts"
        );
    });
    assert_eq!(tabs(&view, cx), before);
    show_tab(&view, cx, "ses_near");
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.active_agents_entry(&model.agents_panel_entries()),
            Some(EntryKey::Agent(local, SessionId::new(1).expect("session"))),
            "once shown, the tab is its terminal's own row"
        );
    });

    open(&view, cx, "ses_far");
    view.read_with(cx, |model, _| {
        let project = model.state.project(fixture.root).expect("root");
        assert_eq!(
            project.tabs.len(),
            before + 1,
            "a tab it can't switch to resumes"
        );
        let pane = project.tabs.last().expect("new tab").panes[0].id;
        assert_eq!(
            model.state.startup_command(pane),
            Some("opencode -s ses_far")
        );
    });

    open(&view, cx, "ses_stuck");
    assert_eq!(
        tabs(&view, cx),
        before + 1,
        "a tab with neither opens nothing"
    );
}

#[muxy_ui::test]
fn a_switch_from_another_project_waits_for_the_host_and_is_rechecked(cx: &mut TestAppContext) {
    use crate::boot::Work;
    use crate::model::agents_panel::hidden_key;

    let (view, cx, mut fixture) = agents(cx);
    let [root_pane, ..] = fixture.panes;
    with_background_tabs(&view, cx, fixture.root);
    let local = ServerId::local();
    let session = SessionId::new(1).expect("session");
    let open_from_home = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.update_in(cx, |model, window, cx| {
            model.grids.remove(&root_pane);
            let home = project_id(&model.state);
            model.select_project(home, cx);
            let key = EntryKey::Hidden(
                local,
                hidden_key(AgentProvider::OpenCode, fixture.root, "ses_near"),
            );
            model.open_agents_entry(key, window, cx);
            assert_eq!(model.active_pane(), Some(root_pane));
        });
    };
    let switched = |sent: &mut Sent| {
        sent.take()
            .iter()
            .any(|work| matches!(work, Work::Input(_, keys) if keys == &[0x18, b'2']))
    };

    open_from_home(&view, cx);
    fixture.sent.take();
    view.update(cx, |model, cx| {
        model.receive_attached(local, root_pane, session, attachment(), true, cx);
    });
    assert!(
        switched(&mut fixture.sent),
        "the switch waits for the host to attach"
    );

    open_from_home(&view, cx);
    show_tab(&view, cx, "ses_near");
    fixture.sent.take();
    view.update(cx, |model, cx| {
        model.receive_attached(local, root_pane, session, attachment(), true, cx);
    });
    assert!(
        !switched(&mut fixture.sent),
        "a tab its host already shows by then isn't switched to again"
    );

    show_tab(&view, cx, "ses_shown");
    open_from_home(&view, cx);
    view.update(cx, |model, cx| {
        let home = project_id(&model.state);
        model.select_project(home, cx);
    });
    fixture.sent.take();
    view.update(cx, |model, cx| {
        model.receive_attached(local, root_pane, session, attachment(), true, cx);
    });
    assert!(
        !switched(&mut fixture.sent),
        "a switch the user moved away from before the host attached is dropped"
    );
}

#[test]
fn background_tab_keys_are_scoped_to_their_agent_and_project() {
    use crate::model::agents_panel::hidden_key;
    let (one, two) = (ProjectId::new(), ProjectId::new());
    let key = |provider, project| hidden_key(provider, project, "ses_1");
    assert_ne!(
        key(AgentProvider::OpenCode, one),
        key(AgentProvider::OpenCode, two)
    );
    assert_ne!(
        key(AgentProvider::OpenCode, one),
        key(AgentProvider::Claude, one)
    );
    assert_eq!(
        key(AgentProvider::OpenCode, one),
        key(AgentProvider::OpenCode, one)
    );
}

#[test]
fn releasing_the_scrollbar_preserves_a_same_frame_keyboard_selection() {
    let mut app = TestAppContext::single();
    let (view, cx, _fixture) = agents(&mut app);
    view.update_in(cx, |model, window, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.agents_panel_docked_height = Some(140.0);
        model.appearance.agents_panel_grouped = true;
        model.appearance.agents_panel_grouping = AgentsPanelGrouping::Agents;
        model.appearance.agents_panel_visible = true;
        model.focus_agents_panel(window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    let target = view.update_in(cx, |model, window, cx| {
        let entries = model.agents_panel_entries();
        let last = entries.len() - 1;
        model.agents_panel.selected = Some(entries[last - 1].key());
        let target = last
            + (0..=last)
                .filter(|index| starts_project_group(&entries, *index))
                .count();
        assert!(model.agents_panel.scroll.bottom_item() < target);
        let pointer = model.agents_panel.scroll.bounds().origin;
        model.begin_agents_panel_scroll_drag(pointer.y, 1.0, cx);
        model.move_agents_selection(1, cx);
        assert_eq!(model.agents_panel.selected, Some(entries[last].key()));
        model.move_agents_panel_drag(pointer, window, cx);
        model.finish_agents_panel_drag(cx);
        target
    });
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.agents_panel.scroll.bottom_item(), target);
    });
    app.quit();
}
