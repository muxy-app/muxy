#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::engine::site_data;
#[cfg(target_os = "linux")]
use linux::{Page, surface};
#[cfg(any(test, target_os = "linux"))]
mod frames;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::attach;
#[cfg(target_os = "macos")]
use macos::{Page, surface};

#[allow(
    unreachable_pub,
    reason = "The shared asset resolver is public in muxy-ui"
)]
#[path = "../../../muxy-ui/src/webview/assets.rs"]
mod assets;
#[allow(
    dead_code,
    reason = "The shared policy also covers extension script messages"
)]
#[path = "../../../muxy-ui/src/webview/rules.rs"]
mod rules;

pub(super) mod automation;
pub(in crate::state) mod bridge;
mod toolbar;
use super::{Then, messages::change, transact};
use muxy_core::shortcuts::ShortcutId as Id;
use polybrowser::BrowserEvent;
use std::collections::HashMap;
use toolbar::Controls;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Key(Id),
    Load,
    Stop,
}

use super::{Msg, S, Win, window::WindowUi};
use crate::desktop::{Desktop, dispatch};
use muxy_app_core::{PaneContent, PaneId, browser};
use muxy_ui_next::{
    ContentState, Icon, Kit, TextInput,
    theme::{Colors, Metrics},
    tr,
};
use rune::{El, TextEdit, Tx, col, row};

#[derive(Default)]
pub(crate) struct Pages {
    hosts: HashMap<PaneId, Page>,
    extension_theme: Option<(String, bool, f32)>,
    #[cfg(target_os = "linux")]
    pub(super) retiring: std::collections::HashSet<String>,
    #[cfg(target_os = "macos")]
    waiting: HashMap<PaneId, (Win, f64)>,
    controls: HashMap<PaneId, Controls>,
    pub(in crate::state) documents: HashMap<PaneId, bridge::Document>,
}

fn profile(d: &Desktop, pane: &browser::BrowserPane) -> Result<polybrowser::Profile, String> {
    d.model
        .profile(pane.profile.as_deref())
        .or_else(|_| d.model.profile(None))
}

fn source(
    d: &Desktop,
    id: PaneId,
    descriptor: &muxy_app_core::webview::WebviewDescriptor,
) -> Result<assets::Source, String> {
    let ext = d
        .model
        .extensions
        .enabled(&descriptor.owner)
        .ok_or_else(|| tr!("Extension not loaded").into_owned())?;
    let entry = if let Some(view) = d.model.host.views.get(&id) {
        view.entry.clone()
    } else {
        ext.manifest
            .tab_type(&descriptor.kind)
            .ok_or_else(|| tr!("Unknown tab type").into_owned())?
            .entry
            .clone()
    };
    Ok(assets::Source {
        owner: descriptor.owner.clone(),
        entry,
        directory: ext.directory.clone(),
    })
}

fn available(s: &S, id: PaneId) -> bool {
    if s.host.views.contains_key(&id) {
        return true;
    }
    match s.state.pane(id).map(|p| &p.content) {
        Some(PaneContent::Browser(_)) => s.browser_enabled(),
        Some(PaneContent::Webview(w)) => s
            .extensions
            .enabled(&w.owner)
            .is_some_and(|ext| ext.manifest.tab_type(&w.kind).is_some()),
        _ => false,
    }
}

fn mount(d: &mut Desktop, id: PaneId, background: rune::Color) {
    if d.pages.hosts.contains_key(&id) || !available(&d.model, id) {
        return;
    }
    if let Some(b) = d.model.state.browser(id) {
        #[cfg(target_os = "linux")]
        if b.profile
            .as_ref()
            .is_some_and(|p| d.pages.retiring.contains(p))
        {
            return;
        }
        let controls = Controls::new(d, b);
        d.pages.controls.insert(id, controls);
    }
    if let Some(w) = d.model.extension_descriptor(id) {
        d.pages.documents.insert(
            id,
            bridge::Document::new(
                &w.owner,
                d.model
                    .host
                    .generations
                    .get(&w.owner)
                    .copied()
                    .unwrap_or_default(),
            ),
        );
    }
    d.pages.hosts.insert(id, Page::new(d, id, background));
}

