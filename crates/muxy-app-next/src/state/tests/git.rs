use super::*;

fn trees() -> (Harness, ServerId, ProjectId, ProjectId) {
    let (mut h, server, parent) = remote_project();
    let mut catalog = page(2, 2);
    let mut child = ProjectDescriptor::new(ServerPath::from("/home/dev/review"), []);
    child.parent_id = Some(parent);
    child.kind = Some(muxy_protocol::ProjectKind::Worktree);
    let id = child.id;
    catalog.projects = vec![
        h.state().project(parent).expect("parent").descriptor(),
        child,
    ];
    h.emit(server, Update::Catalog(Ok(catalog)));
    h.project(ProjectCmd::Select(parent));
    (h, server, parent, id)
}

#[test]
fn only_a_current_scan_can_prune_and_a_tab_opened_during_the_scan_wins() {
    for protect in [true, false] {
        let (mut h, server, root, id) = trees();
        let epoch = h.desktop.model.servers[&server].epoch(server);
        let gone = || vec![(id, "/home/dev/review".into())];
        h.send(Msg::Scanned(epoch, root, gone()));
        assert!(h.state().project(id).is_some());
        h.send(Msg::Scanned(
            super::super::Epoch {
                generation: epoch.generation + 1,
                ..epoch
            },
            root,
            gone(),
        ));
        assert!(h.state().project(id).is_some());
        if protect {
            h.tab(TabCmd::In(id));
        }
        h.send(Msg::Scanned(epoch, root, gone()));
        assert_eq!(h.saved().project(id).is_some(), protect);
        assert_eq!(h.sent(server).any(|w|matches!(w,Work::MutateProject(i) if i.mutation==muxy_protocol::ProjectMutation::PruneWorktree(id))),!protect);
    }
}
