use super::*;
use muxy_protocol::{
    ClientId, ClientKind, ProjectSession, ProjectSessions, SessionClient, SessionStatus,
};

#[test]
fn session_availability_coalesces_refreshes_and_retries_changes_during_a_fetch() {
    let mut state = empty();
    let project = state.ensure_home_project(local()).expect("home");
    let op = state.project_intents(local())[0].operation;
    state
        .complete_project_intent(local(), op, true)
        .expect("ack");
    let mut h = Harness::new(stub_boot(state));
    h.identify(vec![]);
    for revision in [5, 6] {
        h.event(local(), ClientEvent::SessionsChanged { revision });
    }
    assert_eq!(h.listings(), 1);
    let page = |project, revision, sessions| Update::ProjectSessions {
        project,
        result: Ok(ProjectSessions {
            revision,
            sessions,
            next: None,
        }),
    };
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
        local(),
        page(project, 5, vec![entry(1, ClientKind::Cli, false)]),
    );
    assert_eq!(h.listings(), 1);
    h.emit(local(), page(project, 6, vec![]));
    assert_eq!(h.listings(), 0);
    h.emit(
        local(),
        page(
            ProjectId::new(),
            6,
            vec![entry(2, ClientKind::Mobile, false)],
        ),
    );
    assert_eq!(h.desktop.model.existing_sessions[&project].entries, []);
    h.event(local(), ClientEvent::SessionsChanged { revision: 7 });
    let sessions = vec![
        entry(3, ClientKind::Mobile, true),
        entry(4, ClientKind::Mobile, false),
        entry(5, ClientKind::Cli, false),
    ];
    h.emit(local(), page(project, 7, sessions));
    assert_eq!(h.saved().session_references(local()), [session(4)]);
    assert_eq!(h.state().window().active_pane, None);
    h.event(local(), ClientEvent::Disconnected);
    assert!(!h.desktop.model.existing_sessions.contains_key(&project));
}
