use super::worktrees::pruning_fixture;
use super::*;
use muxy_app_core::settings::{AppLayout, Appearance};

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

fn open(
    state: AppState,
    layout: AppLayout,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    open_with_sidebar(state, layout, true, cx)
}

fn open_with_sidebar(
    state: AppState,
    layout: AppLayout,
    expanded: bool,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.layout = layout;
    boot.settings.appearance.sidebar_expanded = expanded;
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    cx.run_until_parked();
    (view, cx)
}

fn row(cx: &mut VisualTestContext, selector: String) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(selector.leak())
}

#[gpui::test]
fn projects_with_and_without_tabs_are_listed_together(cx: &mut TestAppContext) {
    let (state, [with_tab, current, idle], _) = three_projects();
    let home = project_id(&state);
    let (_view, cx) = open(state, AppLayout::TabFocused, cx);
    for id in [home, with_tab, current, idle] {
        assert!(row(cx, format!("tab-project-{id}")).is_some(), "{id}");
    }
}

#[gpui::test]
fn projects_are_not_indented_under_their_servers_heading(cx: &mut TestAppContext) {
    let (state, [with_tab, ..], _) = three_projects();
    let (view, cx) = open(state, AppLayout::TabFocused, cx);
    view.update(cx, |model, cx| {
        model
            .settings
            .servers
            .push(servers::entry(ServerId::new(), "box"));
        cx.notify();
    });
    cx.run_until_parked();
    let title = row(cx, format!("tab-project-title-{with_tab}")).expect("project title");
    let chevron = row(cx, format!("tab-project-toggle-{with_tab}")).expect("chevron");
    let heading = cx
        .debug_bounds("sidebar-server-local")
        .expect("this computer's heading");
    let metrics = view.read_with(cx, |model, _| model.metrics);
    assert_eq!(heading.left() + metrics.spacing4(), title.left());
    assert_eq!(heading.right(), chevron.right());
}

#[gpui::test]
fn project_names_are_as_large_as_their_tab_titles(cx: &mut TestAppContext) {
    let (state, [with_tab, ..], tab) = three_projects();
    let (view, cx) = open(state, AppLayout::TabFocused, cx);
    view.update(cx, |model, cx| {
        model.appearance.tab_focused_expanded.insert(with_tab, true);
        cx.notify();
    });
    cx.run_until_parked();

    let title = row(cx, format!("tab-project-title-{with_tab}")).expect("project title");
    let tab_title = row(cx, format!("sidebar-tab-title-{tab}")).expect("tab title");
    assert_eq!(title.size.height, tab_title.size.height);
}

