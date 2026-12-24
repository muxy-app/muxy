use muxy_app_core::Direction;
use muxy_protocol::{ActivitySnapshot, AgentActivity, AgentProvider, AgentState};
use muxy_ui::tabs::{Behind, PaneIcon};

use muxy_app_core::settings::{AgentsPanelDock, Appearance, SidebarView};
use muxy_ui::runtime::{TestAppContext, VisualTestContext};

use super::*;
use crate::model::preferences::Change;
use crate::views::tab_icon::{Place, behind, front};

fn agent(session: SessionId, project: ProjectId, state: AgentState) -> AgentActivity {
    AgentActivity {
        session,
        project,
        provider: AgentProvider::Claude,
        state,
        title: None,
    }
}

#[muxy_ui::test]
fn the_active_pane_is_in_front_and_three_panes_show_a_number(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = state.current_project_id().expect("project");
    state.open_terminal_tab(project).expect("tab");
    let first = first_project(&state).tabs[0].panes[0].id;
    let shell = state.split_pane(first, Direction::Right).expect("split");
    let session = SessionId::new(1).expect("session");
    state
        .set_pane_session(first, Some(session))
        .expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.receive_activity(
            ServerId::local(),
            Ok(ActivitySnapshot {
                agents: vec![agent(session, project, AgentState::Idle)],
                ..Default::default()
            }),
            cx,
        );
        let color = model.theme.fg;
        let layers = |model: &AppModel, cx: &runtime::App| {
            let tab = &first_project(&model.state).tabs[0];
            let (front, _) = front(tab, Place::Sidebar, color, model, cx);
            (front, behind(tab, Place::Sidebar, color, model, cx))
        };
        assert!(matches!(
            layers(model, cx),
            (PaneIcon::Tinted(..), Some(Behind::Pane(PaneIcon::Logo(_))))
        ));
        model.focus_pane(first, cx);
        assert!(matches!(
            layers(model, cx),
            (PaneIcon::Logo(_), Some(Behind::Pane(PaneIcon::Tinted(..))))
        ));
        model.focus_pane(shell, cx);
        model.split_pane(Direction::Down, cx);
        assert!(matches!(
            layers(model, cx),
            (PaneIcon::Tinted(..), Some(Behind::Count(3, _)))
        ));
    });
}

fn open_view(
    change: impl FnOnce(&mut Appearance),
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    let mut state = state_with_project();
    let project = state.current_project_id().expect("project");
    state.open_terminal_tab(project).expect("tab");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    change(&mut boot.settings.appearance);
    launch(boot, cx)
}

fn show(view: &Entity<AppModel>, shown: SidebarView, cx: &mut VisualTestContext) {
    view.update_in(cx, |model, window, cx| {
        model.show_sidebar_view(shown, window, cx);
    });
}

#[muxy_ui::test]
fn choosing_tabs_from_the_icon_bar_opens_the_sidebar(cx: &mut TestAppContext) {
    let (view, cx) = open_view(
        |appearance| {
            appearance.sidebar_view = SidebarView::Projects;
            appearance.sidebar_expanded = false;
        },
        cx,
    );
    let icons = view.read_with(cx, |model, _| model.sidebar_width());
    assert!(icons > 0.0);
    view.update(cx, |model, cx| {
        model.change_preference(Change::SidebarView(SidebarView::Tabs), cx);
    });
    view.read_with(cx, |model, _| {
        assert!(model.tab_view());
        assert!(model.sidebar_width() > icons);
    });
}

#[muxy_ui::test]
fn the_tabs_leave_the_top_row_while_the_sidebar_lists_them(cx: &mut TestAppContext) {
    let (view, cx) = open_view(|appearance| appearance.sidebar_expanded = true, cx);
    redraw(cx);
    assert!(cx.debug_bounds("tab-strip").is_none());
    show(&view, SidebarView::Projects, cx);
    redraw(cx);
    assert!(cx.debug_bounds("tab-strip").is_some());
}

