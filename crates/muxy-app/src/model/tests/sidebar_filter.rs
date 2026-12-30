use std::time::Duration;

use muxy_app_core::settings::SidebarCollapsedStyle;
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::runtime::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::*;
use crate::views::workspace::ToggleSidebar;

pub(super) struct Places {
    pub(super) muxy: ProjectId,
    pub(super) login: ProjectId,
    pub(super) docs: ProjectId,
    pub(super) vito: ProjectId,
    _directory: tempfile::TempDir,
}

pub(super) fn places() -> (AppState, Places) {
    let mut state = state_with_project();
    let muxy = state.current_project_id().expect("project");
    let vito = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    let directory = tempfile::tempdir().expect("worktrees");
    let mut projects: Vec<_> = state
        .projects()
        .iter()
        .map(muxy_app_core::Project::descriptor)
        .collect();
    for project in &mut projects {
        if project.id == muxy {
            project.name = "Muxy".into();
        }
    }
    let login = ProjectId::new();
    let docs = ProjectId::new();
    for (id, name) in [(login, "fix-login"), (docs, "docs")] {
        let path = directory.path().join(name);
        std::fs::create_dir(&path).expect("worktree");
        std::fs::write(path.join(".git"), "gitdir: /tmp/unused").expect("marker");
        let mut worktree = projects
            .iter()
            .find(|project| project.id == muxy)
            .expect("parent")
            .clone();
        worktree.id = id;
        worktree.name = name.into();
        worktree.directory = muxy_protocol::ServerPath::from(path);
        worktree.parent_id = Some(muxy);
        worktree.kind = Some(muxy_app_core::ProjectKind::Worktree);
        projects.push(worktree);
    }
    state
        .apply_catalog(
            ServerId::local(),
            &muxy_protocol::CatalogPage {
                server: muxy_protocol::ServerIdentity::from_u128(1),
                home_directory: local_home_directory(),
                revision: 1,
                projects,
                next: None,
            },
        )
        .expect("catalog");
    state.rename_project(vito, "Vito").expect("name");
    for project in [muxy, login, vito] {
        state.open_terminal_tab(project).expect("tab");
    }
    state.select_project(vito).expect("current");
    let places = Places {
        muxy,
        login,
        docs,
        vito,
        _directory: directory,
    };
    (state, places)
}

pub(super) fn open(
    change: impl FnOnce(&mut muxy_app_core::settings::Appearance),
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, Places, &mut VisualTestContext) {
    let (state, places) = places();
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_expanded = true;
    change(&mut boot.settings.appearance);
    let (view, cx) = launch(boot, cx);
    cx.update(|window, _| window.activate_window());
    redraw(cx);
    (view, places, cx)
}

pub(super) fn delete_folder(model: &mut AppModel, project: ProjectId, cx: &mut Context<AppModel>) {
    let worktree = model.state.project(project).expect("project");
    assert!(worktree.parent_id.is_some(), "only worktrees are temporary");
    std::fs::remove_dir_all(&worktree.directory).expect("delete the folder");
    model.refresh_project_statuses(cx);
}

pub(super) fn filter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(ShortcutId::FilterSidebar.definition().keys[0]);
    redraw(cx);
}

pub(super) fn write(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    redraw(cx);
}

pub(super) fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    redraw(cx);
}

fn shown(cx: &mut VisualTestContext, id: ProjectId) -> bool {
    ["project-tile", "worktree"]
        .iter()
        .any(|kind| cx.debug_bounds(format!("{kind}-{id}").leak()).is_some())
}

fn field(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("sidebar-filter-field").is_some()
}

fn current(view: &Entity<AppModel>, cx: &VisualTestContext) -> Option<ProjectId> {
    view.read_with(cx, |model, _| model.state.current_project_id())
}

