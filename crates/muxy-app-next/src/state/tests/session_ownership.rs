use super::*;
use crate::state::messages::Opening;
use muxy_protocol::{ClientId, ClientKind, SessionClient, SessionStatus};

#[test]
fn session_availability_coalesces_refreshes_and_retries_changes_during_a_fetch() {
    let (mut h, project) = home();
    h.identify(vec![]);
    for revision in [5, 6] {
        h.event(LOCAL, ClientEvent::SessionsChanged { revision });
    }
    assert_eq!(h.listings(), 1);
    let entry = |id, kind, attached| ProjectSession {
        info: info(project, id),
        attached,
        name: None,
        status: SessionStatus::Live,
        owner: Some(SessionClient {
            id: ClientId::new(),
            kind,
        }),
    };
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
