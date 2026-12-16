use super::{
    Effect, Effects, Epoch, Msg, ProjectId, Reply, S, Win, Work, messages::ProjectCmd,
    projects::Prompt,
};
use muxy_app_core::settings::WorktreeLocation;
use muxy_core::tr;
use muxy_protocol::{
    GitAction as A, GitReply as R, GitRequest, OperationId, WorktreeAction as Tree, WorktreeHook,
    WorktreeIntent, WorktreeOptions, WorktreeRemoval,
};
use muxy_ui_next::Dialog;

pub(super) type Change = Box<dyn FnOnce(&mut S, &mut Effects) + Send>;
pub(super) struct Pending {
    pub epoch: Epoch,
    pub action: A,
    from: Option<ProjectId>,
    next: Next,
}
pub(super) enum Next {
    Refresh,
    Created(WorktreeLocation),
    Inspect(Win, bool),
    Remove(Win, WorktreeRemoval),
    Base(String),
}
pub(super) struct Confirmation(pub Epoch, pub Dialog, pub ProjectId, pub A, pub Next);
pub(super) fn tree(action: Tree, name: Option<String>, hooks: Option<Vec<WorktreeHook>>) -> A {
    let options = Some(WorktreeOptions { name, hooks });
    A::Worktree(WorktreeIntent {
        action,
        options,
        operation: OperationId::new(),
    })
}

pub(super) fn hooks(list: &[WorktreeHook]) -> String {
    list.iter()
        .map(|h| {
            let source = if h.project {
                tr!("Project")
            } else {
                tr!("Per-machine")
            };
            format!("[{source}] {}", h.command)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl S {
    pub(super) fn git(&mut self, project: ProjectId, action: A, next: Next, out: &mut Effects) {
        let Some((epoch, _)) = self.project_target(project) else {
            return;
        };
        if self.pending_git.contains_key(&project) {
            return;
        }
        self.pending_git.insert(
            project,
            Pending {
                epoch,
                action: action.clone(),
                from: self.state.current_project_id(),
                next,
            },
        );
        out.push(epoch.send(Work::Git(GitRequest { project, action })));
    }

    pub(super) fn git_reply(
        &mut self,
        epoch: Epoch,
        request: GitRequest,
        result: Reply<R>,
        out: &mut Effects,
    ) {
        let id = request.project;
        if !self
            .pending_git
            .get(&id)
            .is_some_and(|p| p.action == request.action && p.epoch == epoch)
        {
            self.status.git(epoch, request, result, out);
            return;
        }
        let Some(p) = self.pending_git.remove(&id) else {
            return;
        };
        let here = self.state.current_project_id() == p.from;
        match (p.next, result) {
            (Next::Inspect(win, merged), Ok(R::Removal(expected))) if here || merged => {
                self.git(
                    id,
                    A::WorktreeHooks { teardown: true },
                    Next::Remove(win, expected),
                    out,
                );
            }
            (Next::Remove(win, expected), result) => {
                let Some(child) = self.state.project(id) else {
                    return;
                };
                let mut message=if expected.dirty {
                    tr!("Remove worktree “%@” and permanently discard its uncommitted changes? Local processes will stop and its files will be deleted.",&child.name)
                }else{tr!("Remove worktree “%@” and delete its files? Local processes running from this worktree will stop.",&child.name)}.into_owned();
                let mut dialog = Dialog::confirm(
                    tr!("Confirm Git Operation"),
                    "",
                    tr!("Confirm"),
                    tr!("Cancel"),
                )
                .danger();
                let commands = match result {
                    Ok(R::WorktreeHooks(list)) if !list.is_empty() => {
                        message.push_str(&format!("\n\n{}", hooks(&list)));
                        dialog.checkbox =
                            Some(tr!("Run the teardown commands shown above").into_owned());
                        Some(list)
                    }
                    Err(e) => {
                        message.push_str(&tr!("Teardown hooks could not be loaded: %@\nContinuing will remove without hooks.",e.to_string()));
                        None
                    }
                    _ => None,
                };
                dialog.message = message;
                let action = tree(Tree::Remove { expected }, None, commands);
                let question = Confirmation(epoch, dialog, id, action, Next::Refresh);
                self.ask(win, Prompt::Git(Box::new(question)));
            }
            (
                Next::Created(location),
                Ok(reply @ (R::Project(_) | R::WorktreeSetupFailed { .. })),
            ) => {
                let child = match reply {
                    R::Project(p) => p.id,
                    R::WorktreeSetupFailed { project, message } => {
                        self.fail(message, out);
                        project.id
                    }
                    _ => return,
                };
                let settings = &mut self.settings.worktrees.projects;
                if location.is_default() {
                    settings.remove(&id);
                } else {
                    settings.insert(id, location);
                }
                out.push(Effect::SaveWorktrees);
                if here {
                    self.select_child = Some((epoch, child, p.from));
                }
                self.select_created(epoch, out);
            }
            (Next::Inspect(win, true), Ok(R::Done)) => {
                self.git(id, A::InspectRemoval, Next::Inspect(win, true), out)
            }
            (Next::Base(base), Ok(R::Done)) if here => {
                self.git(id, A::SwitchToBase(base), Next::Refresh, out)
            }
            (_, Err(e)) => self.fail(e.to_string(), out),
            _ => {}
        }
        if matches!(p.action, A::Worktree(_)) {
            self.refresh_catalog(epoch, out);
        }
        self.status.refresh(epoch, id, out);
        out.push(Effect::RedrawShared);
    }

    pub(super) fn leave_child(&self, id: ProjectId, out: &mut Effects) {
        if let Some(parent) = self
            .state
            .current_project()
            .filter(|p| p.id == id)
            .and_then(|p| p.parent_id)
        {
            out.push(Msg::Project(Win::Main, ProjectCmd::Select(parent)).dispatch());
        }
    }

    pub(super) fn select_created(&mut self, epoch: Epoch, out: &mut Effects) {
        if let Some((_, id, from)) = self
            .select_child
            .take_if(|(e, id, _)| *e == epoch && self.state.project(*id).is_some())
            && self.state.current_project_id() == from
        {
            out.push(Msg::Project(Win::Main, ProjectCmd::Select(id)).dispatch());
        }
    }
}