fn settled(cx: &mut VisualTestContext) {
    for _ in 0..30 {
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
    redraw(cx);
}

fn elsewhere(cx: &mut VisualTestContext) {
    cx.simulate_click(point(px(700.0), px(400.0)), Modifiers::none());
    settled(cx);
}

pub(super) fn typed_reaches_the_terminal(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
) -> bool {
    cx.update(|window, cx| {
        let model = view.read(cx);
        let pane = model.active_pane().expect("active pane");
        model
            .terminal(&pane)
            .expect("terminal")
            .view
            .read(cx)
            .focus
            .is_focused(window)
    })
}

#[muxy_ui::test]
fn a_menu_too_tall_for_the_room_above_its_button_clears_it_and_the_title_bar(
    cx: &mut TestAppContext,
) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(640.0), px(400.0)));

    click(cx, "sidebar-host-filter");
    redraw(cx);

    let menu = cx.debug_bounds("context-menu").expect("view menu");
    let button = cx.debug_bounds("sidebar-host-filter").expect("button");
    let title_bar = view.read_with(cx, |model, _| model.metrics.title_bar_height());
    assert!(!menu.intersects(&button), "{menu:?} covers {button:?}");
    assert!(
        menu.top() >= title_bar,
        "{menu:?} is under the window buttons"
    );
}

#[muxy_ui::test]
fn the_filter_finds_projects_and_folded_worktrees_without_unfolding_them(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    assert!(!shown(cx, places.login));

    filter(cx);
    write("login mux", cx);
    assert!(shown(cx, places.muxy));
    assert!(shown(cx, places.login));
    assert!(!shown(cx, places.vito));
    assert!(cx.debug_bounds("add-project").is_none());

    press("escape", cx);
    settled(cx);
    assert!(!field(cx));
    assert!(shown(cx, places.vito));
    assert!(!shown(cx, places.login));
    assert!(typed_reaches_the_terminal(&view, cx));

    filter(cx);
    write("nowhere", cx);
    assert!(cx.debug_bounds("sidebar-no-match").is_some());
    assert!(!shown(cx, places.muxy));
}

#[muxy_ui::test]
fn enter_opens_the_first_match_and_keeps_the_filter(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    filter(cx);
    write("fix", cx);
    press("enter", cx);
    assert_eq!(current(&view, cx), Some(places.login));
    assert!(typed_reaches_the_terminal(&view, cx));
    assert!(field(cx));
    assert!(!shown(cx, places.vito));
}

#[muxy_ui::test]
fn enter_passes_over_a_match_whose_folder_is_gone(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    view.update(cx, |model, cx| delete_folder(model, places.login, cx));
    filter(cx);
    write("o", cx);
    view.update(cx, |model, cx| {
        model.expanded_worktrees.insert(places.muxy);
        cx.notify();
    });
    press("enter", cx);
    assert_eq!(current(&view, cx), Some(places.docs));
}

#[muxy_ui::test]
fn a_group_the_filter_holds_open_keeps_its_own_state(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    filter(cx);
    write("login", cx);
    click(
        cx,
        format!("project-worktrees-toggle-{}", places.muxy).leak(),
    );
    press("escape", cx);
    settled(cx);
    assert!(!view.read_with(cx, |model, _| {
        model.expanded_worktrees.contains(&places.muxy)
    }));
    assert!(!shown(cx, places.login));
}

#[muxy_ui::test]
fn the_arrows_walk_from_the_field_into_the_list_and_back(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    filter(cx);
    write("fix", cx);
    press("up", cx);
    press("enter", cx);
    assert_eq!(current(&view, cx), Some(places.login));

    view.update(cx, |model, cx| model.select_project(places.muxy, cx));
    filter(cx);
    write("fix", cx);
    press("down", cx);
    press("down", cx);
    press("enter", cx);
    assert_eq!(current(&view, cx), Some(places.login));

    filter(cx);
    for _ in 0..3 {
        press("down", cx);
    }
    write("nowhere", cx);
    assert!(
        cx.debug_bounds("sidebar-no-match").is_some(),
        "past the last row the field takes the keys again"
    );
}

