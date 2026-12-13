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
fn projects_line_up_with_their_servers_icon(cx: &mut TestAppContext) {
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
    let heading = cx
        .debug_bounds("sidebar-server-local")
        .expect("this computer's heading");
    let metrics = view.read_with(cx, |model, _| model.metrics);
    assert_eq!(heading.left() + metrics.spacing4(), title.left());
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
        let (mut state, [with_tab, _, _], _) = three_projects();
        state.select_project(with_tab).expect("current");
        let (_view, cx) = open_with_sidebar(state, layout, expanded, cx);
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
fn tab_focused_on_macos_has_no_top_bar_and_keeps_the_pane_titles_clear_of_the_window_controls(
    cx: &mut TestAppContext,
) {
    for (layout, expanded, settings, bare) in [
        (AppLayout::ProjectFocused, true, false, false),
        (AppLayout::TabFocused, true, false, true),
        (AppLayout::TabFocused, false, false, true),
        (AppLayout::TabFocused, true, true, true),
    ] {
        let (state, [with_tab, _, _], _) = three_projects();
        let (view, cx) = open_with_sidebar(state, layout, expanded, cx);
        let pane = view.update(cx, |model, cx| {
            model.select_project(with_tab, cx);
            model.active_pane().expect("pane")
        });
        if settings {
            cx.update(|window, cx| view.update(cx, |model, cx| model.open_settings(window, cx)));
        }
        cx.run_until_parked();
        let case = format!("{layout:?}, sidebar expanded: {expanded}, settings: {settings}");
        let content = cx.debug_bounds("workspace-content").expect("content");
        assert_eq!(content.top() == px(0.0), bare, "{case}");
        if bare && !expanded {
            let controls = cx
                .debug_bounds("titlebar-navigation")
                .expect("window controls");
            let handle = cx
                .debug_bounds(format!("pane-handle-{pane}").leak())
                .expect("pane handle");
            assert!(handle.left() >= controls.right(), "{case}");
        }
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn with_the_sidebar_collapsed_no_pane_title_or_tab_group_sits_under_the_window_controls(
    cx: &mut TestAppContext,
) {
    for grouped in [false, true] {
        let (mut state, [with_tab, _, _], first) = three_projects();
        state.select_project(with_tab).expect("current");
        let narrow = if grouped {
            let second = state.open_terminal_tab(with_tab).expect("second tab");
            state
                .split_tab(second, first, Direction::Right)
                .expect("tab groups");
            None
        } else {
            let pane = state.window().active_pane.expect("pane");
            let narrow = state.split_pane(pane, Direction::Right).expect("split");
            state.set_ratio(first, &[], 0.15).expect("ratio");
            Some(narrow)
        };
        let (_view, cx) = open_with_sidebar(state, AppLayout::TabFocused, false, cx);
        cx.run_until_parked();
        let controls = cx
            .debug_bounds("titlebar-navigation")
            .expect("window controls");
        let content = cx.debug_bounds("workspace-content").expect("content");
        if let Some(narrow) = narrow {
            let handle = cx
                .debug_bounds(format!("pane-handle-{narrow}").leak())
                .expect("narrow pane handle");
            assert!(handle.left() >= controls.right(), "narrow pane");
        } else {
            assert!(content.top() >= controls.bottom(), "tab groups");
        }
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn without_a_top_bar_the_top_pane_header_moves_the_window_and_its_handle_the_pane(
    cx: &mut TestAppContext,
) {
    for (layout, expanded, target, moves) in [
        (AppLayout::ProjectFocused, true, "header", 0),
        (AppLayout::TabFocused, true, "header", 1),
        (AppLayout::TabFocused, false, "header", 1),
        (AppLayout::TabFocused, true, "handle", 0),
        (AppLayout::TabFocused, true, "settings", 1),
    ] {
        let (state, [with_tab, _, _], _) = three_projects();
        let (view, cx) = open_with_sidebar(state, layout, expanded, cx);
        view.update(cx, |model, cx| model.select_project(with_tab, cx));
        if target == "settings" {
            cx.update(|window, cx| view.update(cx, |model, cx| model.open_settings(window, cx)));
        }
        cx.run_until_parked();
        let pane = view.read_with(cx, |model, _| model.active_pane().expect("pane"));
        let selector = if target == "handle" {
            format!("pane-handle-{pane}")
        } else {
            format!("pane-header-{pane}")
        };
        let bounds = cx.debug_bounds(selector.leak()).expect(target);
        let position = if target == "handle" {
            bounds.center()
        } else {
            gpui::point(bounds.right() - px(4.0), bounds.center().y)
        };
        cx.simulate_event(gpui::MouseDownEvent {
            position,
            button: gpui::MouseButton::Left,
            click_count: 1,
            ..Default::default()
        });
        let dragging = view.read_with(cx, |model, _| model.layout_drag_pending());
        cx.simulate_event(gpui::MouseUpEvent {
            position,
            button: gpui::MouseButton::Left,
            click_count: 1,
            ..Default::default()
        });
        cx.run_until_parked();
        let context = format!("{layout:?}, sidebar expanded: {expanded}, {target}");
        assert_eq!(
            view.read_with(cx, |model, _| model.window_moves_begun),
            moves,
            "{context}"
        );
        assert_eq!(dragging, moves == 0, "{context}");
    }
}