impl Pages {
    pub(super) fn close_profile(&mut self, pid: polybrowser::ProfileId) {
        self.controls.retain(|id, c| {
            if c.profile.as_ref().is_some_and(|p| p.id() == pid) {
                self.hosts.remove(id);
                #[cfg(target_os = "macos")]
                self.waiting.remove(id);
                return false;
            }
            true
        });
    }

    pub(crate) fn overlays(
        &self,
        s: &S,
        win: Win,
        stack: &mut muxy_ui_next::OverlayStack<Desktop>,
    ) {
        if !self.hosts.is_empty()
            && (!s.host.views.is_empty()
                || s.visible_panes().into_iter().any(|id| {
                    self.hosts.contains_key(&id)
                        && s.state
                            .pane_window(id)
                            .filter(|&w| {
                                s.state
                                    .tab_window(w)
                                    .is_some_and(|(_, _, window)| !window.is_floating())
                            })
                            .map_or(Win::Main, Win::Tab)
                            == win
                }))
        {
            stack.over_native_views(|d, tx, covered| {
                if let Some(ui) = d.model.windows.get_mut(&Win::key(tx.window_key())) {
                    ui.native_covered = covered;
                }
            });
        }
    }

    pub(super) fn prune(&mut self, s: &S) {
        self.hosts.retain(|&id, _| {
            available(s, id)
                && self.documents.get(&id).is_none_or(|doc| {
                    s.host
                        .generations
                        .get(&doc.owner)
                        .copied()
                        .unwrap_or_default()
                        == doc.generation
                })
        });
        self.documents.retain(|id, _| self.hosts.contains_key(id));
        if self.documents.is_empty() {
            self.extension_theme = None;
        } else {
            let dark = s.system_dark.unwrap_or_default();
            let name = s.theme(Win::Main, dark);
            let scale = s.settings.appearance.interface_size.multiplier();
            if self
                .extension_theme
                .as_ref()
                .is_none_or(|(n, d, m)| n != name || *d != dark || m.to_bits() != scale.to_bits())
            {
                self.extension_theme = Some((name.into(), dark, scale));
                let js = format!("globalThis.__muxyApplyTheme?.({});", bridge::theme(s));
                for &id in self.documents.keys() {
                    self.evaluate_extension(id, &js);
                }
            }
        }
        self.controls.retain(|id, c| {
            if !self.hosts.contains_key(id) {
                return false;
            }
            if s.state.browser(*id).is_some_and(|b| b.profile != c.saved) {
                self.hosts.remove(id);
                return false;
            }
            true
        });
    }
}

pub(crate) fn pane(d: &Desktop, win: Win, id: PaneId, mut content: El, k: &Kit) -> El {
    let transparent = d
        .model
        .host
        .views
        .get(&id)
        .is_some_and(super::extensions::surfaces::Surface::transparent);
    let mut body = col().w_full().h_full();
    if !transparent {
        body = body.fill(k.c.bg_base);
    }
    if !available(&d.model, id) {
        let (title, reason) = match d.model.state.pane(id).map(|p| &p.content) {
            Some(PaneContent::Webview(w)) => (
                tr!("Extension %@ is not loaded", &w.owner),
                tr!("Tab type: %@", &w.kind),
            ),
            _ => (
                tr!("Built-in browser is disabled"),
                tr!("Enable it in Settings → Browser."),
            ),
        };
        return content.child(ContentState::Empty(Icon::Globe).build(k, title, reason, None));
    }
    let background = if transparent {
        k.c.bg_base.alpha(0.)
    } else {
        k.c.bg_base
    };
    let Some(page) = d.pages.hosts.get(&id) else {
        #[cfg(target_os = "linux")]
        if d.model
            .state
            .browser(id)
            .and_then(|b| b.profile.as_ref())
            .is_some_and(|p| d.pages.retiring.contains(p))
        {
            return body;
        }
        return body
            .key(format!("mount-page-{id}"))
            .on_mount(move |d: &mut Desktop, _| mount(d, id, background));
    };
    if let Some(message) = page.error() {
        return content.child(ContentState::Empty(Icon::Globe).build(
            k,
            tr!("This page can't be opened"),
            message,
            None,
        ));
    }
    let controls = d.pages.controls.get(&id);
    if let Some(c) = controls {
        body = toolbar::build(body, d, id, c, k);
    }
    content = surface(d, page, id, win, content);
    let body = body.child(content.min_h(0.0).flex_basis(0.0).grow(1.0));
    if let Some(c) = controls {
        return toolbar::cover(body, d, id, c, k);
    }
    body
}

