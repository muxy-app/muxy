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
