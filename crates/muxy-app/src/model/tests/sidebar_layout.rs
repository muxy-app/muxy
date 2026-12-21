use super::worktrees::pruning_fixture;
use super::*;
use muxy_ui::runtime;

fn three_projects() -> (AppState, [ProjectId; 3], TabId) {
    let mut state = state_with_project();
    let ids = [(); 3].map(|()| {
        state
            .add_project(ServerId::local(), crate::test_support::project_directory())
            .expect("project")
    });
    let tab = state.open_terminal_tab(ids[0]).expect("tab");
    state.select_project(ids[1]).expect("current");
    (state, ids, tab)
}

fn open(state: AppState, cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_expanded = true;
    launch(boot, cx)
}

fn row(cx: &mut VisualTestContext, selector: String) -> Option<runtime::Bounds<runtime::Pixels>> {
    cx.debug_bounds(selector.leak())
}

#[muxy_ui::test]
fn collapsed_project_tiles_fill_their_squares(cx: &mut TestAppContext) {
    let (state, [with_tab, ..], _) = three_projects();
    let (view, cx) = open(state, cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = false;
        model.appearance.sidebar_collapsed_style =
            muxy_app_core::settings::SidebarCollapsedStyle::Icons;
        cx.notify();
    });
    cx.run_until_parked();
    let metrics = view.read_with(cx, |model, _| model.metrics);
    let sidebar = cx.debug_bounds("workspace-sidebar").expect("sidebar");
    assert_eq!(sidebar.size.width, metrics.sidebar_collapsed_width());
    let square = metrics.scaled(34.0);
    let remote = (!cfg!(windows)).then_some("remote-servers-section");
    for selector in ["project-row-0", "sidebar-extensions", "settings-button"]
        .into_iter()
        .chain(remote)
    {
        let bounds = cx.debug_bounds(selector).expect(selector);
        assert_eq!(bounds.size, size(square, square), "{selector}");
    }
    let tile = cx
        .debug_bounds(format!("project-tile-{with_tab}").leak())
        .expect("tile");
    assert_eq!(tile.size, size(metrics.icon_xxl(), metrics.icon_xxl()));
}

#[muxy_ui::test]
fn project_and_worktree_rows_share_one_height(cx: &mut TestAppContext) {
    let (state, root, [worktree, ..], _directory) = pruning_fixture();
    let (view, cx) = open(state, cx);
    view.update(cx, |model, cx| {
        model.expanded_worktrees.insert(root);
        cx.notify();
    });
    cx.run_until_parked();
    let metrics = view.read_with(cx, |model, _| model.metrics);
    let row_height = metrics.control_small() + metrics.spacing2() * 2.0;
    let index = view.read_with(cx, |model, _| {
        model
            .sidebar_projects()
            .iter()
            .position(|project| project.id == root)
            .expect("listed")
    });
    let project = row(cx, format!("project-row-{index}")).expect("project row");
    let worktree = row(cx, format!("worktree-{worktree}")).expect("worktree row");
    assert_eq!(project.size.height, row_height);
    assert_eq!(worktree.size.height, row_height);
}

#[muxy_ui::test]
fn expanding_worktrees_leaves_the_current_project_alone(cx: &mut TestAppContext) {
    let (mut state, root, [worktree, ..], _directory) = pruning_fixture();
    let other = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    state.select_project(other).expect("current");
    let (view, cx) = open(state, cx);
    let toggle: &'static str = format!("project-worktrees-toggle-{root}").leak();
    let worktree: &'static str = format!("worktree-{worktree}").leak();
    let current = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| model.state.current_project_id())
    };

    click(cx, toggle);
    assert!(cx.debug_bounds(worktree).is_some());
    assert_eq!(current(cx), Some(other));
    click(cx, toggle);
    assert!(cx.debug_bounds(worktree).is_none());
    assert_eq!(current(cx), Some(other));
}