fn url_for(s: &S, id: PaneId) -> &str {
    s.state
        .browser(id)
        .and_then(|b| b.url.as_deref())
        .unwrap_or_default()
}

fn save(d: &mut Desktop, id: PaneId, url: String, tx: &mut Tx) {
    if url_for(&d.model, id) != url {
        dispatch(
            d,
            change(move |_, out| {
                transact(out, Then::Changed, move |s| {
                    s.set_browser_url(id, Some(url)).map(drop)
                });
            }),
            tx,
        );
    }
}

fn current(d: &Desktop, id: PaneId, token: u64) -> bool {
    d.pages.controls.get(&id).is_some_and(|c| c.token == token)
}

fn external_link(d: &mut Desktop, tx: &mut Tx, url: &str) {
    if let Ok(link) = url::Url::parse(url)
        && !browser::engine_loads(link.as_str())
        && !matches!(link.scheme(), "file" | "javascript")
    {
        toolbar::launch(d, tx, link.into(), None);
    }
}

fn event(d: &mut Desktop, id: PaneId, token: u64, event: BrowserEvent, tx: &mut Tx) {
    use BrowserEvent as E;
    let Some(c) = d.pages.controls.get_mut(&id).filter(|c| c.token == token) else {
        return;
    };
    let info = d.model.browsers.entry(id).or_default();
    match event {
        E::LoadStarted { .. } => {
            info.title.clear();
            info.icon = None;
            c.loads += 1;
            c.progress = 0.;
            c.loading = true;
            c.error = None;
            c.picking = false;
        }
        E::LoadFinished { .. } => {
            c.loading = false;
            c.progress = 1.;
        }
        E::LoadFailed { url, error } => {
            c.loading = false;
            c.error = Some((url, error));
        }
        E::ProgressChanged { progress } => {
            c.loading |= progress > 0. && progress < 1.;
            c.progress = progress;
        }
        E::UrlChanged { url } => {
            let url = if browser::is_blank(&url) {
                String::new()
            } else {
                url
            };
            if !c.editing {
                c.address = TextEdit::new(&url);
            }
            save(d, id, url, tx);
        }
        E::TitleChanged { title } => {
            info.title = title;
            if d.model.active(Win::Main) == Some(id) {
                tx.set_title(d.model.window_title());
            }
        }
        E::NavigationStateChanged {
            can_go_back,
            can_go_forward,
        } => info.history = [can_go_back, can_go_forward],
        E::NewWindowRequested { url } if browser::engine_loads(&url) => {
            let Some(p) = d.model.state.pane_project(id).map(|p| p.id) else {
                return;
            };
            let pane = browser::BrowserPane::new(
                Some(url),
                c.profile.as_ref().map(|p| p.id().to_string()),
            );
            dispatch(
                d,
                change(move |_, out| {
                    out.push(super::Effect::edit(move |s| {
                        let (_, new) = s.open_browser(p, pane, true)?;
                        Ok(Then::Browser(new, false, true))
                    }));
                }),
                tx,
            );
        }
        E::CloseRequested if info.child => dispatch(
            d,
            change(move |_, out| transact(out, Then::Changed, move |s| s.close_pane(id))),
            tx,
        ),
        E::ExternalLinkRequested { url }
            if c.clicked.is_some_and(|when| when.elapsed().as_secs() < 2) =>
        {
            external_link(d, tx, &url);
        }
        E::FaviconChanged { url } => {
            let loads = c.loads;
            if let Some(result) = muxy_desktop_core::favicon::submit(url)
                && let Some(h) = d.runner.handle.clone()
            {
                std::thread::spawn(move || {
                    if let Ok(Some(image)) = result.recv_blocking() {
                        h.update(move |d, _| {
                            if current(d, id, token) && d.pages.controls[&id].loads == loads {
                                d.model.browsers.entry(id).or_default().icon =
                                    Some(rune::Pixels::from_rgba(
                                        image.width(),
                                        image.height(),
                                        image.into_raw(),
                                    ));
                            }
                        });
                    }
                });
            }
        }
        _ => {}
    }
}

