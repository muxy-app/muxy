use super::*;
use crate::state::sidebar::Action;
use muxy_app_core::settings::{Appearance, HostFilter, ProjectOrder};

#[test]
fn hiding_servers_preserves_tabs_and_reveals_explicit_destinations() {
    let remote = ServerId::new();
    let (catalog, id) = remote_catalog();
    let mut state = empty();
    state.apply_catalog(remote, &catalog).expect("catalog");
    let tab = state.open_terminal_tab(id).expect("remote tab");
    let local = state.add_project(LOCAL, directory()).expect("local");
    state.open_terminal_tab(local).expect("local tab");
    let active = state.window().active_pane;
    let mut h = Harness::new(remote_boot(state, vec![entry(remote)]));
    h.project(ProjectCmd::Select(id));
    h.send(Msg::Sidebar(Action::Server(remote)));
    assert_eq!(h.state().window().active_pane, active);
    assert_eq!(h.saved().project(id).expect("remote").tabs[0].id, tab);
    assert!(!h.sent(remote).any(|w| matches!(w, Work::Stop)));
    let saved = Appearance::load(&h.profile.path().join("settings.toml")).expect("filter");
    assert_eq!(saved.sidebar_hosts, HostFilter::Chosen);
    assert!(!saved.server_expanded(remote));
    h.send(Msg::Sidebar(Action::Server(LOCAL)));
    assert!(h.state().current_project().is_none());
    h.tab(TabCmd::Select(tab));
    assert_eq!(h.current().id, id);
    assert!(h.desktop.model.server_shown(remote));
    h.tab(TabCmd::Home(LOCAL, None));
    assert!(h.current().server_id.is_local());
    assert!(h.desktop.model.server_shown(LOCAL));
}

#[test]
fn choosing_offline_servers_starts_from_the_visible_set_and_connects() {
    let remote = ServerId::new();
    let mut server = entry(remote);
    server.ssh_command = Some("custom".into());
    let mut fake = remote_boot(empty(), vec![server]);
    fake.boot.settings.appearance.sidebar_remote_servers = false;
    let mut h = Harness::new(fake);
    assert_eq!(
        h.desktop.model.settings.appearance.sidebar_hosts,
        HostFilter::Chosen
    );
    h.send(Msg::Sidebar(Action::Filter(HostFilter::Online)));
    assert!(!h.desktop.model.server_shown(remote));
    assert!(h.desktop.model.server_shown(LOCAL));
    h.send(Msg::Sidebar(Action::Server(remote)));
    assert!(h.desktop.model.server_shown(LOCAL));
    assert!(h.desktop.model.server_shown(remote));
    #[cfg(unix)]
    assert!(h.sent(remote).any(|w| matches!(w, Work::Connect)));
    h.send(Msg::Sidebar(Action::Filter(HostFilter::All)));
    h.send(Msg::Sidebar(Action::Server(LOCAL)));
    h.tab(TabCmd::New);
    assert!(
        matches!(h.desktop.model.pending_remote, Some(super::super::RemoteIntent::HomeTab(id)) if id == remote)
    );
}

#[test]
fn filtered_reorder_preserves_manual_order_and_stable_legacy_dates() {
    let mut state = empty();
    let [a, b, c] = ["z", "repo10", "repo2"].map(|name| {
        let id = state.add_project(LOCAL, directory()).expect("project");
        state.rename_project(id, name).expect("name");
        id
    });
    let space = state.create_workspace("studio").expect("workspace");
    let mut json = serde_json::to_value(state).expect("encode");
    for i in [0, 2] {
        json["projects"][i]
            .as_object_mut()
            .expect("project")
            .remove("created_at");
    }
    let mut h = Harness::new(stub_boot(serde_json::from_value(json).expect("legacy")));
    for id in [a, c] {
        h.send(Msg::Sidebar(Action::Member(space, id)));
    }
    h.send(Msg::Sidebar(Action::Workspace(Some(space))));
    h.project(ProjectCmd::Move(c, a));
    assert_eq!(h.desktop.model.navigation_projects(), [c, a]);
    h.send(Msg::Sidebar(Action::Workspace(None)));
    for (sort, order) in [
        (ProjectOrder::Name, [c, b, a]),
        (ProjectOrder::DateAdded, [c, a, b]),
        (ProjectOrder::Manual, [c, a, b]),
    ] {
        h.send(Msg::Sidebar(Action::Sort(sort)));
        assert_eq!(h.desktop.model.navigation_projects(), order);
    }
}

use crate::test_support::Headless;
use muxy_app_core::settings::SidebarCollapsedStyle;
use muxy_core::shortcuts::ShortcutId;

