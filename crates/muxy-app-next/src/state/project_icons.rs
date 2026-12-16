use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};

use muxy_app_core::{ProjectId, ProjectStatus, ServerId};
use muxy_desktop_core::project_icon::{Source, discover};
use rune::Pixels;

use super::{Effect, Effects, Epoch, Msg, S, TimerKey};

#[derive(Default)]
pub(super) struct Icons {
    entries: HashMap<ProjectId, Entry>,
    retry: HashMap<ServerId, u64>,
    next: u64,
    pub revision: u64,
}

struct Entry {
    directory: PathBuf,
    epoch: Epoch,
    revision: u64,
    logo: Option<Arc<[u8]>>,
    request: u64,
    image: Option<Pixels>,
}

type Images = Vec<(ProjectId, Option<Pixels>)>;

fn read(source: &Source) -> Option<Pixels> {
    let image = discover(source)?;
    Some(Pixels::from_rgba(
        image.width(),
        image.height(),
        image.into_raw(),
    ))
}

impl S {
    pub(crate) fn project_image(&self, id: ProjectId) -> Option<&Pixels> {
        self.icons.entries.get(&id)?.image.as_ref()
    }

    pub(super) fn sync_icons(&mut self, out: &mut Effects) {
        let icons = &mut self.icons;
        icons.entries.retain(|id, entry| {
            self.state.project(*id).is_some_and(|p| {
                p.status() == ProjectStatus::Available
                    && p.server_id == entry.epoch.server
                    && p.directory == entry.directory
                    && p.logo == entry.logo
                    && (p.icon.is_none() || p.logo.is_some())
            })
        });
        let mut remote = HashMap::<ServerId, Vec<ProjectId>>::new();
        let mut local = Vec::new();
        icons.next += 1;
        let request = icons.next;
        for p in self.state.projects() {
            if p.status() != ProjectStatus::Available || (p.icon.is_some() && p.logo.is_none()) {
                continue;
            }
            let id = p.server_id;
            let Some(server) = self.servers.get(&id) else {
                continue;
            };
            let epoch = server.epoch(id);
            let revision = if id.is_local() && p.logo.is_none() {
                icons.revision
            } else {
                0
            };
            if icons
                .entries
                .get(&p.id)
                .is_some_and(|e| e.epoch == epoch && e.revision == revision)
            {
                continue;
            }
            if id.is_local() || p.logo.is_some() {
                local.push((p.id, p.directory.clone(), p.logo.clone()));
            } else if server.ready()
                && server.catalog.identified
                && server.catalog.restore.is_none()
                && !self.state.project_creation_pending(p.id)
                && icons.retry.get(&id) != Some(&epoch.generation)
            {
                remote.entry(id).or_default().push(p.id);
            } else {
                continue;
            }
            let image = icons.entries.remove(&p.id).and_then(|e| e.image);
            icons.entries.insert(
                p.id,
                Entry {
                    directory: p.directory.clone(),
                    epoch,
                    revision,
                    logo: p.logo.clone(),
                    request,
                    image,
                },
            );
        }
        if !local.is_empty() {
            out.push(Effect::Background(Box::new(move || {
                let images = local
                    .into_iter()
                    .map(|(id, path, logo)| {
                        let image = match logo {
                            Some(bytes) => rune::image::png_rgba_bytes(&bytes)
                                .map(|(w, h, data)| Pixels::from_rgba(w, h, data)),
                            None => read(&Source::Local(path)),
                        };
                        (id, image)
                    })
                    .collect();
                Msg::Icons(request, Ok(images))
            })));
        }
        for (server, ids) in remote {
            let epoch = self.servers[&server].epoch(server);
            out.push(Effect::Files(
                epoch,
                Box::new(move |client| {
                    let images = client.map(|c| {
                        ids.into_iter()
                            .map(|id| (id, read(&Source::Remote(c.clone(), id))))
                            .collect()
                    });
                    Some(Msg::Icons(request, images.map_err(|_| epoch)))
                }),
            ));
        }
    }

    pub(super) fn icons_loaded(
        &mut self,
        request: u64,
        result: Result<Images, Epoch>,
        out: &mut Effects,
    ) {
        match result {
            Ok(images) => {
                for (id, image) in images {
                    if let Some(entry) = self
                        .icons
                        .entries
                        .get_mut(&id)
                        .filter(|e| e.request == request)
                    {
                        if entry.image.is_some() || image.is_some() {
                            out.push(Effect::RedrawShared);
                        }
                        entry.image = image;
                    }
                }
            }
            Err(epoch) if self.server(epoch).is_some() => {
                self.icons
                    .entries
                    .retain(|_, e| e.request != request || e.epoch != epoch);
                self.icons.retry.insert(epoch.server, epoch.generation);
                out.push(Effect::Timer(
                    TimerKey::Icons(epoch.server),
                    Some(Duration::from_secs(30)),
                ));
            }
            Err(_) => {}
        }
    }

    pub(super) fn retry_icons(&mut self, server: ServerId, out: &mut Effects) {
        self.icons.retry.remove(&server);
        self.sync_icons(out);
    }
}
