use super::{Effect, Effects, S, job, tr};
use crate::state::TimerKey;
use muxy_app_core::extensions::{Extension, Marketplace};
use muxy_desktop_core::extensions::marketplace::{
    self as market, ExtensionDetails, MarketplacePage, Sort,
};
use muxy_desktop_core::extensions::pictures::{self, Size, Source};
use std::collections::{BTreeMap, VecDeque};

#[allow(
    clippy::struct_excessive_bools,
    reason = "Browse UI and independent download, search and update requests"
)]
#[derive(Default)]
pub(in crate::state) struct Store {
    pub page: Option<MarketplacePage>,
    pub detail: Option<ExtensionDetails>,
    pub sort: Sort,
    pub category: Option<&'static str>,
    pub updates: BTreeMap<String, String>,
    pub status: String,
    pub checking: bool,
    pub checked: bool,
    pub busy: bool,
    pub section: usize,
    pub picture: usize,
    pub browse: bool,
    pub sources: bool,
    pub number: u32,
    pub loading: bool,
    pub images: std::collections::HashMap<Source, rune::Pixels>,
    token: u64,
    queue: VecDeque<(String, Marketplace, Option<Extension>)>,
    failed: Vec<String>,
}

impl Store {
    pub(in crate::state) fn clear_detail(&mut self) {
        self.detail = None;
        self.section = 0;
        self.token += 1;
        self.loading = false;
    }
    pub(super) fn pictures(&mut self, keys: Vec<Source>, size: Size, out: &mut Effects) {
        if self.images.len() > 96 {
            self.images.clear();
        }
        let missing: Vec<_> = keys
            .into_iter()
            .filter(|k| size == Size::Full || !self.images.contains_key(k))
            .collect();
        if missing.is_empty() {
            return;
        }
        out.push(job(
            move || {
                missing
                    .into_iter()
                    .filter_map(|key| {
                        let img = pictures::load(&key, size).ok()?;
                        Some((
                            key,
                            rune::Pixels::from_rgba(img.width(), img.height(), img.into_raw()),
                        ))
                    })
                    .collect::<Vec<_>>()
            },
            |s, images, out| {
                s.host.store.images.extend(images);
                out.push(Effect::RedrawShared);
            },
        ));
    }
}
impl S {
    pub(in crate::state) fn check_market(&mut self, out: &mut Effects) {
        if self.host.store.checking {
            return;
        }
        out.push(Effect::Timer(
            TimerKey::Market,
            Some(std::time::Duration::from_secs(21600)),
        ));
        let names: Vec<_> = self
            .extensions
            .extensions
            .keys()
            .filter(|n| !self.extensions.is_unpacked(n))
            .map(|n| (n.clone(), self.extensions.source(n)))
            .collect();
        if names.is_empty() {
            self.host.store.updates.clear();
            self.extension_updates = 0;
            return;
        }
        self.host.store.checking = true;
        out.push(job(
            move || {
                market::refresh();
                let versions = market::versions(&names);
                (names, versions)
            },
            |s, (names, result), out| {
                s.market_result(&names, result, out);
            },
        ));
    }

    pub(in crate::state) fn market_result(
        &mut self,
        names: &[(String, Marketplace)],
        result: Result<BTreeMap<String, String>, String>,
        out: &mut Effects,
    ) {
        self.host.store.checking = false;
        self.host.store.checked = result.is_ok();
        match result {
            Err(e) => {
                self.host.store.status = e;
                out.push(Effect::Timer(
                    TimerKey::Market,
                    Some(std::time::Duration::from_secs(300)),
                ));
            }
            Ok(mut versions) => {
                versions.retain(|name, v| {
                    names.contains(&(name.clone(), self.extensions.source(name)))
                        && !self.extensions.is_unpacked(name)
                        && self
                            .extensions
                            .extensions
                            .get(name)
                            .is_some_and(|e| market::is_update(&e.version, v))
                });
                self.extension_updates = versions.len();
                self.host.store.updates = versions;
                self.host.store.status.clear();
            }
        }
        out.push(Effect::RedrawShared);
    }

    pub(in crate::state) fn browse_market(&mut self, query: String, page: u32, out: &mut Effects) {
        let sources = self.extensions.marketplaces();
        let m = &mut self.host.store;
        m.browse = true;
        m.number = page;
        m.token += 1;
        m.loading = true;
        m.detail = None;
        m.page = None;
        let (token, sort, category) = (m.token, m.sort, m.category);
        out.push(job(
            move || market::list(&sources, &query, page, category, sort),
            move |s, r, out| {
                let m = &mut s.host.store;
                if token != m.token {
                    return;
                }
                m.loading = false;
                match r {
                    Ok(page) => {
                        m.pictures(
                            page.items
                                .iter()
                                .filter_map(|i| i.icon.clone().map(Source::Marketplace))
                                .collect(),
                            Size::Icon,
                            out,
                        );
                        m.pictures(
                            page.items
                                .iter()
                                .filter_map(|i| {
                                    i.screenshots.first().cloned().map(Source::Marketplace)
                                })
                                .collect(),
                            Size::Card,
                            out,
                        );
                        m.page = Some(page);
                        m.status.clear();
                    }
                    Err(e) => m.status = e,
                }
                out.push(Effect::RedrawShared);
            },
        ));
    }