#[muxy_ui::test]
fn a_click_elsewhere_closes_only_an_empty_field(cx: &mut TestAppContext) {
    let (_view, places, cx) = open(|_| (), cx);
    filter(cx);
    write("muxy", cx);
    elsewhere(cx);
    assert!(field(cx));
    assert!(!shown(cx, places.vito));

    click(cx, "sidebar-filter-clear");
    assert!(field(cx));
    assert!(shown(cx, places.vito));
    write("vito", cx);
    assert!(
        !shown(cx, places.muxy),
        "clearing leaves the caret in the field"
    );

    click(cx, "sidebar-filter-clear");
    elsewhere(cx);
    assert!(!field(cx));
}

#[muxy_ui::test]
fn opening_a_tab_the_filter_hides_clears_it(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    filter(cx);
    write("muxy", cx);
    view.update(cx, |model, cx| model.select_project(places.login, cx));
    settled(cx);
    assert!(field(cx));
    view.update(cx, |model, cx| model.select_project(places.vito, cx));
    settled(cx);
    assert!(!field(cx));
    assert!(shown(cx, places.muxy));
}

#[muxy_ui::test]
fn the_command_widens_the_sidebar_only_while_the_field_is_open(cx: &mut TestAppContext) {
    for style in [SidebarCollapsedStyle::Icons, SidebarCollapsedStyle::Hidden] {
        let (view, places, cx) = open(
            |appearance| {
                appearance.sidebar_expanded = false;
                appearance.sidebar_collapsed_style = style;
            },
            cx,
        );
        let width = |cx: &VisualTestContext| view.read_with(cx, |model, _| model.sidebar_width());
        let before = width(cx);
        filter(cx);
        write("login", cx);
        assert!(width(cx) > before);
        assert!(shown(cx, places.login));
        assert!(!view.read_with(cx, |model, _| model.appearance.sidebar_expanded));
        press("escape", cx);
        assert!((width(cx) - before).abs() < f32::EPSILON);

        filter(cx);
        cx.dispatch_action(ToggleSidebar);
        assert!((width(cx) - before).abs() < f32::EPSILON);
        assert!(!view.read_with(cx, |model, _| model.appearance.sidebar_expanded));
    }
}

#[muxy_ui::test]
fn an_auto_hiding_sidebar_stays_out_while_the_field_is_open(cx: &mut TestAppContext) {
    let (view, _places, cx) = open(|appearance| appearance.sidebar_auto_hide = true, cx);
    let peeking = |cx: &VisualTestContext| view.read_with(cx, |model, _| model.sidebar_peeking());
    assert!(!peeking(cx));
    filter(cx);
    write("muxy", cx);
    elsewhere(cx);
    assert!(peeking(cx));
    assert!(field(cx));

    filter(cx);
    press("escape", cx);
    settled(cx);
    assert!(!peeking(cx));
}

#[muxy_ui::test]
fn a_hidden_footer_shows_the_field_until_it_closes(cx: &mut TestAppContext) {
    let (_view, places, cx) = open(|appearance| appearance.sidebar_footer_visible = false, cx);
    assert!(cx.debug_bounds("sidebar-filter").is_none());
    filter(cx);
    write("vito", cx);
    assert!(field(cx));
    assert!(!shown(cx, places.muxy));
    press("escape", cx);
    assert!(!field(cx));
    assert!(shown(cx, places.muxy));
}

#[muxy_ui::test]
fn toggling_the_sidebar_hides_an_auto_hiding_one_with_its_field(cx: &mut TestAppContext) {
    let (view, _places, cx) = open(|appearance| appearance.sidebar_auto_hide = true, cx);
    filter(cx);
    assert!(view.read_with(cx, |model, _| model.sidebar_peek_open()));
    cx.dispatch_action(ToggleSidebar);
    settled(cx);
    assert!(!field(cx));
    assert!(!view.read_with(cx, |model, _| model.sidebar_peek_open()));
    assert!(typed_reaches_the_terminal(&view, cx));
}
