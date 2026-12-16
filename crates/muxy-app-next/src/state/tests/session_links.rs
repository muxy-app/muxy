use super::*;
use crate::{
    launch,
    state::{Effect, update},
};
use muxy_app_core::{Direction::Down, session_link::SessionLink};

fn link(id: u64) -> SessionLink {
    SessionLink {
        session: session(id),
        server: None,
        split: None,
    }
}

impl Harness {
    fn open_link(&mut self, link: SessionLink) {
        self.send(launch::opened(&[link.to_link()]));
    }

    fn located(&mut self, server: ServerId, id: u64, project: Option<ProjectId>) {
        self.emit(
            server,
            Update::SessionLocated {
                session: session(id),
                result: Ok(project.map(|project| info(project, id))),
            },
        );
    }
}

#[test]
fn launch_raises_and_opens_only_local_directory_urls() {
    let (mut h, _) = home();
    let dir = directory().join("Build #42");
    std::fs::create_dir(&dir).expect("folder");
    let url = url::Url::from_directory_path(&dir)
        .expect("file URL")
        .to_string();
    let msg = launch::opened(&[format!("{url}?skip"), format!("{url}#skip"), url]);
    let effects = update(&mut h.desktop.model, msg);
    assert!(matches!(effects.as_slice(), [Effect::Raise]));
    h.identify(vec![]);
    assert_eq!(h.current().directory, dir);
    assert_eq!(h.current().tabs.len(), 1);
}

#[test]
fn link_reuses_the_matching_pane_across_projects_and_tabs() {
    let (mut state, a, b, pane, _) = two_projects();
    bind(&mut state, pane, 7);
    state.open_terminal_tab(a).expect("second");
    state.select_project(b).expect("switch");
    acknowledge(&mut state);
    let mut h = Harness::new(stub_boot(state));
    h.identify(vec![info(a, 7)]);
    h.open_link(link(7));
    assert!(!sent!(h, Work::LocateSession(_)));
    assert_eq!(h.current().id, a);
    assert_eq!(h.current().tabs.len(), 2);
    assert_eq!(active(&h.saved()), pane);
}

#[test]
fn startup_defers_lookup_until_restore_and_reuses_the_result() {
    let (mut h, home) = home();
    h.open_link(link(8));
    h.local(Update::Connected(vec![]));
    assert!(!sent!(h, Work::LocateSession(_)));
    let mut catalog = page(1, 1);
    catalog.projects.push(h.current().descriptor());
    h.local(Update::Catalog(Ok(catalog)));
    assert!(sent!(h, Work::LocateSession(id) if id == session(8)));
    assert!(h.current().tabs.is_empty());
    h.located(LOCAL, 8, Some(home));
    let pane = h.active();
    assert_eq!(h.state().pane_session(pane), Some((LOCAL, session(8))));
    h.open_link(link(8));
    assert!(!sent!(h, Work::LocateSession(_)));
    assert_eq!(h.active(), pane);
    assert_eq!(h.current().tabs.len(), 1);
}

#[test]
fn split_uses_the_owners_selection_and_falls_back_to_a_tab() {
    let (mut state, a, _, source, _) = two_projects();
    let empty = state.add_project(LOCAL, directory()).expect("empty");
    acknowledge(&mut state);
    let mut h = ready(state, &[]);
    for (id, edge) in [(7, Right), (8, Down)] {
        let beside = if id == 7 { source } else { h.active() };
        h.open_link(SessionLink {
            split: Some(edge),
            ..link(id)
        });
        h.located(LOCAL, id, Some(a));
        assert_eq!(h.current().id, a);
        assert_eq!(h.current().tabs.len(), 1);
        assert_eq!(
            h.current().tabs[0].layout.neighbor(beside, edge),
            Some(h.active())
        );
        assert_eq!(
            h.state().pane_session(h.active()),
            Some((LOCAL, session(id)))
        );
    }
    h.open_link(SessionLink {
        split: Some(Down),
        ..link(9)
    });
    h.located(LOCAL, 9, Some(empty));
    assert_eq!(h.current().id, empty);
    assert_eq!(h.current().tabs.len(), 1);
}

#[test]
fn quick_terminal_link_never_duplicates_its_session_in_a_tab() {
    let (mut state, pane) = terminal();
    let quick = state.ensure_quick_terminal();
    bind(&mut state, quick, 7);
    let mut h = ready(state, &[42, 7]);
    h.open_link(link(7));
    assert!(!sent!(h, Work::LocateSession(_)));
    assert_eq!(h.active(), pane);
    assert_eq!(h.current().tabs.len(), 1);
}

#[test]
fn unknown_ended_and_superseded_links_leave_layout_intact() {
    let (mut h, project) = home();
    h.identify(vec![]);
    let before = h.state().clone();
    h.open_link(SessionLink {
        server: Some(ServerIdentity::from_u128(99)),
        ..link(7)
    });
    assert!(h.desktop.model.problems.error.is_some());
    assert!(!sent!(h, Work::LocateSession(_)));
    h.send(Msg::DismissProblem);
    h.open_link(link(8));
    h.open_link(SessionLink {
        server: Some(ServerIdentity::from_u128(1)),
        ..link(7)
    });
    assert!(sent!(h, Work::LocateSession(id) if id == session(7)));
    h.located(LOCAL, 8, Some(project));
    h.located(LOCAL, 7, None);
    assert!(h.desktop.model.problems.error.is_some());
    assert_eq!(h.state(), &before);
}

#[cfg(unix)]
#[test]
fn remote_link_never_selects_a_local_session_with_the_same_id() {
    let (state, local_pane) = terminal();
    let server = ServerId::new();
    let mut h = Harness::new(remote_boot(state, vec![entry(server)]));
    h.identify(vec![info(h.current().id, 42)]);
    let (catalog, project) = remote_catalog();
    h.emit(server, Update::Connected(vec![]));
    h.emit(server, Update::Catalog(Ok(catalog)));
    h.open_link(SessionLink {
        server: h.state().server_identity(server),
        ..link(42)
    });
    assert!(!sent!(h, Work::LocateSession(_)));
    assert!(
        h.sent(server)
            .any(|w| matches!(w, Work::LocateSession(id) if id == session(42)))
    );
    h.located(LOCAL, 42, Some(project));
    assert!(
        h.state()
            .session_panes(server, session(42))
            .next()
            .is_none()
    );
    assert_eq!(h.active(), local_pane);
    h.located(server, 42, Some(project));
    assert_eq!(h.current().id, project);
    assert_eq!(
        h.state().pane_session(h.active()),
        Some((server, session(42)))
    );
}
