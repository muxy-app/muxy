use muxy_app_core::settings::{Appearance, HostFilter, SidebarView};
use muxy_core::shortcuts::ShortcutId;
use muxy_protocol::{
    AgentActivity, AgentProvider, AgentState, GitAction, OperationId, ProgressState, ServerPath,
    SessionProgress, TerminalProgress, WorktreeAction, WorktreeIntent,
};
use muxy_ui::runtime::{TestAppContext, VisualTestContext};

use super::hidden_worktrees::{apply_hidden, list_terminals};
use super::sidebar_filter::{
    Places, delete_folder, filter, places, press, typed_reaches_the_terminal, write,
};
use super::worktrees::{Sent, connected, pruning_fixture};
use super::*;
use crate::model::tab_list::TabListRow;

fn open(
    change: impl FnOnce(&mut Appearance),
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, Places, &mut VisualTestContext) {
    sidebar_filter::open(
        |appearance| {
            appearance.sidebar_view = SidebarView::Tabs;
            change(appearance);
        },
        cx,
    )
}

fn open_state(
    state: AppState,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext, Sent) {
    let (view, cx, sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_view = SidebarView::Tabs;
        model.appearance.sidebar_expanded = true;
        cx.notify();
    });
    redraw(cx);
    (view, cx, sent)
}

#[derive(Debug, PartialEq)]
enum Listed {
    Server(ServerId),
    Label(ProjectId, usize),
    Creating(String),
    Tab(ProjectId),
}

fn rows(model: &AppModel, cx: &runtime::App) -> Vec<Listed> {
    model
        .tab_list(cx)
        .into_iter()
        .map(|row| match row {
            TabListRow::Server(server) => Listed::Server(server),
            TabListRow::Group(group) => Listed::Label(group.project.id, group.count),
            TabListRow::Creating { name, .. } => Listed::Creating(name.into()),
            TabListRow::Tab(tab) => Listed::Tab(model.tab_project(tab.id).expect("project").id),
        })
        .collect()
}

fn listed(view: &Entity<AppModel>, cx: &VisualTestContext) -> Vec<Listed> {
    view.read_with(cx, rows)
}

fn without_tabs(mut state: AppState) -> AppState {
    let open: Vec<_> = state
        .projects()
        .iter()
        .flat_map(|project| project.tabs.iter().map(|tab| (project.id, tab.id)))
        .collect();
    for (project, tab) in open {
        state.close_tab(project, tab).expect("close");
    }
    state
}

fn first_tab(model: &AppModel, project: ProjectId) -> TabId {
    model.state.project(project).expect("project").tabs[0].id
}

fn drawn(name: String, cx: &mut VisualTestContext) -> bool {
    redraw(cx);
    cx.debug_bounds(name.leak()).is_some()
}

fn give_session(state: &mut AppState, project: ProjectId, id: u64) {
    let pane = state.project(project).expect("project").tabs[0].panes[0].id;
    state
        .set_pane_session(pane, SessionId::new(id))
        .expect("session");
}

fn work(model: &mut AppModel, session: u64, state: ProgressState, cx: &mut Context<AppModel>) {
    model.receive_progress(
        ServerId::local(),
        SessionId::new(session).expect("session"),
        SessionProgress {
            progress: Some(TerminalProgress {
                state,
                percent: None,
            }),
            completed: 0,
        },
        cx,
    );
}

fn wait_for_input(model: &mut AppModel, sessions: &[(u64, ProjectId)], cx: &mut Context<AppModel>) {
    model.servers.local.activity.loaded = true;
    model.receive_activity(
        ServerId::local(),
        Ok(muxy_protocol::ActivitySnapshot {
            agents: sessions
                .iter()
                .map(|(session, project)| AgentActivity {
                    session: SessionId::new(*session).expect("session"),
                    project: *project,
                    provider: AgentProvider::Claude,
                    state: AgentState::Blocked,
                    title: None,
                })
                .collect(),
            ..Default::default()
        }),
        cx,
    );
}

fn intent(action: WorktreeAction) -> WorktreeIntent {
    WorktreeIntent {
        options: None,
        operation: OperationId::new(),
        action,
    }
}

fn remove(model: &mut AppModel, worktree: ProjectId, cx: &mut Context<AppModel>) {
    let expected = muxy_protocol::WorktreeRemoval {
        directory: ServerPath(b"/tmp/old".to_vec()),
        device: 1,
        inode: 1,
        dirty: false,
        status: Vec::new(),
        head: None,
        branch: None,
    };
    model.git_request(
        worktree,
        GitAction::Worktree(intent(WorktreeAction::Remove { expected })),
        cx,
    );
}