#[muxy_ui::test]
fn the_tab_view_has_no_icon_bar(cx: &mut TestAppContext) {
    let (view, cx) = open_view(|appearance| appearance.sidebar_expanded = true, cx);
    let wide = view.read_with(cx, |model, _| model.sidebar_natural_width());
    view.update_in(cx, AppModel::toggle_sidebar);
    view.read_with(cx, |model, _| {
        assert!(model.sidebar_natural_width() <= 0.0);
        assert_eq!(model.settings.appearance.sidebar_view, SidebarView::Tabs);
    });
    view.update(cx, |model, cx| {
        model.change_preference(Change::SidebarAutoHide(true), cx);
    });
    view.read_with(cx, |model, _| {
        assert!((model.sidebar_natural_width() - wide).abs() < f32::EPSILON);
        assert!(model.sidebar_width() <= 0.0);
    });
}

#[muxy_ui::test]
fn each_view_remembers_its_own_agents_panel(cx: &mut TestAppContext) {
    let (view, cx) = open_view(
        |appearance| {
            appearance.sidebar_expanded = true;
            appearance.agents_panel_dock = AgentsPanelDock::Right;
        },
        cx,
    );
    let shown = |cx: &VisualTestContext| view.read_with(cx, |model, _| model.agents_panel_shown());
    assert!(!shown(cx));
    show(&view, SidebarView::Projects, cx);
    assert!(shown(cx));
    view.update(cx, |model, cx| {
        model.change_preference(Change::AgentsPanel(false), cx);
    });
    assert!(!shown(cx));
    show(&view, SidebarView::Tabs, cx);
    view.update_in(cx, AppModel::toggle_agents_panel);
    assert!(shown(cx));
    show(&view, SidebarView::Projects, cx);
    assert!(!shown(cx));
    view.read_with(cx, |model, _| {
        assert!(model.settings.appearance.agents_panel_in_tab_view);
        assert!(!model.settings.appearance.agents_panel_visible);
    });
}

#[muxy_ui::test]
fn the_agents_panel_returns_when_the_sidebars_extension_is_gone(cx: &mut TestAppContext) {
    let (view, cx) = open_view(
        |appearance| {
            appearance.extension_sidebar = "removed".into();
            appearance.agents_panel_dock = AgentsPanelDock::Right;
            appearance.agents_panel_visible = false;
            appearance.agents_panel_in_tab_view = true;
        },
        cx,
    );
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.extensions_loaded());
        assert!(model.agents_panel_shown());
    });
}

#[muxy_ui::test]
fn an_extension_sidebar_brings_back_the_projects_layout(cx: &mut TestAppContext) {
    let (mut boot, _root) = sidebar_peek::with_extension_sidebar();
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, _| {
        assert!(model.extension_sidebar_active());
        assert!(!model.tab_view());
    });
    redraw(cx);
    assert!(cx.debug_bounds("tab-strip").is_some());
    view.update(cx, |model, cx| {
        model.appearance.extension_sidebar.clear();
        assert!(model.tab_view());
        cx.notify();
    });
    redraw(cx);
    assert!(cx.debug_bounds("tab-strip").is_none());
}

#[muxy_ui::test]
fn choosing_projects_keeps_the_icon_bar(cx: &mut TestAppContext) {
    let (view, cx) = open_view(
        |appearance| {
            appearance.sidebar_view = SidebarView::Projects;
            appearance.sidebar_expanded = false;
        },
        cx,
    );
    show(&view, SidebarView::Projects, cx);
    assert!(!view.read_with(cx, |model, _| model.appearance.sidebar_expanded));
}

#[muxy_ui::test]
fn a_website_icon_that_arrives_late_redraws_the_list(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(muxy_ui::testing::native::NativeFixtures));
    let (view, cx) = open_view(|appearance| appearance.sidebar_expanded = true, cx);
    view.update(cx, AppModel::new_browser_tab);
    redraw(cx);
    let drawn = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        view.read_with(cx, |model, cx| model.sidebar_view.read(cx).render_count)
    };
    let before = drawn(cx);
    assert_eq!(drawn(cx), before);
    view.update(cx, |model, cx| {
        let pane = model.active_pane().expect("browser");
        model.show_favicon(&[pane], None, cx);
    });
    assert!(drawn(cx) > before);
}
