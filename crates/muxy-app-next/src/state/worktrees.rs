use super::{Effect, Effects, Epoch, Msg, ProjectId, S, ServerId, Then, transact};
use muxy_app_core::Project;
use muxy_client::{Client, ClientError};
use muxy_protocol::{
    ErrorCode, GitWorktree, OperationId, ServerPath, WorktreeAction, WorktreeIntent,
};
use std::path::PathBuf;

type Child = (ProjectId, PathBuf);

#[derive(Default)]
pub(crate) struct Scan {
    pub(super) found: bool,
    pub(super) prune: Vec<Child>,
}

fn reconcile(
    client: &Client,
    local: bool,
    (root, path): Child,
    mut children: Vec<Child>,
) -> Option<Scan> {
    let list = match client.git_worktrees(root) {
        Ok(list) => list,
        Err(ClientError::Server(_)) => return Some(Scan::default()),
        Err(_) => return None,
    };
    let resolve = |path: PathBuf| {
        let real = local.then(|| muxy_core::files::canonicalize(&path).ok());
        real.flatten().unwrap_or(path)
    };
    let own = resolve(path);
    let mut found = false;
    for tree in &list {
        let other = listed(tree) && resolve(tree.directory.as_path().to_owned()) != own;
        found |= other || tree.locked;
        if !other || tree.registered.is_some() {
            continue;
        }
        let project = ProjectId::new();
        let directory = tree.directory.clone();
        let action = WorktreeAction::Register { project, directory };
        let operation = OperationId::new();
        let request = WorktreeIntent {
            operation,
            action,
            options: None,
        };
        let _ = client.git_add_worktree(root, request);
    }
    children.retain(|(id, dir)| {
        let same = |w: &GitWorktree| w.registered == Some(*id) || w.directory.as_path() == dir;
        if list.iter().any(|w| (listed(w) || w.locked) && same(w)) {
            return false;
        }
        let gone = if local {
            matches!(dir.try_exists(), Ok(false))
        } else {
            let info = client.file_info(*id, ServerPath(vec![]));
            matches!(info,Err(ClientError::Server(e)) if e.code==ErrorCode::BadPath)
        };
        let empty = |p: muxy_protocol::ProjectSessions| p.sessions.is_empty() && p.next.is_none();
        gone && client.project_sessions(*id, None, None).is_ok_and(empty)
    });
    Some(Scan {
        found,
        prune: children,
    })
}

fn listed(w: &GitWorktree) -> bool {
    !w.primary && !w.bare && !w.prunable
}

impl S {
    pub(crate) fn children_of(&self, id: ProjectId) -> impl Iterator<Item = &Project> {
        let projects = self.state.projects();
        projects.iter().filter(move |p| p.parent_id == Some(id))
    }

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
        let Some(epoch) = self.repository(root) else {
            return;
        };
        if !self.trees_visible(root) && !self.sidebar.first_scan.contains(&root) {
            return;
        }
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
            .children_of(root)
            .filter(|p| p.tabs.is_empty())
            .map(|p| (p.id, p.directory.clone()))
            .collect();
        let scan = move |c: &Client| reconcile(c, id.is_local(), (root, path), children);
        let done = move |client: Result<Client, String>| {
            Some(Msg::Scanned(
                epoch,
                root,
                client.as_ref().ok().and_then(scan),
            ))
        };
        out.push(Effect::Files(epoch, Box::new(done)));
    }

    pub(super) fn scanned(
        &mut self,
        epoch: Epoch,
        root: ProjectId,
        scan: Option<Scan>,
        out: &mut Effects,
    ) {
        let Some(again) = self
            .server(epoch)
            .filter(|s| s.ready())
            .and_then(|s| s.catalog.scans.remove(&root))
        else {
            return;
        };
        let mut prune = Vec::new();
        if let Some(scan) = scan {
            if self.sidebar.first_scan.remove(&root)
                && scan.found
                && self.state.project_server(root) == Some(epoch.server)
            {
                let old = Box::new(self.settings.appearance.clone());
                self.settings.appearance.hidden_worktrees.remove(&root);
                out.push(Effect::Appearance(old));
            }
            prune = scan.prune;
        }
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
