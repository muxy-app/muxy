use super::*;
use muxy_protocol::{ProjectDescriptor, ProjectSessions, ServerInfo, UnreadableFile};

#[test]
fn a_restarted_server_lists_its_existing_sessions_once() {
    let mut state = empty();
    let project = state.ensure_home_project(local()).expect("home");
    let op = state.project_intents(local())[0].operation;
    state
        .complete_project_intent(local(), op, true)
        .expect("ack");
    let mut h = Harness::new(stub_boot(state));
    let listing = |revision| Update::ProjectSessions {
        project,
        result: Ok(ProjectSessions {
            revision,
            sessions: vec![],
            next: None,
        }),
    };
    h.identify(vec![]);
    h.event(local(), ClientEvent::SessionsChanged { revision: 100 });
    h.emit(local(), listing(100));
    assert_eq!(h.listings(), 1);
    h.event(local(), ClientEvent::Disconnected);
    h.send(Msg::Server(ServerCmd::Connect(local())));
    h.identify(vec![]);
    assert_eq!(h.listings(), 1);
    h.reply(
        local(),
        1,
        Update::Event(ClientEvent::SessionsChanged { revision: 110 }),
    );
    h.emit(local(), listing(5));
    assert_eq!(h.listings(), 0);
}

#[test]
fn requests_lost_when_the_server_stops_show_no_banner() {
    let mut h = Harness::new(stub_boot(empty()));
    h.identify(vec![]);
    h.emit(
        local(),
        Update::ReferencesSynced(Err(ClientError::Disconnected)),
    );
    h.emit(local(), Update::Catalog(Err(ClientError::Disconnected)));
    h.event(local(), ClientEvent::Disconnected);
    assert!(h.desktop.model.servers[&local()].disconnected());
    assert_eq!(h.desktop.model.problems.error, None);
    h.emit(local(), Update::Catalog(Err(ClientError::Timeout)));
    assert!(h.desktop.model.problems.error.is_some());
}

fn kept(name: &str) -> UnreadableFile {
    UnreadableFile {
        kept_as: ServerPath::from(format!("/state/{name}.unreadable-1")),
        error: "expected value".into(),
    }
}

fn replacement(h: &mut Harness, catalog: &CatalogPage) {
    let mut info = ServerInfo::current();
    info.unreadable = vec![kept("catalog.json"), kept("remote.json")];
    h.emit(local(), Update::ServerInfo(info, vec![]));
    h.emit(local(), Update::Connected(vec![]));
    h.emit(local(), Update::Catalog(Ok(catalog.clone())));
    let notice = h
        .desktop
        .model
        .problems
        .notice
        .take()
        .and_then(|(_, body)| body);
    assert!(notice.is_some_and(|body| body.ends_with("catalog.json.unreadable-1")));
}

#[test]
fn a_replaced_catalog_brings_the_servers_fresh_projects_with_one_notice() {
    let mut h = Harness::new(stub_boot(empty()));
    h.emit(local(), Update::Connected(vec![]));
    let mut known = page(1, 40);
    known
        .projects
        .push(ProjectDescriptor::new(known.home_directory.clone(), []));
    h.emit(local(), Update::Catalog(Ok(known.clone())));
    assert!(h.state().project(known.projects[0].id).is_some());
    let mut fresh = page(2, 1);
    fresh
        .projects
        .push(ProjectDescriptor::new(fresh.home_directory.clone(), []));
    replacement(&mut h, &fresh);
    let error = h
        .desktop
        .model
        .problems
        .error
        .as_ref()
        .expect("remote warning");
    assert!(error.ends_with("remote.json.unreadable-1") && !error.contains("catalog.json"));
    assert!(h.saved().project(fresh.projects[0].id).is_some());
    assert!(h.state().project(known.projects[0].id).is_none());
    h.emit(local(), Update::Connected(vec![]));
    h.emit(local(), Update::Catalog(Ok(fresh)));
    assert_eq!(h.desktop.model.problems.notice, None);
}

#[test]
fn a_first_catalog_names_the_catalog_the_server_kept() {
    let mut h = Harness::new(stub_boot(empty()));
    let catalog = page(2, 1);
    replacement(&mut h, &catalog);
    assert_eq!(h.saved().server_identity(local()), Some(catalog.server));
}
