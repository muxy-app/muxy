use super::*;
use muxy_app_core::FloatScope;

use crate::model::tab_windows::Surface;

fn project(state: &mut AppState) -> ProjectId {
    state
        .add_project(ServerId::local(), crate::test_support::directory())
        .expect("project")
}

fn first_pane(state: &AppState, tab: TabId) -> PaneId {
    state
        .projects()
        .iter()
        .flat_map(|project| &project.tabs)
        .find(|candidate| candidate.id == tab)
        .map(|tab| tab.panes[0].id)
        .expect("pane")
}

#[gpui::test]
fn back_and_forward_walk_projects_that_have_no_tabs(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let [a, b, c] = [(); 3].map(|()| project(&mut state));
    state.open_terminal_tab(c).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        for project in [a, b, c] {
            model.select_project(project, cx);
        }
        let mut walked = Vec::new();
        for forward in [false, false, true, true] {
            model.navigate(forward, cx);
            walked.push(model.state.current_project().id);
        }
        assert_eq!(walked, [b, a, b, c]);
        assert!(!model.can_navigate(true));
    });
}

type Jump = fn(&mut AppModel, ProjectId, TabId, PaneId, &mut Context<AppModel>);

#[gpui::test]
fn going_to_an_agent_in_another_project_is_one_step(cx: &mut TestAppContext) {
    let jumps: [Jump; 2] = [AppModel::focus_agent, AppModel::jump_to_pane];
    for jump in jumps {
        go_to_agent(jump, cx);
    }
}

fn go_to_agent(jump: Jump, cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let (here, there) = (project(&mut state), project(&mut state));
    let start = state.open_terminal_tab(here).expect("tab");
    let agent = state.open_terminal_tab(there).expect("agent tab");
    let selected = state.open_terminal_tab(there).expect("selected tab");
    let agent_pane = first_pane(&state, agent);
    state.select_tab(there, selected).expect("select");
    state.select_tab(here, start).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        jump(model, there, agent, agent_pane, cx);
        assert_eq!(model.active_tab(), Some(agent));
        model.navigate(false, cx);
        assert_eq!(model.state.current_project().id, here);
        assert_eq!(model.active_tab(), Some(start));
        model.navigate(true, cx);
        assert_eq!(model.active_tab(), Some(agent));
    });
}

#[gpui::test]
fn going_back_reaches_a_floating_tab_and_leaves_it(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let home = state.home().id;
    let main = state.open_terminal_tab(home).expect("tab");
    let floating = state.open_terminal_tab(home).expect("tab");
    let pane = first_pane(&state, floating);
    let other = project(&mut state);
    let elsewhere = state.open_terminal_tab(other).expect("tab");
    state.select_tab(home, main).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    view.update(cx, |model, cx| {
        model.float_pane(pane, FloatScope::AllProjects, cx);
        let float = model.state.pane_window(pane).expect("float");
        assert_eq!(model.key_float(), Some(float));
        model.select_tab(elsewhere, cx);
        assert_eq!(model.key_float(), None);
        model.navigate(false, cx);
        assert_eq!(model.key_float(), Some(float));
        assert_eq!(model.active_tab(), Some(floating));
        model.navigate(false, cx);
        assert_eq!(model.key_float(), None);
        assert_eq!(model.active_tab(), Some(main));
        model.navigate(true, cx);
        assert_eq!(model.active_tab(), Some(floating));
    });
}

#[gpui::test]
fn leaving_a_project_float_for_another_project_is_a_step(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let home = state.home().id;
    let main = state.open_terminal_tab(home).expect("tab");
    let floating = state.open_terminal_tab(home).expect("tab");
    let pane = first_pane(&state, floating);
    let other = project(&mut state);
    state.open_terminal_tab(other).expect("tab");
    state.select_tab(home, main).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    view.update(cx, |model, cx| {
        model.float_pane(pane, FloatScope::Project, cx);
        let float = model.state.pane_window(pane).expect("float");
        model.select_project(other, cx);
        assert_eq!(model.key_float(), None);
        model.navigate(false, cx);
        assert_eq!(model.state.current_project().id, home);
        assert_eq!(model.key_float(), Some(float));
        model.navigate(true, cx);
        assert_eq!(model.state.current_project().id, other);
    });
}

#[gpui::test]
fn typing_in_a_floating_tab_keeps_the_forward_history(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let home = state.home().id;
    let main = state.open_terminal_tab(home).expect("tab");
    let floating = state.open_terminal_tab(home).expect("tab");
    let pane = first_pane(&state, floating);
    let other = project(&mut state);
    let elsewhere = state.open_terminal_tab(other).expect("tab");
    state.select_tab(home, main).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    view.update(cx, |model, cx| {
        model.float_pane(pane, FloatScope::AllProjects, cx);
        let float = model.state.pane_window(pane).expect("float");
        model.select_tab(elsewhere, cx);
        model.navigate(false, cx);
        assert_eq!(model.key_float(), Some(float));
        for _ in 0..3 {
            model.enter_main_unless_overlay(cx);
            model.enter_surface(Surface::Tab(float));
        }
        assert!(model.can_navigate(true));
        model.navigate(true, cx);
        assert_eq!(model.active_tab(), Some(elsewhere));
        model.navigate(false, cx);
        assert_eq!(model.active_tab(), Some(floating));
        model.navigate(false, cx);
        assert_eq!(model.active_tab(), Some(main));
    });
}

#[gpui::test]
fn focusing_a_tab_window_is_a_step(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let home = state.home().id;
    let main = state.open_terminal_tab(home).expect("tab");
    let windowed = state.open_terminal_tab(home).expect("tab");
    let other = project(&mut state);
    let elsewhere = state.open_terminal_tab(other).expect("tab");
    state.select_tab(home, main).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        model.move_tab_to_window(windowed, None, None, cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        model.enter_surface(Surface::Main);
        model.select_tab(main, cx);
        model.tab_window_activated(id, true, cx);
        model.tab_window_activated(id, false, cx);
        model.select_tab(elsewhere, cx);
        model.navigate(false, cx);
        assert_eq!(model.active_tab(), Some(windowed));
    });
}
