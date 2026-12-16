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

use muxy_core::shortcuts::ShortcutId as Id;
use muxy_protocol::{GitAction as A, GitReply as R, GitRequest, WorktreeHook, WorktreeRemoval};

#[test]
fn dirty_removal_requires_a_fresh_inspection_and_separate_hook_consent() {
    let (mut h, server, _, id) = trees();
    let reply = |action, value| Update::Git {
        request: GitRequest {
            project: id,
            action,
        },
        result: Ok(value),
    };
    let hook = WorktreeHook {
        command: "echo reviewed".into(),
        project: true,
        name: None,
    };
    for answer in [Answer::Cancel, Answer::Checked] {
        h.send(Msg::Worktree(Win::Main, id, Id::RemoveProject));
        h.emit(
            server,
            reply(
                A::InspectRemoval,
                R::Removal(WorktreeRemoval {
                    directory: ServerPath::from("/home/dev/review"),
                    device: 1,
                    inode: 1,
                    dirty: true,
                    status: vec![],
                    head: None,
                    branch: None,
                }),
            ),
        );
        h.emit(
            server,
            reply(
                A::WorktreeHooks { teardown: true },
                R::WorktreeHooks(vec![hook.clone()]),
            ),
        );
        let approved = matches!(answer, Answer::Checked);
        h.answer(answer);
        assert_eq!(h.sent(server).any(|w|matches!(w,Work::Git(GitRequest{action:A::Worktree(t),..}) if t.options.as_ref().and_then(|o|o.hooks.as_deref())==Some(std::slice::from_ref(&hook)))),approved);
    }
}