pub(super) fn perform(d: &mut Desktop, id: PaneId, action: Action, tx: &mut Tx) {
    let Some(c) = d.pages.controls.get_mut(&id) else {
        return;
    };
    let Some(page) = d.pages.hosts.get(&id) else {
        return;
    };
    let url = url_for(&d.model, id);
    let result = match action {
        Action::Load => {
            c.address = TextEdit::new(url);
            page.load(if url.is_empty() { browser::BLANK } else { url })
        }
        Action::Stop => {
            c.loading = false;
            page.action(None, c.zoom)
        }
        Action::Key(Id::BrowserReload) if c.error.is_some() => {
            let Some((failed, _)) = c.error.take() else {
                return;
            };
            page.load(&failed)
        }
        Action::Key(key) => {
            match key {
                Id::BrowserFocusAddress => return toolbar::focus(d, tx, id),
                Id::BrowserZoomIn => c.zoom = browser::zoom_in(c.zoom),
                Id::BrowserZoomOut => c.zoom = browser::zoom_out(c.zoom),
                Id::BrowserZoomReset => c.zoom = 1.,
                Id::BrowserCopyUrl => {
                    if !url.is_empty() {
                        tx.copy(url.to_string());
                    }
                    return;
                }
                Id::BrowserOpenExternally => {
                    if !url.is_empty() {
                        let _ = tx.open_url(url);
                    }
                    return;
                }
                Id::Find => {
                    c.finding = true;
                    tx.focus_when_shown(format!("find-page-{id}"), false);
                    return;
                }
                Id::FindNext | Id::FindPrevious => {
                    return toolbar::find(
                        d,
                        id,
                        muxy_ui_next::FindEvent::Step(key == Id::FindPrevious),
                        tx,
                    );
                }
                _ => {}
            }
            page.action(Some(key), c.zoom)
        }
    };
    if let Err(e) = result {
        dispatch(d, Msg::EditFailed(super::EditError::Change(e)), tx);
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(in crate::state) fn simulate(d: &mut Desktop, id: PaneId, e: BrowserEvent) {
    event(d, id, d.pages.controls[&id].token, e, &mut Tx::default());
}

impl Pages {
    pub(in crate::state) fn evaluate_extension(&self, id: PaneId, js: &str) {
        if let Some(p) = self.hosts.get(&id)
            && self.documents.contains_key(&id)
        {
            p.evaluate(js);
        }
    }
    pub(in crate::state) fn broadcast(&self, s: &S, owner: &str, js: &str) {
        for (&id, p) in &self.hosts {
            if s.extension_descriptor(id).is_some_and(|w| w.owner == owner) {
                p.evaluate(js);
            }
        }
    }
}