#[muxy_ui::test]
fn a_row_shows_its_menu_as_open_until_the_menu_closes(cx: &mut TestAppContext) {
    let (state, [first, ..], _) = three_projects();
    let (view, cx) = open(state, cx);
    let source = muxy_ui::runtime::SharedString::from(format!("project-{first}"));
    let shown =
        |cx: &mut VisualTestContext| view.read_with(cx, |model, _| model.menu_opened_from(&source));
    let row = row(cx, format!("project-tile-{first}"))
        .expect("row")
        .center();
    cx.simulate_mouse_down(row, runtime::MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(row, runtime::MouseButton::Right, Modifiers::none());
    assert!(shown(cx));
    view.update(cx, AppModel::dismiss_overlay);
    assert!(!shown(cx));

    click(cx, "sidebar-host-filter");
    view.read_with(cx, |model, _| assert!(model.overlay.is_some()));
    assert!(!shown(cx));
}

#[muxy_ui::test]
fn dragging_a_project_reorders_it_without_selecting_it(cx: &mut TestAppContext) {
    let (state, [first, second, third], _) = three_projects();
    let current = state.current_project_id();
    let (view, cx) = open(state, cx);
    let order = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            let ids = model.navigation_projects();
            ids.into_iter()
                .filter(|id| [first, second, third].contains(id))
                .collect::<Vec<_>>()
        })
    };
    let drag = |cx: &mut VisualTestContext, from: ProjectId, to: ProjectId| {
        let left = runtime::MouseButton::Left;
        let [from, to] =
            [from, to].map(|id| row(cx, format!("project-tile-{id}")).expect("row").center());
        cx.simulate_mouse_down(from, left, Modifiers::none());
        for at in [from + runtime::point(px(0.0), px(6.0)), to, to] {
            cx.simulate_mouse_move(at, left, Modifiers::none());
        }
        cx.simulate_mouse_up(to, left, Modifiers::none());
        cx.run_until_parked();
    };

    assert_eq!(order(cx), [first, second, third]);
    drag(cx, first, third);
    assert_eq!(order(cx), [second, third, first]);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = false;
        cx.notify();
    });
    redraw(cx);
    drag(cx, first, second);
    assert_eq!(order(cx), [first, second, third]);
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), current);
    });
}

#[muxy_ui::test]
fn the_sidebar_header_stays_hidden_until_settings_show_it(cx: &mut TestAppContext) {
    let (state, _, _) = three_projects();
    let (view, cx) = open(state, cx);
    assert!(cx.debug_bounds("sidebar-project-filter").is_none());
    assert!(cx.debug_bounds("agents-panel-toggle").is_none());

    view.update(cx, |model, cx| {
        model.change_preference(crate::model::preferences::Change::SidebarHeader(true), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-project-filter").is_some());
    assert!(cx.debug_bounds("agents-panel-toggle").is_some());
}

#[muxy_ui::test]
fn the_footer_filter_switches_workspace_on_a_single_server(cx: &mut TestAppContext) {
    let (mut state, [member, ..], _) = three_projects();
    let work = state.create_workspace("Work").expect("workspace");
    state
        .set_workspace_member(work, member, true)
        .expect("member");
    let (view, cx) = open(state, cx);
    cx.run_until_parked();

    click(cx, "sidebar-host-filter");
    let choice = menu_item(
        &view,
        cx,
        |command| matches!(command, crate::views::menu::Command::SelectWorkspace(Some(id)) if id == work),
    );
    click(cx, choice);
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.state.active_workspace().map(|workspace| workspace.id),
            Some(work)
        );
        assert_eq!(
            model
                .sidebar_projects()
                .iter()
                .map(|project| project.id)
                .collect::<Vec<_>>(),
            [member]
        );
    });
}

#[muxy_ui::test]
fn the_server_heading_shows_only_beside_other_servers(cx: &mut TestAppContext) {
    let (state, [with_tab, ..], _) = three_projects();
    let (view, cx) = open(state, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-server-local").is_none());
    assert!(cx.debug_bounds("sidebar-host-filter").is_some());

    let remote = ServerId::new();
    view.update(cx, |model, cx| {
        model.settings.servers.push(servers::entry(remote, "box"));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-server-local").is_some());
    assert!(cx.debug_bounds("sidebar-host-filter").is_some());

    view.update(cx, |model, cx| model.toggle_host(remote, cx));
    view.read_with(cx, |model, _| {
        let groups = model.sidebar_groups();
        assert!(
            groups.iter().all(|group| !group.heading),
            "filtered to this computer"
        );
        assert!(
            model
                .sidebar_projects()
                .iter()
                .any(|project| project.id == with_tab),
        );
    });
}

#[muxy_ui::test]
fn shell_drag_fresh_press_elsewhere_disarms_a_stale_sidebar_resize(cx: &mut TestAppContext) {
    use runtime::{MouseButton, point};
    let (view, cx) = open(state_with_project(), cx);
    let width = view.read_with(cx, |model, _| px(model.sidebar_width()));
    let grip = point(width - px(1.), px(80.));
    cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |model, _| model.sidebar_resize.is_some()));
    let elsewhere = point(width + px(100.), grip.y);
    cx.simulate_mouse_down(elsewhere, MouseButton::Left, Modifiers::none());
    assert!(view.read_with(cx, |model, _| model.sidebar_resize.is_none()));
    cx.simulate_mouse_move(elsewhere, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(elsewhere, MouseButton::Left, Modifiers::none());
    assert_eq!(
        view.read_with(cx, |model, _| px(model.sidebar_width())),
        width
    );
}
