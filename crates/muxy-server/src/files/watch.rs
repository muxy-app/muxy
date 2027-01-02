use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use muxy_protocol::{FileChanges, FilesAction, FilesReply, FilesRequest, Message, ProjectId};
use notify::EventKind;

use crate::watch::{DebouncedWatch, MAX_DELAY, Subscribers, Subscription, Timing};
use crate::{Registry, connection::Connection};

use super::{Result, error, is_git, path, root::Root, wire_path};

const TIMING: Timing = Timing {
    quiet: Duration::from_millis(300),
    max_delay: MAX_DELAY,
};

#[derive(Default)]
pub(crate) struct Subscriptions {
    watches: HashMap<ProjectId, Subscription>,
}

impl Subscriptions {
    pub(crate) fn request(
        &mut self,
        registry: &Registry,
        output: &Arc<Connection>,
        request: &FilesRequest,
    ) -> Result<FilesReply> {
        if request.action == FilesAction::Unwatch {
            self.watches.remove(&request.project);
            return Ok(FilesReply::Done);
        }
        if self.watches.contains_key(&request.project) {
            registry.revive_file_watch(request.project);
            return Ok(FilesReply::Done);
        }
        if self.watches.len() >= 32 {
            return Err(error("Too many file subscriptions"));
        }
        let project = registry.catalog.project(request.project)?;
        let root = Root::open(&path(&project.directory)?)?;
        let project = project.id;
        let subscription = registry
            .files
            .watches
            .subscribe(project, output, |subscribers| {
                watch(&root.path, project, subscribers).map(Some)
            })?
            .ok_or_else(|| error("Nothing to watch"))?;
        self.watches.insert(project, subscription);
        Ok(FilesReply::Done)
    }
}

impl Registry {
    pub(crate) fn revive_file_watch(&self, project: ProjectId) {
        let Ok(descriptor) = self.catalog.project(project) else {
            return;
        };
        let Ok(directory) = path(&descriptor.directory) else {
            return;
        };
        self.files.watches.revive(project, |subscribers| {
            let root = Root::open(&directory)?;
            watch(&root.path, project, subscribers).map(Some)
        });
    }

    pub(crate) fn rebind_file_watches(&self, projects: &[ProjectId]) {
        for &project in projects {
            let Ok(descriptor) = self.catalog.project(project) else {
                continue;
            };
            let Ok(directory) = path(&descriptor.directory) else {
                continue;
            };
            let notice = Message::FilesChanged {
                project,
                changes: FileChanges {
                    paths: Vec::new(),
                    rescan: true,
                },
            };
            self.files.watches.restart(
                project,
                |subscribers| {
                    let root = Root::open(&directory)?;
                    watch(&root.path, project, subscribers).map(Some)
                },
                &notice,
            );
        }
    }
}

fn watch(root: &Path, project: ProjectId, subscribers: Subscribers) -> Result<DebouncedWatch> {
    let directory = root.to_owned();
    DebouncedWatch::new(
        "file-watch",
        TIMING,
        &[root],
        move |pending: &mut FileChanges, event: notify::Result<notify::Event>| {
            match event {
                Ok(event) if matches!(event.kind, EventKind::Access(_)) => return false,
                Ok(event) => {
                    if event.need_rescan() {
                        pending.merge(&FileChanges {
                            paths: Vec::new(),
                            rescan: true,
                        });
                    }
                    for path in &event.paths {
                        let Ok(relative) = path.strip_prefix(&directory) else {
                            continue;
                        };
                        if relative.components().any(|part| is_git(part.as_os_str())) {
                            continue;
                        }
                        let Ok(path) = wire_path(relative) else {
                            continue;
                        };
                        if path.0.len() > muxy_protocol::MAX_PATH {
                            pending.merge(&FileChanges {
                                paths: Vec::new(),
                                rescan: true,
                            });
                        } else {
                            pending.merge(&FileChanges {
                                paths: vec![path],
                                rescan: false,
                            });
                        }
                    }
                }
                Err(_) => pending.merge(&FileChanges {
                    paths: Vec::new(),
                    rescan: true,
                }),
            }
            pending.rescan || !pending.paths.is_empty()
        },
        move |changes: FileChanges| {
            if changes.rescan || !changes.paths.is_empty() {
                subscribers.send(&Message::FilesChanged { project, changes });
            }
        },
    )
}