#[muxy_ui::test]
fn only_places_with_open_tabs_are_listed_each_project_before_its_worktrees(
    cx: &mut TestAppContext,
) {
    let (view, places, cx) = open(|_| (), cx);
    assert_eq!(
        listed(&view, cx),
        [
            Listed::Label(places.muxy, 1),
            Listed::Tab(places.muxy),
            Listed::Label(places.login, 1),
            Listed::Tab(places.login),
            Listed::Label(places.vito, 1),
            Listed::Tab(places.vito),
        ]
    );
    view.update(cx, |model, cx| {
        let tab = first_tab(model, places.muxy);
        model.state.close_tab(places.muxy, tab).expect("close");
        assert_eq!(rows(model, cx)[0], Listed::Label(places.login, 1));
    });
}

#[muxy_ui::test]
fn a_folded_group_stays_folded_until_one_of_its_tabs_is_chosen(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    click(cx, format!("tab-group-project-{}", places.login).leak());
    let folded = |cx: &VisualTestContext| {
        view.read_with(cx, |model, cx| {
            !rows(model, cx).contains(&Listed::Tab(places.login))
        })
    };
    assert!(folded(cx));
    view.read_with(cx, |model, _| {
        assert!(
            Appearance::load(&model.path.with_file_name("settings.toml"))
                .expect("saved")
                .sidebar_folded
                .contains(&places.login)
        );
    });
    view.update(cx, |model, cx| {
        let tab = first_tab(model, places.vito);
        model.select_tab(tab, cx);
    });
    redraw(cx);
    assert!(folded(cx));

    view.update(cx, |model, cx| {
        let tab = first_tab(model, places.login);
        model.select_tab(tab, cx);
    });
    redraw(cx);
    assert!(!folded(cx));
}

#[muxy_ui::test]
fn the_filter_shows_matching_tabs_of_folded_groups_and_opens_the_first(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    view.update(cx, |model, cx| {
        model.set_group_folded(places.login, true, cx);
    });
    filter(cx);
    write("mux login", cx);
    assert_eq!(
        listed(&view, cx),
        [Listed::Label(places.login, 1), Listed::Tab(places.login)]
    );
    press("enter", cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_tab(), Some(first_tab(model, places.login)));
    });
    assert!(typed_reaches_the_terminal(&view, cx));
}

#[muxy_ui::test]
fn arrows_move_through_the_list_and_fold_its_groups(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    filter(cx);
    press("down", cx);
    press("left", cx);
    assert!(!listed(&view, cx).contains(&Listed::Tab(places.muxy)));
    press("right", cx);
    assert!(listed(&view, cx).contains(&Listed::Tab(places.muxy)));
    press("down", cx);
    press("menu", cx);
    assert!(view.read_with(cx, |model, _| model.overlay.is_some()));
    view.update(cx, AppModel::dismiss_overlay);
    press("enter", cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_tab(), Some(first_tab(model, places.muxy)));
    });
    assert!(typed_reaches_the_terminal(&view, cx));
}

#[muxy_ui::test]
fn a_project_stays_listed_while_a_terminal_runs_in_a_hidden_worktree(cx: &mut TestAppContext) {
    let (state, root, [hidden, ..], _directory) = pruning_fixture();
    let (view, cx, _sent) = open_state(without_tabs(state), cx);
    view.update(cx, |model, cx| {
        apply_hidden(model, &[hidden], cx);
        assert_eq!(rows(model, cx), []);
        list_terminals(model, hidden, 5, &[1], cx);
        assert_eq!(rows(model, cx), [Listed::Label(root, 0)]);
    });
    assert!(drawn(format!("hidden-terminals-{root}"), cx));
    click(cx, format!("tab-group-project-{root}").leak());
    assert!(view.read_with(cx, |model, _| matches!(
        model.overlay,
        Some(Overlay::HiddenWorktrees(_))
    )));
}

#[muxy_ui::test]
fn a_worktree_is_listed_while_it_is_created_or_removed(cx: &mut TestAppContext) {
    let (state, root, [removed, ..], _directory) = pruning_fixture();
    let (view, cx, _sent) = open_state(without_tabs(state), cx);
    view.update(cx, |model, cx| {
        assert_eq!(rows(model, cx), []);
        model.create_worktree(
            root,
            intent(WorktreeAction::Create {
                project: ProjectId::new(),
                directory: ServerPath(b"/tmp/feature".to_vec()),
                branch: "feature".into(),
                base: None,
            }),
            muxy_app_core::settings::WorktreeLocation::default(),
            cx,
        );
        remove(model, removed, cx);
        assert_eq!(
            rows(model, cx),
            [
                Listed::Label(removed, 0),
                Listed::Creating("feature".into())
            ]
        );
    });
}

