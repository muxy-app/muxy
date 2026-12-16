use super::*;
use crate::state::messages::Opening;
use muxy_protocol::{ClientId, ClientKind, SessionClient, SessionStatus};

fn listed(project: ProjectId, id: u64, kind: ClientKind, attached: bool) -> ProjectSession {
    ProjectSession {
        info: info(project, id),
        attached,
        name: None,
        status: SessionStatus::Live,
        owner: Some(SessionClient {
            id: ClientId::new(),
            kind,
        }),
    }
}

#[test]
fn session_availability_coalesces_refreshes_and_retries_changes_during_a_fetch() {
    let (mut h, project) = home();
    h.identify(vec![]);
    for revision in [5, 6] {
        h.event(LOCAL, ClientEvent::SessionsChanged { revision });
    }
    assert_eq!(h.listings(), 1);
    let entry = |id, kind, attached| listed(project, id, kind, attached);
    h.emit(
        LOCAL,
        listing(project, 5, vec![entry(1, ClientKind::Cli, false)]),
    );
    assert_eq!(h.listings(), 1);
    h.emit(LOCAL, listing(project, 6, vec![]));
    assert_eq!(h.listings(), 0);
    h.emit(
        LOCAL,
        listing(
            ProjectId::new(),
            6,
            vec![entry(2, ClientKind::Mobile, false)],
        ),
    );
    assert_eq!(h.desktop.model.existing_sessions[&project].entries, []);
    h.event(LOCAL, ClientEvent::SessionsChanged { revision: 7 });
    let sessions = vec![
        entry(3, ClientKind::Mobile, true),
        entry(4, ClientKind::Mobile, false),
        entry(5, ClientKind::Cli, false),
    ];
    h.emit(LOCAL, listing(project, 7, sessions));
    assert_eq!(h.saved().session_references(LOCAL), [session(4)]);
    assert_eq!(h.state().window().active_pane, None);
    h.session(SessionCmd::Open(project, session(5), Opening::Selected));
    let selected = h.saved().window().active_pane.expect("selected");
    assert_eq!(h.state().pane_session(selected), Some((LOCAL, session(5))));
    h.event(LOCAL, ClientEvent::Disconnected);
    assert!(!h.desktop.model.existing_sessions.contains_key(&project));
}

#[test]
fn preparing_a_legacy_discard_preserves_adoption_in_the_same_close() {
    let mut h = Harness::new(stub_boot(empty()));
    h.identify(vec![]);
    let path = h.profile.path().join("legacy.json");
    std::fs::write(
        &path,
        r#"{"version":2,"projects":[],"window":{"selected_tab":{}},"pending_discards":[42]}"#,
    )
    .expect("legacy state");
    let mut state = muxy_app_core::store::load(path).expect("pending discard without operation");
    state.open_home_tab(LOCAL).expect("tab");
    acknowledge(&mut state);
    h.desktop.model.state = state;
    h.project(ProjectCmd::Refresh);
    let project = h.current().id;
    let mobile = listed(project, 43, ClientKind::Mobile, false);
    h.fail_next_save();
    h.local(listing(project, 1, vec![mobile]));
    assert_eq!(h.state().session_references(LOCAL), []);
    h.session(Close(h.active()));
    assert!(discarded(&mut h, session(42)));
    assert_eq!(h.saved().session_references(LOCAL), [session(43)]);
    assert!(!h.state().dismissed_sessions(LOCAL).contains(&session(43)));
}