#[gpui::test]
fn project_rows_line_up_with_the_header_and_focus_from_their_menu(cx: &mut TestAppContext) {
    let (mut state, [with_tab, current, _], tab) = three_projects();
    state.open_terminal_tab(current).expect("tab");
    let (view, cx) = open(state, AppLayout::TabFocused, cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_header_visible = true;
        model.appearance.tab_focused_expanded.insert(with_tab, true);
        cx.notify();
    });
    cx.run_until_parked();

    let header = row(cx, format!("tab-project-{with_tab}")).expect("header");
    let chevron = row(cx, format!("tab-project-toggle-{with_tab}")).expect("chevron");
    let title = row(cx, format!("tab-project-title-{with_tab}")).expect("project title");
    let tab_icon = row(cx, format!("sidebar-tab-icon-{tab}")).expect("tab icon");
    let accessory = row(cx, format!("sidebar-tab-accessory-{tab}")).expect("accessory");
    let filter = cx.debug_bounds("sidebar-project-filter").expect("filter");
    let layout = cx.debug_bounds("layout-menu").expect("layout menu");
    assert_eq!(
        title.left(),
        tab_icon.left(),
        "project names start where tab icons do"
    );
    assert!(title.left() > filter.left() && title.left() < filter.center().x);
    assert_eq!(
        chevron.right(),
        layout.right(),
        "the chevron lines up with the layout button"
    );
    assert_eq!(accessory.right(), layout.right());
    let tab_row = row(cx, format!("sidebar-tab-{tab}")).expect("tab row");
    let metrics = view.read_with(cx, |model, _| model.metrics);
    assert_eq!(
        tab_row.size.height,
        metrics.control_small() + metrics.spacing2() * 2.0,
        "tabs are sized like agents panel rows"
    );
    for id in [with_tab, current] {
        assert!(
            row(cx, format!("project-new-tab-{id}")).is_some(),
            "+ shows on every project"
        );
    }
    assert!(chevron.left() > header.center().x);

    cx.simulate_click(title.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.state.current_project_id().expect("project"),
            current,
            "a project name does not select the project"
        );
        assert!(
            !model.appearance.tab_focused_expanded[&with_tab],
            "a project name toggles its tabs"
        );
    });
    let title = row(cx, format!("tab-project-title-{with_tab}")).expect("project title");
    cx.simulate_click(title.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |model, _| model.appearance.tab_focused_expanded
            [&with_tab])
    );
    cx.simulate_click(chevron.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        !view.read_with(cx, |model, _| model.appearance.tab_focused_expanded
            [&with_tab])
    );
    let collapsed = row(cx, format!("tab-project-toggle-{with_tab}")).expect("chevron");
    cx.simulate_click(collapsed.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |model, _| model.appearance.tab_focused_expanded
            [&with_tab])
    );

    cx.simulate_mouse_down(header.center(), gpui::MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    let focus = cx
        .debug_bounds("menu-label-Focus Project")
        .expect("focus item");
    cx.simulate_click(focus.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.appearance.sidebar_focus);
        assert_eq!(model.state.current_project_id(), Some(with_tab));
        assert!(matches!(model.sidebar_projects().as_slice(), [project] if project.id == with_tab));
    });
    cx.simulate_resize(size(px(1201.0), px(800.0)));
    cx.run_until_parked();
    let header = row(cx, format!("tab-project-{with_tab}")).expect("project header");
    cx.simulate_mouse_down(header.center(), gpui::MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    let show = cx
        .debug_bounds("menu-label-Show All Projects")
        .expect("show all item");
    cx.simulate_click(show.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!view.read_with(cx, |model, _| model.appearance.sidebar_focus));
}

#[gpui::test]
fn a_worktree_with_tabs_is_listed_alongside_its_empty_parent_and_siblings(cx: &mut TestAppContext) {
    let (mut state, root, [first, second, with_tab], _directory) = pruning_fixture();
    for tab in state.project(root).expect("root").tabs.clone() {
        state.close_tab(root, tab.id).expect("close");
    }
    state.open_terminal_tab(with_tab).expect("tab");
    let other = state.projects()[0].id;
    assert_ne!(other, root);
    state.select_project(other).expect("other");
    let (_view, cx) = open(state, AppLayout::TabFocused, cx);
    for id in [root, first, second, with_tab] {
        assert!(row(cx, format!("tab-project-{id}")).is_some(), "{id}");
    }
}

#[gpui::test]
fn project_rows_are_tab_sized_with_one_line_and_worktrees_line_up(cx: &mut TestAppContext) {
    let (state, root, [worktree, ..], _directory) = pruning_fixture();
    let (view, cx) = open(state, AppLayout::ProjectFocused, cx);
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
    assert!(row(cx, format!("project-worktree-label-{root}")).is_none());
}

#[gpui::test]
fn collapsed_project_tiles_fill_their_squares(cx: &mut TestAppContext) {
    let (state, [with_tab, ..], _) = three_projects();
    let (view, cx) = open(state, AppLayout::ProjectFocused, cx);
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

#[gpui::test]
fn the_titlebar_opens_tabs_unless_the_sidebar_shows_them(cx: &mut TestAppContext) {
    for (layout, expanded, titlebar) in [
        (AppLayout::ProjectFocused, true, true),
        (AppLayout::ProjectFocused, false, true),
        (AppLayout::TabFocused, true, false),
        (AppLayout::TabFocused, false, !cfg!(target_os = "macos")),
    ] {
        let (state, [with_tab, _, _], _) = three_projects();
        let (view, cx) = open_with_sidebar(state, layout, expanded, cx);
        view.update(cx, |model, cx| model.select_project(with_tab, cx));
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("new-tab-button").is_some(),
            titlebar,
            "{layout:?}, sidebar expanded: {expanded}"
        );
        if layout == AppLayout::TabFocused && expanded {
            assert!(
                row(cx, format!("project-new-tab-{with_tab}")).is_some(),
                "the sidebar opens tabs instead"
            );
        }
    }
}