#[muxy_ui::test]
fn a_label_reports_its_tabs_and_hidden_worktrees_only_while_it_is_closed(cx: &mut TestAppContext) {
    let (state, root, [hidden, ..], _directory) = pruning_fixture();
    let mut state = without_tabs(state);
    for (project, session) in [(root, 1), (hidden, 2)] {
        state.open_terminal_tab(project).expect("tab");
        give_session(&mut state, project, session);
    }
    state.select_project(root).expect("project");
    let (view, cx, _sent) = open_state(state, cx);
    let working = format!("tab-progress-group-{root}");
    let waiting = format!("tab-blocked-group-{root}");
    view.update(cx, |model, cx| {
        apply_hidden(model, &[hidden], cx);
        work(model, 1, ProgressState::Error, cx);
    });
    assert!(!drawn(working.clone(), cx));
    view.update(cx, |model, cx| model.set_group_folded(root, true, cx));
    assert!(drawn(working.clone(), cx));
    view.update(cx, |model, cx| wait_for_input(model, &[(2, hidden)], cx));
    assert!(drawn(waiting, cx));
    assert!(!drawn(working, cx));
}

#[muxy_ui::test]
fn opening_a_tab_clears_only_the_filter_that_hides_its_project(cx: &mut TestAppContext) {
    let (mut state, places) = places();
    let work = state.create_workspace("Work").expect("workspace");
    state
        .set_workspace_member(work, places.vito, true)
        .expect("member");
    state.select_workspace(Some(work)).expect("workspace");
    let (view, cx, _sent) = open_state(state, cx);
    view.update(cx, |model, cx| {
        assert_eq!(
            rows(model, cx),
            [Listed::Label(places.vito, 1), Listed::Tab(places.vito)]
        );
        model.appearance.sidebar_hosts = HostFilter::Online;
        model.select_tab(first_tab(model, places.muxy), cx);
        assert!(model.state.active_workspace().is_none());
        assert_eq!(model.appearance.sidebar_hosts, HostFilter::Online);
        assert!(rows(model, cx).contains(&Listed::Tab(places.muxy)));
    });
}

#[muxy_ui::test]
fn the_sidebar_button_reports_other_tabs_while_the_sidebar_is_hidden(cx: &mut TestAppContext) {
    let (state, root, [other, ..], _directory) = pruning_fixture();
    let mut state = without_tabs(state);
    for (project, session) in [(root, 1), (other, 2)] {
        state.open_terminal_tab(project).expect("tab");
        give_session(&mut state, project, session);
    }
    state.select_project(root).expect("project");
    let (view, cx, _sent) = open_state(state, cx);
    let dot = |cx: &mut VisualTestContext| drawn("sidebar-toggle-mark".into(), cx);
    view.update(cx, |model, cx| wait_for_input(model, &[(2, other)], cx));
    assert!(!dot(cx), "the list shows it");
    view.update_in(cx, AppModel::toggle_sidebar);
    assert!(dot(cx));
    view.update(cx, |model, cx| wait_for_input(model, &[(1, root)], cx));
    assert!(!dot(cx), "the tab is on screen");
    view.update(cx, |model, cx| {
        work(model, 2, ProgressState::Running, cx);
    });
    assert!(!dot(cx), "work goes on");
    view.update(cx, |model, cx| work(model, 2, ProgressState::Error, cx));
    assert!(dot(cx));
}

fn choose_tab(number: usize, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(ShortcutId::TABS[number - 1].definition().keys[0]);
    redraw(cx);
}

fn choose_project(number: usize, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(ShortcutId::PROJECTS[number - 1].definition().keys[0]);
    redraw(cx);
}

fn active(view: &Entity<AppModel>, cx: &VisualTestContext) -> Option<TabId> {
    view.read_with(cx, |model, _| model.active_tab())
}

