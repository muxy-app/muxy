use super::*;
use crate::state::{sidebar::Action, worktrees};
use muxy_protocol::WorktreeAction::Create;

pub(super) fn trees() -> (Harness, ServerId, ProjectId, CatalogPage) {
    let (mut h, server, parent) = remote_project();
    let mut catalog = page(2, 2);
    let root = h.state().project(parent).expect("parent");
    catalog.projects.push(root.descriptor());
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
fn first_scan_reveals_existing_worktrees_without_overriding_a_manual_toggle() {
    for (found, toggle) in [(false, false), (true, false), (true, true)] {
        let (mut h, server, _) = remote_project();
        h.project(ProjectCmd::Add(server, "/home/dev/new".into()));
        let root = h.current().id;
        assert!(!h.desktop.model.trees_visible(root));
        h.ack_all(server);
        let mut catalog = page(2, 2);
        catalog.projects = h
            .state()
            .projects()
            .iter()
            .filter(|p| p.server_id == server)
            .map(muxy_app_core::Project::descriptor)
            .collect();
        h.emit(server, Update::Catalog(Ok(catalog)));
        let epoch = h.desktop.model.servers[&server].epoch(server);
        if toggle {
            h.send(Msg::Sidebar(Action::Worktrees(root)));
            assert!(h.desktop.model.can_add_worktree(root));
            h.send(Msg::Sidebar(Action::Worktrees(root)));
        }
        let scan = worktrees::Scan {
            found,
            prune: vec![],
        };
        h.send(Msg::Scanned(epoch, root, Some(scan)));
        assert_eq!(h.desktop.model.trees_visible(root), found && !toggle);
        if !found {
            h.send(Msg::Sidebar(Action::Worktrees(root)));
            assert!(h.desktop.model.can_add_worktree(root));
        }
    }
}

#[test]
fn only_a_current_scan_can_prune_and_a_tab_opened_during_the_scan_wins() {
    for protect in [true, false] {
        let (mut h, server, root, catalog) = trees();
        let id = catalog.projects[1].id;
        let scanning = h
            .sent(server)
            .any(|w| matches!(w, Work::ExtensionClient(_)));
        assert!(scanning);
        let epoch = h.desktop.model.servers[&server].epoch(server);
        let gone = || {
            Some(worktrees::Scan {
                found: true,
                prune: vec![(id, "/home/dev/review".into())],
            })
        };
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
        let prune = muxy_protocol::ProjectMutation::PruneWorktree(id);
        let sent = h
            .sent(server)
            .any(|w| matches!(w,Work::MutateProject(i) if i.mutation==prune));
        assert_eq!(sent, !protect);
    }
}

use muxy_core::shortcuts::ShortcutId as Id;
use muxy_protocol::{GitAction as A, GitReply as R, GitRequest, WorktreeHook, WorktreeRemoval};

fn tree(work: Work, id: ProjectId) -> Option<muxy_protocol::WorktreeIntent> {
    let Work::Git(request) = work else {
        return None;
    };
    let A::Worktree(intent) = request.action else {
        return None;
    };
    (request.project == id).then_some(intent)
}

#[test]
fn dirty_removal_requires_a_fresh_inspection_and_separate_hook_consent() {
    let (mut h, server, _, catalog) = trees();
    let id = catalog.projects[1].id;
    let reply = |action, value| {
        let request = GitRequest {
            project: id,
            action,
        };
        Update::Git {
            request,
            result: Ok(value),
        }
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
        let removal = h.sent(server).find_map(|w| tree(w, id));
        assert_eq!(removal.is_some(), approved);
        let reviewed = removal.and_then(|t| t.options?.hooks);
        assert_eq!(reviewed, approved.then(|| vec![hook.clone()]));
    }
}

#[test]
fn commit_uses_the_reviewed_branch_and_keeps_staged_only_for_next_time() {
    use muxy_desktop_core::{ai::PROVIDERS, repository_actions::Action};
    use muxy_protocol::GitSummary;
    for stale in [true, false] {
        let (mut h, _, id, _) = trees();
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
        h.click("placeholder-action-0");
        h.frame(Duration::ZERO);
        let model = &h.rt.state.model;
        assert!(!model.settings.ai.commit.include_unstaged);
        assert_eq!(model.running_ai.contains_key(&id), !stale);
    }
}

#[test]
fn cached_worktrees_do_not_allow_creation_after_git_reports_no_repository() {
    let (mut h, server, parent, _) = trees();
    h.emit(
        server,
        Update::Git {
            request: GitRequest {
                project: parent,
                action: A::Summary,
            },
            result: Ok(R::Summary(None)),
        },
    );
    let mut h = pickers::show(h);
    command_palette::run(&mut h, "new worktree");
    assert!(h.rt.active_key_context().has_tag("Picker"));
    input::tap(&mut h, rune::Key::Escape, rune::Mods::NONE);
    command_palette::run(&mut h, "switch worktree");
    input::tap(&mut h, rune::Key::Down, rune::Mods::NONE);
    input::tap(&mut h, rune::Key::Enter, rune::Mods::NONE);
    assert_ne!(h.rt.state.model.state.current_project_id(), Some(parent));
}

#[test]
fn creating_from_a_child_targets_the_parent_and_uses_the_edited_branch() {
    let (mut h, server, parent, catalog) = trees();
    h.project(ProjectCmd::Select(catalog.projects[1].id));
    let mut h = pickers::show(h);
    chrome::command(&mut h, Id::NewWorktree);
    let controls = h.rt.accessibility_tree();
    let (_, picker) = controls
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some("choose-branch"))
        .expect("branch picker");
    assert_eq!(picker.value(), Some("HEAD"));
    assert!(picker.supports_action(rune::rune_a11y::Action::Click));
    h.rt.paste("build");
    input::tap(&mut h, rune::Key::Tab, rune::Mods::NONE);
    h.rt.paste("-topic");
    h.click("placeholder-action-0");
    h.frame(Duration::ZERO);
    let requests = h.requests.borrow();
    let mut work = requests[&server].try_iter();
    let intent = work
        .find_map(|(_, w)| tree(w, parent))
        .expect("create sibling");
    assert!(matches!(intent.action,Create{branch,..} if branch=="build-topic"));
    let options = intent.options.expect("options");
    assert!(options.hooks.is_none() && options.name.as_deref() == Some("build"));
}
