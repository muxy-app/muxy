use super::*;
use muxy_protocol::WorktreeAction::Create;

pub(super) fn trees() -> (Harness, ServerId, ProjectId, CatalogPage) {
    let (mut h, server, parent) = remote_project();
    let mut catalog = page(2, 2);
    catalog
        .projects
        .push(h.state().project(parent).expect("parent").descriptor());
    for name in ["review", "redo"] {
        let mut p = ProjectDescriptor::new(ServerPath::from(format!("/home/dev/{name}")), []);
        p.parent_id = Some(parent);
        p.kind = Some(muxy_protocol::ProjectKind::Worktree);
        catalog.projects.push(p);
    }
    h.emit(server, Update::Catalog(Ok(catalog.clone())));
    h.project(ProjectCmd::Select(parent));
    (h, server, parent, catalog)
}

#[test]
fn only_a_current_scan_can_prune_and_a_tab_opened_during_the_scan_wins() {
    for protect in [true, false] {
        let (mut h, server, root, catalog) = trees();
        let id = catalog.projects[1].id;
        assert!(
            h.sent(server)
                .any(|w| matches!(w, Work::ExtensionClient(_)))
        );
        let epoch = h.desktop.model.servers[&server].epoch(server);
        let gone = || vec![(id, "/home/dev/review".into())];
        h.send(Msg::Scanned(epoch, root, gone()));
        assert!(h.state().project(id).is_some());
        let mut stale = epoch;
        stale.generation += 1;
        h.send(Msg::Scanned(stale, root, gone()));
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
    let (mut h, server, _, catalog) = trees();
    let id = catalog.projects[1].id;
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
        let removal = WorktreeRemoval {
            directory: "/home/dev/review".into(),
            device: 1,
            inode: 1,
            dirty: true,
            status: vec![],
            head: None,
            branch: None,
        };
        h.emit(server, reply(A::InspectRemoval, R::Removal(removal)));
        let read = A::WorktreeHooks { teardown: true };
        h.emit(server, reply(read, R::WorktreeHooks(vec![hook.clone()])));
        let approved = matches!(answer, Answer::Checked);
        h.answer(answer);
        assert_eq!(h.sent(server).any(|w|matches!(w,Work::Git(GitRequest{action:A::Worktree(t),..}) if t.options.as_ref().and_then(|o|o.hooks.as_deref())==Some(std::slice::from_ref(&hook)))),approved);
    }
}

#[test]
fn commit_uses_the_reviewed_branch_and_keeps_staged_only_for_next_time() {
    use muxy_desktop_core::{ai::PROVIDERS, repository_actions::Action};
    use muxy_protocol::GitSummary;
    for stale in [true, false] {
        let (mut h, server, id, _) = trees();
        h.desktop.model.settings.ai.commit.include_unstaged = false;
        let mut h = pickers::show(h);
        h.post(super::super::git::change(move |s, out| {
            let branch = Some("main".into());
            s.status.summary = Some(GitSummary {
                branch,
                changed: 2,
                ..GitSummary::default()
            });
            s.ai(id, Action::Commit, false, PROVIDERS[..1].to_vec(), out);
        }));
        h.frame(Duration::ZERO);
        let s = &mut h.rt.state.model;
        assert!(s.windows[&Win::Main].git.effective().include_unstaged);
        if stale {
            s.status.summary.as_mut().expect("current").branch = Some("other".into());
        }
        h.requests.borrow()[&server].try_iter().for_each(drop);
        h.click("placeholder-action-0");
        h.frame(Duration::ZERO);
        assert!(!h.rt.state.model.settings.ai.commit.include_unstaged);
        assert_eq!(
            h.requests.borrow()[&server]
                .try_iter()
                .any(|(_, w)| matches!(w, Work::ExtensionClient(_))),
            !stale
        );
    }
}

#[test]
fn creating_from_a_child_targets_the_parent_and_uses_the_edited_branch() {
    let (mut h, server, parent, catalog) = trees();
    h.project(ProjectCmd::Select(catalog.projects[1].id));
    let mut h = pickers::show(h);
    chrome::command(&mut h, Id::NewWorktree);
    h.rt.paste("build");
    input::tap(&mut h, rune::Key::Tab, rune::Mods::NONE);
    h.rt.paste("-topic");
    h.click("placeholder-action-0");
    h.frame(Duration::ZERO);
    let intent = h.requests.borrow()[&server]
        .try_iter()
        .find_map(|(_, work)| match work {
            Work::Git(GitRequest {
                project,
                action: A::Worktree(intent),
            }) if project == parent => Some(intent),
            _ => None,
        })
        .expect("create sibling");
    assert!(matches!(intent.action,Create{branch,..} if branch=="build-topic"));
    let options = intent.options.expect("options");
    assert!(options.hooks.is_none() && options.name.as_deref() == Some("build"));
}
