use muxy_app_core::settings::{Appearance, HostFilter, SidebarView};
use muxy_protocol::{
    AgentActivity, AgentProvider, AgentState, GitAction, OperationId, ProgressState, ServerPath,
    SessionProgress, TerminalProgress, WorktreeAction, WorktreeIntent,
};
use muxy_ui::runtime::{TestAppContext, VisualTestContext};

use super::hidden_worktrees::{apply_hidden, list_terminals};
use super::sidebar_filter::{Places, filter, places, press, typed_reaches_the_terminal, write};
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
        let intent = |action| WorktreeIntent {
            options: None,
            operation: OperationId::new(),
            action,
        };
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
        model.git_request(
            removed,
            GitAction::Worktree(intent(WorktreeAction::Remove {
                expected: muxy_protocol::WorktreeRemoval {
                    directory: ServerPath(b"/tmp/old".to_vec()),
                    device: 1,
                    inode: 1,
                    dirty: false,
                    status: Vec::new(),
                    head: None,
                    branch: None,
                },
            })),
            cx,
        );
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
fn an_empty_list_offers_to_add_a_project(cx: &mut TestAppContext) {
    let (view, cx, _sent) = open_state(without_tabs(state_with_project()), cx);
    click(cx, "tab-list-add-project");
    assert!(view.read_with(cx, |model, _| model.overlay.is_some()));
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
    let dot = |cx: &mut VisualTestContext| drawn("sidebar-toggle-dot".into(), cx);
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
