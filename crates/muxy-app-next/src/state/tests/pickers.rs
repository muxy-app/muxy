use super::input::tap;
use super::*;
use crate::{commands, test_support::Headless};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, Mods};

fn show(h: Harness) -> Headless {
    let mut h = h.into_headless((900.0, 600.0), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    h
}

fn open(h: &mut Headless, id: Id) {
    h.post(
        commands::all()
            .find(|c| c.shortcut == Some(id))
            .expect("command")
            .message(Win::Main),
    );
    h.frame(Duration::ZERO);
    assert!(h.rt.active_key_context().has_tag("Picker"));
}

#[test]
fn existing_terminals_rechecks_revisions_and_reopens_only_unattached_sessions() {
    let mut h = input::focused();
    let project =
        h.rt.state
            .model
            .state
            .current_project_id()
            .expect("project");
    let send = |h: &mut Headless, rev| {
        let sessions = [42, 50, 51, 52].map(|id| ProjectSession {
            info: info(project, id),
            attached: id == 50,
            name: None,
            owner: None,
            status: muxy_protocol::SessionStatus::Live,
        });
        h.post(Msg::ingress(
            LOCAL,
            1,
            listing(project, rev, sessions.to_vec()),
        ));
        h.frame(Duration::ZERO);
    };
    open(&mut h, Id::ExistingTerminals);
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::SessionsChanged { revision: 3 }),
    ));
    send(&mut h, 2);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(
        h.rt.state.model.state.session_references(LOCAL),
        [session(42)]
    );
    send(&mut h, 3);
    assert_eq!(h.rt.state.model.existing_count(), 2);
    h.rt.paste("52");
    tap(&mut h, Key::Enter, Mods::NONE);
    let s = &h.rt.state.model.state;
    assert_eq!(s.pane_session(active(s)), Some((LOCAL, session(52))));
    assert_eq!(h.rt.state.model.existing_count(), 1);
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
}

#[test]
fn worktree_switcher_preserves_selection_across_catalog_changes_and_inspects_before_removal() {
    let (mut h, server, parent) = remote_project();
    let mut catalog = page(2, 2);
    catalog
        .projects
        .push(h.state().project(parent).expect("parent").descriptor());
    let [a, b] = ["review", "redo"].map(|name| {
        let mut p = ProjectDescriptor::new(ServerPath::from(format!("/home/dev/{name}")), []);
        p.parent_id = Some(parent);
        p.kind = Some(muxy_protocol::ProjectKind::Worktree);
        let id = p.id;
        catalog.projects.push(p);
        id
    });
    h.emit(server, Update::Catalog(Ok(catalog.clone())));
    h.project(ProjectCmd::Select(a));
    h.desktop.model.settings.appearance.worktree_recent_order = false;
    let mut h = show(h);
    let down = |h: &mut Headless| {
        open(h, Id::SwitchWorktree);
        tap(h, Key::Down, Mods::NONE);
        tap(h, Key::Enter, Mods::NONE);
        h.rt.state.model.state.current_project_id()
    };
    assert_eq!(down(&mut h), Some(b));
    h.rt.state.model.settings.appearance.worktree_recent_order = true;
    assert_eq!(down(&mut h), Some(a));
    open(&mut h, Id::SwitchWorktree);
    h.rt.paste("/home/dev/re");
    tap(&mut h, Key::Down, Mods::NONE);
    catalog.revision += 1;
    catalog.projects[2].name = "Changed".into();
    let generation = h.rt.state.model.servers[&server].generation;
    h.post(Msg::ingress(
        server,
        generation,
        Update::Catalog(Ok(catalog)),
    ));
    h.frame(Duration::ZERO);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(b));
    open(&mut h, Id::SwitchWorktree);
    h.frame(Duration::from_millis(300));
    h.click(&format!("{}-{a}", Id::RemoveProject.name()));
    h.frame(Duration::ZERO);
    assert!(h.requests.borrow()[&server].try_iter().any(|(_,w)|matches!(w,Work::Git(r) if r.project==a && r.action==muxy_protocol::GitAction::InspectRemoval)));
    assert!(h.rt.state.model.state.project(a).is_some());
}
