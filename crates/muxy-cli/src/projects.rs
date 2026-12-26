use std::collections::{BTreeMap, BTreeSet};

use muxy_protocol::{CatalogPage, ProjectDescriptor, ProjectId, ServerPath, SessionInfo};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry<'a> {
    pub project: &'a ProjectDescriptor,
    pub worktree: bool,
    pub last: bool,
}

pub(crate) fn tree(catalog: &CatalogPage, active: Option<ProjectId>) -> Vec<Entry<'_>> {
    let tops: BTreeSet<ProjectId> = catalog
        .projects
        .iter()
        .filter(|project| project.parent_id.is_none())
        .map(|project| project.id)
        .collect();
    let mut roots = Vec::new();
    let mut children: BTreeMap<ProjectId, Vec<&ProjectDescriptor>> = BTreeMap::new();
    let listed = |project: &&ProjectDescriptor| !project.hidden || Some(project.id) == active;
    for project in catalog.projects.iter().filter(listed) {
        match project.parent_id.filter(|parent| tops.contains(parent)) {
            Some(parent) => children.entry(parent).or_default().push(project),
            None => roots.push(project),
        }
    }
    let mut entries = Vec::with_capacity(catalog.projects.len());
    for root in roots {
        entries.push(Entry {
            project: root,
            worktree: false,
            last: false,
        });
        let children = children.remove(&root.id).unwrap_or_default();
        let count = children.len();
        entries.extend(
            children
                .into_iter()
                .enumerate()
                .map(|(index, project)| Entry {
                    project,
                    worktree: true,
                    last: index + 1 == count,
                }),
        );
    }
    entries
}

pub(crate) fn hidden_terminals(
    catalog: &CatalogPage,
    live: &[SessionInfo],
) -> BTreeMap<ProjectId, usize> {
    let mut counts = BTreeMap::new();
    for project in catalog.projects.iter().filter(|project| project.hidden) {
        let running = live
            .iter()
            .filter(|session| session.project == project.id)
            .count();
        if let Some(parent) = project.parent_id.filter(|_| running > 0) {
            *counts.entry(parent).or_default() += running;
        }
    }
    counts
}

pub(crate) fn cycle(catalog: &CatalogPage, current: ProjectId, forward: bool) -> Option<ProjectId> {
    let entries = tree(catalog, Some(current));
    let count = entries.len();
    let index = entries
        .iter()
        .position(|entry| entry.project.id == current)?;
    let next = if forward {
        (index + 1) % count
    } else {
        (index + count - 1) % count
    };
    Some(entries[next].project.id)
}

pub(crate) fn display_path(catalog: &CatalogPage, directory: &ServerPath) -> String {
    let home = Some(catalog.home_directory.0.as_slice()).filter(|home| home.len() > 1);
    let path = directory.0.as_slice();
    let shortened = match home.and_then(|home| path.strip_prefix(home)) {
        Some([]) => "~".to_owned(),
        Some(rest) if rest.starts_with(b"/") || rest.starts_with(b"\\") => {
            format!("~{}", String::from_utf8_lossy(rest))
        }
        _ => String::from_utf8_lossy(path).into_owned(),
    };
    crate::ui::clean(&shortened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxy_protocol::ServerIdentity;

    fn catalog(home: &str) -> CatalogPage {
        CatalogPage {
            server: ServerIdentity::new(),
            home_directory: ServerPath(home.into()),
            revision: 0,
            next: None,
            projects: Vec::new(),
        }
    }

    fn project(parent: Option<ProjectId>, hidden: bool) -> ProjectDescriptor {
        ProjectDescriptor {
            id: ProjectId::new(),
            home: false,
            name: "app".into(),
            directory: ServerPath(b"/code/app".to_vec()),
            icon: None,
            logo: None,
            color: "#808080".into(),
            kind: None,
            parent_id: parent,
            hidden,
        }
    }

    #[test]
    fn a_hidden_worktree_is_skipped_unless_open_but_its_terminals_are_counted() {
        let root = project(None, false);
        let hidden = project(Some(root.id), true);
        let shown = project(Some(root.id), false);
        let mut catalog = catalog("/home/me");
        catalog.projects = vec![root.clone(), hidden.clone(), shown.clone()];
        let listed = |active| {
            tree(&catalog, Some(active))
                .iter()
                .map(|entry| entry.project.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(root.id), [root.id, shown.id]);
        assert_eq!(listed(hidden.id), [root.id, hidden.id, shown.id]);
        assert_eq!(cycle(&catalog, root.id, true), Some(shown.id));
        assert_eq!(cycle(&catalog, hidden.id, true), Some(shown.id));

        let live = [hidden.id, hidden.id, shown.id].map(|project| SessionInfo {
            id: muxy_protocol::SessionId::new(1).expect("session"),
            project,
            directory: ServerPath(b"/code/app".to_vec()),
        });
        assert_eq!(
            hidden_terminals(&catalog, &live),
            BTreeMap::from([(root.id, 2)])
        );
        assert_eq!(hidden_terminals(&catalog, &live[2..]), BTreeMap::new());
    }

    #[test]
    fn the_home_folder_is_shortened_on_unix_and_windows_servers() {
        let shown = |home: &str, path: &str| display_path(&catalog(home), &ServerPath(path.into()));
        assert_eq!(shown("/home/me", "/home/me/src"), "~/src");
        assert_eq!(shown("/home/me", "/home/meow"), "/home/meow");
        assert_eq!(shown(r"C:\Users\me", r"C:\Users\me\src"), r"~\src");
        assert_eq!(shown(r"C:\Users\me", r"C:\Users\me"), "~");
        assert_eq!(shown(r"C:\Users\me", r"C:\Users\meow"), r"C:\Users\meow");
    }
}