#[muxy_ui::test]
fn numbers_and_steps_go_through_the_visible_tabs_of_all_projects(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    let [muxy, login, vito] = view.read_with(cx, |model, _| {
        [places.muxy, places.login, places.vito].map(|project| first_tab(model, project))
    });
    choose_tab(2, cx);
    assert_eq!(active(&view, cx), Some(login));
    let step = |forward, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| model.cycle_tab(forward, cx));
        redraw(cx);
        active(&view, cx)
    };
    assert_eq!(step(true, cx), Some(vito));
    assert_eq!(step(true, cx), Some(muxy));

    view.update(cx, |model, cx| {
        model.set_group_folded(places.login, true, cx);
    });
    redraw(cx);
    choose_tab(2, cx);
    assert_eq!(active(&view, cx), Some(vito));
    assert_eq!(step(false, cx), Some(muxy));

    view.update(cx, |model, cx| {
        model.set_group_folded(places.muxy, true, cx);
        model.set_group_folded(places.login, false, cx);
    });
    redraw(cx);
    assert_eq!(step(true, cx), Some(login), "on from the folded tab");

    filter(cx);
    write("vito", cx);
    choose_tab(1, cx);
    assert_eq!(active(&view, cx), Some(vito));
}

#[muxy_ui::test]
fn nine_is_the_ninth_tab_also_with_tab_groups(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    let tabs = view.update(cx, |model, cx| {
        for _ in 0..9 {
            model.state.open_terminal_tab(places.vito).expect("tab");
        }
        let tabs = model.navigation_tabs(cx);
        let last = *tabs.last().expect("last");
        let first = first_tab(model, places.vito);
        model.drop_tab(
            last,
            crate::views::tab_strip::TabDrop::Split {
                beside: first,
                edge: Direction::Right,
            },
            None,
            cx,
        );
        assert!(
            model
                .state
                .project(places.vito)
                .is_some_and(|project| project.groups().is_some())
        );
        model.navigation_tabs(cx)
    });
    assert_eq!(tabs.len(), 12);
    redraw(cx);
    choose_tab(9, cx);
    assert_eq!(active(&view, cx), Some(tabs[8]));
    choose_tab(1, cx);
    assert_eq!(active(&view, cx), Some(tabs[0]));
}

#[muxy_ui::test]
fn project_numbers_count_only_projects_in_the_list(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    let current =
        |cx: &VisualTestContext| view.read_with(cx, |model, _| model.state.current_project_id());
    choose_project(1, cx);
    assert_eq!(current(cx), Some(places.muxy));
    choose_project(2, cx);
    assert_eq!(current(cx), Some(places.vito));

    view.update(cx, |model, cx| {
        let tab = first_tab(model, places.muxy);
        model.state.close_tab(places.muxy, tab).expect("close");
        cx.notify();
    });
    redraw(cx);
    choose_project(1, cx);
    assert_eq!(
        current(cx),
        Some(places.login),
        "only its worktree has tabs"
    );

    view.update(cx, |model, cx| {
        let tab = first_tab(model, places.login);
        model.state.close_tab(places.login, tab).expect("close");
        model.select_project(places.muxy, cx);
    });
    redraw(cx);
    choose_project(1, cx);
    assert_eq!(current(cx), Some(places.vito));

    view.update(cx, |model, cx| {
        model.appearance.sidebar_view = SidebarView::Projects;
        cx.notify();
    });
    redraw(cx);
    choose_project(1, cx);
    assert_eq!(
        current(cx),
        Some(places.muxy),
        "the Projects view counts all"
    );
}

#[muxy_ui::test]
fn the_projects_view_counts_the_tabs_of_the_open_project(cx: &mut TestAppContext) {
    let (view, places, cx) = open(
        |appearance| appearance.sidebar_view = SidebarView::Projects,
        cx,
    );
    let tabs = view.update(cx, |model, cx| {
        model.new_tab_in(places.vito, cx);
        model.strip_tabs()
    });
    assert_eq!(tabs.len(), 2);
    redraw(cx);
    choose_tab(1, cx);
    assert_eq!(active(&view, cx), Some(tabs[0]));
    view.update(cx, |model, cx| model.cycle_tab(false, cx));
    assert_eq!(active(&view, cx), Some(tabs[1]));
}

#[muxy_ui::test]
fn the_filter_finds_untitled_terminals_by_the_name_their_rows_show(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    view.read_with(cx, |model, cx| {
        let tab = &model.state.project(places.login).expect("project").tabs[0];
        assert_eq!(model.webview_title(tab, cx), "");
    });
    filter(cx);
    write("terminal login", cx);
    assert_eq!(
        listed(&view, cx),
        [Listed::Label(places.login, 1), Listed::Tab(places.login)]
    );
}