    pub(in crate::state) fn market_detail(
        &mut self,
        name: String,
        source: Marketplace,
        out: &mut Effects,
    ) {
        let m = &mut self.host.store;
        m.token += 1;
        m.loading = true;
        m.picture = 0;
        m.section = 0;
        let token = m.token;
        out.push(job(
            move || market::detail_from(&source, &name),
            move |s, r, out| {
                let m = &mut s.host.store;
                if token != m.token {
                    return;
                }
                m.loading = false;
                match r {
                    Ok(mut details) => {
                        details.screenshots.truncate(6);
                        m.pictures(
                            details
                                .screenshots
                                .iter()
                                .cloned()
                                .map(Source::Marketplace)
                                .collect(),
                            Size::Full,
                            out,
                        );
                        m.detail = Some(details);
                    }
                    Err(e) => m.status = e,
                }
                out.push(Effect::RedrawShared);
            },
        ));
    }

    pub(in crate::state) fn install_market(
        &mut self,
        target: Option<(String, Marketplace)>,
        out: &mut Effects,
    ) {
        let m = &mut self.host.store;
        if m.busy {
            return;
        }
        m.failed.clear();
        m.queue = target.map_or_else(
            || {
                m.updates
                    .keys()
                    .filter_map(|n| {
                        Some((
                            n.clone(),
                            self.extensions.source(n),
                            Some(self.extensions.extensions.get(n)?.clone()),
                        ))
                    })
                    .collect()
            },
            |(name, source)| {
                let expected = self.extensions.extensions.get(&name).cloned();
                VecDeque::from([(name, source, expected)])
            },
        );
        self.next_package(out);
    }

    fn next_package(&mut self, out: &mut Effects) {
        let m = &mut self.host.store;
        let Some((name, source, expected)) = m.queue.pop_front() else {
            m.busy = false;
            m.status = m.failed.join("\n");
            out.push(Effect::RedrawShared);
            return;
        };
        m.busy = true;
        m.status = if expected.is_some() {
            tr!("Updating %@…", &name)
        } else {
            tr!("Installing %@…", &name)
        }
        .into_owned();
        let dir = self.extensions.directory();
        let (n, from) = (name.clone(), source.clone());
        out.push(job(
            move || {
                let details = market::detail_from(&from, &n)?;
                if details.name != n || details.source != from {
                    return Err(
                        tr!("The marketplace answered with a different extension.").into_owned()
                    );
                }
                market::download(&details, &dir)
            },
            move |s, result, out| {
                let result = result
                    .and_then(|stage| s.install_package(&stage, &name, &source, expected.as_ref()));
                if let Err(e) = result {
                    s.host.store.failed.push(format!("{name}: {e}"));
                } else {
                    s.host.store.updates.remove(&name);
                    s.extension_updates = s.host.store.updates.len();
                }
                s.refresh_extensions(out);
                s.next_package(out);
            },
        ));
    }

    pub(in crate::state) fn install_package(
        &mut self,
        stage: &tempfile::TempDir,
        name: &str,
        source: &Marketplace,
        expected: Option<&Extension>,
    ) -> Result<(), String> {
        let r = &self.extensions;
        if !r.has_marketplace(source)
            || r.is_unpacked(name)
            || r.extensions.get(name).map(|e| &e.version) != expected.map(|e| &e.version)
            || expected.is_some() && r.source(name) != *source
        {
            return Err(
                tr!("The extension changed. Check for updates and try again.").into_owned(),
            );
        }
        let dir = r.directory();
        let next = Extension::load(&stage.path().join("package"))?;
        if next.name != name {
            return Err(tr!("incorrect package identity").into_owned());
        }
        if let Some(old) = expected {
            let enabled = r.enabled(name).is_some();
            self.extensions.set_enabled(name, false)?;
            self.stop_scripts(name);
            let result = self
                .host
                .logs
                .flush()
                .and_then(|done| done.recv_blocking().map_err(|e| e.to_string()))
                .and_then(|()| market::update(stage, &dir, old));
            if result.is_ok() {
                self.extensions.reload_one(name)?;
            }
            if enabled
                && (result.is_err()
                    || next
                        .manifest
                        .permissions
                        .is_subset(&old.manifest.permissions))
            {
                self.extensions.set_enabled(name, true)?;
            }
            result
        } else {
            self.grants()?.clear(name)?;
            self.extensions.set_source(name, source)?;
            market::install(stage, &dir, name)?;
            self.extensions
                .extensions
                .insert(name.into(), Extension::load(&dir.join(name))?);
            self.extensions.set_enabled(name, false)
        }
    }
}