fn show(mut fake: crate::test_support::FakeBoot, auto: bool, wide: bool) -> Headless {
    let a = &mut fake.boot.settings.appearance;
    a.sidebar_auto_hide = auto;
    a.sidebar_expanded = wide;
    let mut h = Harness::new(fake).into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    wait(&mut h, 0);
    h
}

fn wait(h: &mut Headless, ms: u64) {
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(ms));
    h.frame(Duration::ZERO);
}

fn open(h: &Headless) -> bool {
    h.rt.state.model.sidebar.peek.open()
}

#[test]
fn peek_cancels_short_visits_and_reverses_during_grace_or_exit() {
    for wide in [false, true] {
        let mut h = show(stub_boot(terminal().0), true, wide);
        h.rt.pointer_move(5.0, 100.0);
        wait(&mut h, 70);
        h.rt.pointer_move(600.0, 100.0);
        wait(&mut h, 120);
        assert!(!open(&h));
        h.rt.pointer_move(5.0, 100.0);
        wait(&mut h, 120);
        assert!(open(&h));
        for ms in [250, 320] {
            h.rt.pointer_leave();
            wait(&mut h, ms);
            assert_eq!(open(&h), ms < 300);
            h.rt.pointer_move(31.0, 100.0);
            wait(&mut h, 50);
            assert!(open(&h));
        }
        h.rt.window_focus(false);
        h.rt.pointer_move(5.0, 101.0);
        wait(&mut h, 320);
        assert!(!open(&h));
    }
}

#[test]
fn pinned_hidden_sidebar_ignores_outside_motion_and_dismisses_on_press_or_toggle() {
    let mut fake = stub_boot(terminal().0);
    fake.boot.settings.appearance.sidebar_collapsed_style = SidebarCollapsedStyle::Hidden;
    let mut h = show(fake, true, false);
    h.rt.pointer_move(5.0, 100.0);
    wait(&mut h, 150);
    assert!(!open(&h));
    h.rt.pointer_move(500.0, 120.0);
    for press in [true, false] {
        assert!(h.rt.dispatch_action(ShortcutId::ToggleSidebar.name()));
        wait(&mut h, 400);
        assert!(open(&h));
        assert!(h.rt.state.model.settings.appearance.sidebar_expanded);
        if press {
            h.rt.pointer_down(550.0, 120.0);
            h.rt.pointer_up(550.0, 120.0);
        } else {
            h.click("toggle-sidebar");
        }
        wait(&mut h, 40);
        assert!(!open(&h));
    }
}

#[test]
fn filter_holds_peek_and_supports_multiple_changes_without_dismissing() {
    let remote = ServerId::new();
    let mut fake = remote_boot(terminal().0, vec![entry(remote)]);
    fake.boot.settings.appearance.sidebar_header_visible = true;
    let mut h = show(fake, true, true);
    h.rt.pointer_move(5.0, 120.0);
    wait(&mut h, 140);
    wait(&mut h, 350);
    h.click("server-filter");
    wait(&mut h, 350);
    assert!(h.rt.state.model.sidebar.filter);
    h.rt.pointer_move(700.0, 100.0);
    wait(&mut h, 500);
    assert!(open(&h));
    for id in [remote, LOCAL] {
        h.click(&format!("host-{id}"));
        wait(&mut h, 50);
        assert!(!h.rt.state.model.server_shown(id));
    }
    assert!(h.rt.state.model.state.current_project().is_none());
    input::tap(&mut h, rune::Key::Escape, rune::Mods::NONE);
    assert!(!h.rt.state.model.sidebar.filter);
    h.rt.pointer_leave();
    wait(&mut h, 500);
    assert!(!open(&h));
}

#[test]
fn drag_moves_a_project_without_selecting_it_and_context_targets_its_own_row() {
    let (state, first, second, _, _) = two_projects();
    let selected = state.current_project_id();
    let mut h = show(stub_boot(state), false, true);
    let key = |id| format!("project-{id}-false");
    let (x, y) = h.rt.find(&key(first)).expect("source");
    let (_, to) = h.rt.find(&key(second)).expect("target");
    h.rt.pointer_move(x, y);
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(x, to);
    wait(&mut h, 16);
    assert_eq!(h.rt.state.model.sidebar.drop_target, Some(second));
    h.rt.pointer_up(x, to);
    wait(&mut h, 300);
    assert_eq!(h.rt.state.model.navigation_projects(), [second, first]);
    assert_eq!(h.rt.state.model.state.current_project_id(), selected);
    let (x, y) = h.rt.find(&key(first)).expect("moved");
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    wait(&mut h, 350);
    assert!(h.rt.state.model.sidebar.menu.is_open());
    h.click("new-terminal");
    wait(&mut h, 100);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(first));
}
