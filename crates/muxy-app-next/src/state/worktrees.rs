use super::{Effect, Effects, Epoch, Msg, ProjectId, S, ServerId, Then, transact};
use muxy_client::{Client, ClientError};
use muxy_protocol::{
    ErrorCode, GitWorktree, OperationId, ServerPath, WorktreeAction, WorktreeIntent,
};
use std::path::PathBuf;

pub(super) type Child = (ProjectId, PathBuf);

fn reconcile(
    client: &Client,
    local: bool,
    (root, path): Child,
    mut children: Vec<Child>,
) -> Vec<Child> {
    let Ok(list) = client.git_worktrees(root) else {
        return vec![];
    };
    let resolve = |path: PathBuf| {
        if local {
            muxy_core::files::canonicalize(&path).unwrap_or(path)
        } else {
            path
        }
    };
    let own = resolve(path);
    for tree in &list {
        if tree.registered.is_none()
            && listed(tree)
            && resolve(tree.directory.as_path().to_owned()) != own
        {
            let action = WorktreeAction::Register {
                project: ProjectId::new(),
                directory: tree.directory.clone(),
            };
            let _ = client.git_add_worktree(
                root,
                WorktreeIntent {
                    operation: OperationId::new(),
                    action,
                    options: None,
                },
            );
        }
    }
    children.retain(|(id,dir)| {
        if list.iter().any(|w| (listed(w)||w.locked) && (w.registered==Some(*id)||w.directory==ServerPath::from(dir))) {
            return false;
        }
        let gone=if local { matches!(dir.try_exists(),Ok(false)) } else {
            matches!(client.file_info(*id, ServerPath(vec![])),Err(ClientError::Server(e)) if e.code==ErrorCode::BadPath)
        };
        gone && client.project_sessions(*id,None,None).is_ok_and(|p|p.sessions.is_empty() && p.next.is_none())
    });
    children
}

fn listed(w: &GitWorktree) -> bool {
    !w.primary && !w.bare && !w.prunable
}

impl S {
    pub(super) fn scan_all(&mut self, id: ServerId, out: &mut Effects) {
        let roots = self
            .state
            .projects()
            .iter()
            .filter(|p| p.server_id == id && p.parent_id.is_none());
        for root in roots.map(|p| p.id).collect::<Vec<_>>() {
            self.scan(root, out);
        }
    }

    pub(super) fn scan(&mut self, project: ProjectId, out: &mut Effects) {
        let Some(p) = self.state.project(project) else {
            return;
        };
        let root = p.parent_id.unwrap_or(project);
        let Some(epoch) = self.repository(root).filter(|_| self.trees_visible(root)) else {
            return;
        };
        let Some(parent) = self.state.project(root) else {
            return;
        };
        let id = epoch.server;
        let path = parent.directory.clone();
        let Some(server) = self.server(epoch).filter(|s| s.catalog.identified) else {
            return;
        };
        if server.catalog.scans.insert(root, false).is_some() {
            server.catalog.scans.insert(root, true);
            return;
        }
        let children = self
            .state
            .projects()
            .iter()
            .filter(|p| p.parent_id == Some(root) && p.tabs.is_empty())
            .map(|p| (p.id, p.directory.clone()))
            .collect();
        let scan = move |c: &Client| reconcile(c, id.is_local(), (root, path), children);
        let done = move |client: Result<Client, String>| {
            let prune = client.as_ref().map(scan).unwrap_or_default();
            Some(Msg::Scanned(epoch, root, prune))
        };
        out.push(Effect::Files(epoch, Box::new(done)));
    }

    pub(super) fn scanned(
        &mut self,
        epoch: Epoch,
        root: ProjectId,
        prune: Vec<Child>,
        out: &mut Effects,
    ) {
        let Some(again) = self
            .server(epoch)
            .filter(|s| s.ready())
            .and_then(|s| s.catalog.scans.remove(&root))
        else {
            return;
        };
        if again {
            self.scan(root, out);
        } else if self.trees_visible(root) && !prune.is_empty() {
            transact(out, Then::Project(None), move |s| {
                let capacity = s.project_intent_capacity(epoch.server);
                for (id, path) in prune.into_iter().take(capacity) {
                    if s.project(id).is_some_and(|p| {
                        p.server_id == epoch.server
                            && p.parent_id == Some(root)
                            && p.directory == path
                    }) {
                        s.prune_worktree(id)?;
                    }
                }
                Ok(())
            });
        }
    }
}
