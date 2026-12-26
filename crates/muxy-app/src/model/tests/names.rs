use super::active::hovering_shows;
use super::*;
use muxy_app_core::Direction;
use muxy_app_core::settings::SidebarView;
use muxy_protocol::MetadataEvent;
use muxy_ui::runtime;

const LONG: &str = "migrate-database-statements-to-the-new-schema-before-the-release";

fn titled_tabs(titles: &[&str]) -> (AppState, ProjectId, Vec<TabId>) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tabs: Vec<_> = titles
        .iter()
        .map(|title| {
            let tab = state.open_terminal_tab(home).expect("tab");
            state
                .set_tab_title(tab, Some((*title).into()))
                .expect("title");
            tab
        })
        .collect();
    (state, home, tabs)
}

#[muxy_ui::test]
fn a_cut_off_tab_name_shows_in_a_tooltip(cx: &mut TestAppContext) {
    let (state, _, _) = titled_tabs(&[LONG, "logs"]);
    let (boot, _requests) = stub_boot(state);
    let (_view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1400.0), px(600.0)));
    redraw(cx);
    assert!(hovering_shows(cx, "tab-cell-0".into(), LONG));
    assert!(!hovering_shows(cx, "tab-cell-1".into(), "logs"));
}

#[muxy_ui::test]
fn a_tab_too_narrow_for_its_name_shows_it_in_a_tooltip(cx: &mut TestAppContext) {
    let names: Vec<_> = (0..30).map(|number| format!("shell {number}")).collect();
    let titles: Vec<_> = names.iter().map(String::as_str).collect();
    let (mut state, home, tabs) = titled_tabs(&titles);
    state.select_tab(home, tabs[0]).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (_view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(900.0), px(600.0)));
    redraw(cx);
    assert!(hovering_shows(cx, "tab-cell-1".into(), "shell 1"));
}

#[muxy_ui::test]
fn a_cut_off_name_in_the_tab_sidebar_shows_in_a_tooltip(cx: &mut TestAppContext) {
    let (state, _, tabs) = titled_tabs(&[LONG, "logs"]);
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    boot.settings.appearance.sidebar_expanded = true;
    let (_view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1200.0), px(600.0)));
    redraw(cx);
    assert!(hovering_shows(cx, format!("tab-row-{}", tabs[0]), LONG));
    assert!(!hovering_shows(cx, format!("tab-row-{}", tabs[1]), "logs"));
}

#[muxy_ui::test]
fn a_cut_off_pane_title_shows_in_a_tooltip(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(pane, SessionId::new(900))
        .expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(700.0), px(500.0)));
    view.update(cx, |model, cx| attach_panes(model, &[pane], cx));
    let title = LONG.repeat(3);
    view.update(cx, |model, cx| {
        let terminal = model.terminal(&pane).expect("terminal").view.clone();
        terminal.update(cx, |terminal, cx| {
            terminal.metadata(MetadataEvent::Title(title.as_str().into()), cx);
        });
    });
    redraw(cx);
    assert!(hovering_shows(
        cx,
        format!("pane-title-{pane}-{title}"),
        &title
    ));
    let folder = view.read_with(cx, |model, _| {
        model.project_path_label(model.state.current_project().expect("project"))
    });
    assert!(hovering_shows(cx, "status-path".into(), &folder));
}

#[muxy_ui::test]
fn a_name_cut_off_only_by_the_hover_buttons_still_shows_in_a_tooltip(cx: &mut TestAppContext) {
    let (state, _, tabs) = titled_tabs(&["a", "logs"]);
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    boot.settings.appearance.sidebar_expanded = true;
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1200.0), px(600.0)));
    let row = format!("row-{}", tabs[0]);
    let cut = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| model.truncations.of(row.clone()).is_cut())
    };
    for length in 5..80 {
        let title = "m".repeat(length);
        view.update(cx, |model, cx| {
            model
                .state
                .set_tab_title(tabs[0], Some(title.clone()))
                .expect("title");
            cx.notify();
        });
        cx.simulate_mouse_move(
            runtime::point(px(600.0), px(300.0)),
            None,
            Modifiers::default(),
        );
        redraw(cx);
        assert!(!cut(cx), "no title is cut only under the pointer");
        let shown = hovering_shows(cx, format!("tab-row-{}", tabs[0]), &title);
        if cut(cx) {
            assert!(shown, "{title}");
            return;
        }
    }
    panic!("no title was cut off");
}

#[muxy_ui::test]
fn the_icon_of_a_split_tab_tells_the_tabs_name(cx: &mut TestAppContext) {
    let (mut state, _, tabs) = titled_tabs(&[LONG]);
    let first = first_project(&state).tabs[0].panes[0].id;
    let second = state.split_pane(first, Direction::Right).expect("split");
    for (pane, title) in [(first, "one"), (second, "two")] {
        state.set_pane_title(pane, title.to_owned()).expect("title");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1200.0), px(600.0)));
    redraw(cx);
    assert!(hovering_shows(
        cx,
        "tab-terminal".into(),
        &format!("{LONG}\n2 Panes: one, two")
    ));
    view.update(cx, |model, cx| {
        model.state.set_tab_title(tabs[0], None).expect("title");
        cx.notify();
    });
    redraw(cx);
    assert!(hovering_shows(
        cx,
        "tab-terminal".into(),
        "two\n2 Panes: one, two"
    ));
}