#[gpui::test]
fn the_sidebar_header_stays_hidden_until_settings_show_it(cx: &mut TestAppContext) {
    let (state, _, _) = three_projects();
    let (view, cx) = open(state, AppLayout::ProjectFocused, cx);
    assert!(cx.debug_bounds("sidebar-project-filter").is_none());
    assert!(cx.debug_bounds("layout-menu").is_none());

    view.update(cx, |model, cx| {
        model.change_preference(crate::model::preferences::Change::SidebarHeader(true), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-project-filter").is_some());
    assert!(cx.debug_bounds("layout-menu").is_some());
}

#[gpui::test]
fn settings_switch_the_sidebar_layout_and_keep_it(cx: &mut TestAppContext) {
    let (state, [with_tab, _, _], _) = three_projects();
    let (view, cx) = open(state, AppLayout::ProjectFocused, cx);
    view.update(cx, |model, cx| {
        model.change_preference(
            crate::model::preferences::Change::Layout(AppLayout::TabFocused),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(row(cx, format!("tab-project-{with_tab}")).is_some());
    let path = view.read_with(cx, |model, _| {
        assert_eq!(model.appearance.layout, AppLayout::TabFocused);
        model.path.with_file_name("settings.toml")
    });
    assert_eq!(
        Appearance::load(&path).expect("saved appearance").layout,
        AppLayout::TabFocused
    );
}

#[gpui::test]
fn the_server_heading_shows_only_beside_other_servers(cx: &mut TestAppContext) {
    for layout in [AppLayout::ProjectFocused, AppLayout::TabFocused] {
        let (state, [with_tab, ..], _) = three_projects();
        let (view, cx) = open(state, layout, cx);
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("sidebar-server-local").is_none(),
            "{layout:?}"
        );
        assert!(cx.debug_bounds("sidebar-host-filter").is_none());

        let remote = ServerId::new();
        view.update(cx, |model, cx| {
            model.settings.servers.push(servers::entry(remote, "box"));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("sidebar-server-local").is_some(),
            "{layout:?}"
        );
        assert!(cx.debug_bounds("sidebar-host-filter").is_some());

        view.update(cx, |model, cx| model.toggle_host(remote, cx));
        view.read_with(cx, |model, _| {
            let groups = model.sidebar_groups();
            assert!(
                groups.iter().all(|group| !group.heading),
                "{layout:?}: filtered to this computer"
            );
            assert!(
                model
                    .sidebar_projects()
                    .iter()
                    .any(|project| project.id == with_tab),
                "{layout:?}"
            );
        });
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn tab_focused_on_macos_has_no_top_bar_and_keeps_content_clear_of_the_window_controls(
    cx: &mut TestAppContext,
) {
    for (layout, expanded) in [
        (AppLayout::ProjectFocused, true),
        (AppLayout::TabFocused, true),
        (AppLayout::TabFocused, false),
    ] {
        let (state, [with_tab, _, _], _) = three_projects();
        let (view, cx) = open_with_sidebar(state, layout, expanded, cx);
        view.update(cx, |model, cx| model.select_project(with_tab, cx));
        cx.run_until_parked();
        let content = cx.debug_bounds("workspace-content").expect("content");
        let controls = cx
            .debug_bounds("titlebar-navigation")
            .expect("window controls");
        let titlebar = view.read_with(cx, |model, _| model.metrics.title_bar_height());
        if layout == AppLayout::ProjectFocused {
            assert!(content.top() > titlebar, "below the top bar");
        } else if expanded {
            assert_eq!(content.top(), px(0.0), "{layout:?}");
        } else {
            assert!(content.top() >= controls.bottom(), "clear of the controls");
            assert!(content.top() < controls.bottom() + px(2.0));
        }
    }
}