#[muxy_ui::test]
fn next_and_previous_are_offered_only_while_they_lead_somewhere(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    let offered = |cx: &VisualTestContext| {
        view.read_with(cx, |model, cx| {
            (model.can_cycle_tabs(cx), model.can_cycle_projects(cx))
        })
    };
    view.update(cx, |model, cx| {
        let tab = first_tab(model, places.muxy);
        model.select_tab(tab, cx);
    });
    assert_eq!(offered(cx), (true, true));
    view.update(cx, |model, cx| {
        for project in [places.login, places.vito] {
            model.set_group_folded(project, true, cx);
        }
    });
    assert_eq!(offered(cx), (false, true), "folded");
    view.update(cx, |model, cx| {
        model.set_group_folded(places.vito, false, cx);
        model.set_group_folded(places.muxy, true, cx);
    });
    assert_eq!(offered(cx), (true, true), "only another tab is in sight");
    filter(cx);
    write("mux login", cx);
    assert_eq!(offered(cx), (true, false), "filtered");
}

#[muxy_ui::test]
fn next_and_previous_pass_over_places_whose_folder_is_gone(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    view.update(cx, |model, cx| {
        model.select_tab(first_tab(model, places.muxy), cx);
        delete_folder(model, places.login, cx);
        model.cycle_tab(true, cx);
        assert_eq!(model.active_tab(), Some(first_tab(model, places.vito)));
        model.cycle_tab(false, cx);
        assert_eq!(model.active_tab(), Some(first_tab(model, places.muxy)));
    });
}

#[muxy_ui::test]
fn a_project_leads_to_its_first_worktree_that_can_open(cx: &mut TestAppContext) {
    let (mut state, places) = places();
    state.open_terminal_tab(places.docs).expect("tab");
    let tab = state.project(places.muxy).expect("project").tabs[0].id;
    state.close_tab(places.muxy, tab).expect("close");
    state.select_project(places.vito).expect("project");
    let (view, cx, _sent) = open_state(state, cx);
    view.update(cx, |model, cx| {
        let [Listed::Label(first, 1), _, Listed::Label(second, 1), ..] = rows(model, cx)[..] else {
            panic!("two worktrees");
        };
        delete_folder(model, first, cx);
        model.cycle_project(true, cx);
        assert_eq!(model.state.current_project_id(), Some(second));
    });
}

#[muxy_ui::test]
fn the_next_project_opens_a_place_the_filter_shows(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|appearance| appearance.worktree_recent = Vec::new(), cx);
    filter(cx);
    write("login", cx);
    view.update(cx, |model, cx| {
        model.cycle_project(true, cx);
        assert_eq!(model.state.current_project_id(), Some(places.login));
    });
}

#[muxy_ui::test]
fn a_filtered_project_opens_with_a_tab_that_matches(cx: &mut TestAppContext) {
    let (mut state, places) = places();
    let build = state.project(places.muxy).expect("project").tabs[0].id;
    state
        .set_tab_title(build, Some("build".into()))
        .expect("name");
    state.open_terminal_tab(places.muxy).expect("tab");
    state.select_project(places.vito).expect("project");
    let (view, cx, _sent) = open_state(state, cx);
    filter(cx);
    write("build", cx);
    view.update(cx, |model, cx| {
        model.cycle_project(true, cx);
        assert_eq!(model.active_tab(), Some(build));
    });
}

#[muxy_ui::test]
fn a_missing_project_gives_way_to_its_worktree(cx: &mut TestAppContext) {
    let (mut state, places) = places();
    let gone = state
        .project(places.docs)
        .expect("worktree")
        .directory
        .join("gone");
    let mut projects: Vec<_> = state
        .projects()
        .iter()
        .map(muxy_app_core::Project::descriptor)
        .collect();
    for project in &mut projects {
        if project.id == places.muxy {
            project.directory = ServerPath::from(gone.clone());
        }
    }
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
    let (view, cx, _sent) = open_state(state, cx);
    view.update(cx, |model, cx| {
        model.refresh_project_statuses(cx);
        assert_eq!(rows(model, cx)[0], Listed::Label(places.muxy, 1));
        model.cycle_project(true, cx);
        assert_eq!(model.state.current_project_id(), Some(places.login));
    });
}

#[muxy_ui::test]
fn a_folded_label_reports_that_a_hidden_worktree_is_removed(cx: &mut TestAppContext) {
    let (state, root, [hidden, ..], _directory) = pruning_fixture();
    let mut state = without_tabs(state);
    state.open_terminal_tab(root).expect("tab");
    let (view, cx, _sent) = open_state(state, cx);
    view.update(cx, |model, cx| {
        apply_hidden(model, &[hidden], cx);
        model.set_group_folded(root, true, cx);
    });
    let busy = format!("tab-busy-group-{root}");
    assert!(!drawn(busy.clone(), cx));
    view.update(cx, |model, cx| remove(model, hidden, cx));
    assert!(drawn(busy, cx));
}
