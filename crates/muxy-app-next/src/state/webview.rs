#[cfg(target_os = "linux")]
mod linux;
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

use std::collections::HashMap;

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
    #[cfg(target_os = "macos")]
    waiting: HashMap<PaneId, (Win, f64)>,
    addresses: HashMap<PaneId, TextEdit>,
}

fn profile(d: &Desktop, pane: &browser::BrowserPane) -> Result<polybrowser::Profile, String> {
    let profiles =
        polybrowser::ProfileManager::open_at(d.runner.state_path.with_file_name("browser"))
            .map_err(|e| e.to_string())?;
    pane.profile
        .iter()
        .chain([&d.model.settings.browser.default_profile])
        .find_map(|name| profiles.get(name.parse().ok()?).ok())
        .map_or_else(|| profiles.get_or_create("Default"), Ok)
        .map_err(|e| e.to_string())
}

fn source(
    d: &Desktop,
    descriptor: &muxy_app_core::webview::WebviewDescriptor,
) -> Result<assets::Source, String> {
    let ext = d
        .model
        .extensions
        .enabled(&descriptor.owner)
        .ok_or("Extension not loaded")?;
    let tab = ext
        .manifest
        .tab_type(&descriptor.kind)
        .ok_or("Unknown tab type")?;
    Ok(assets::Source {
        owner: descriptor.owner.clone(),
        entry: tab.entry.clone(),
        directory: ext.directory.clone(),
    })
}

fn available(s: &S, id: PaneId) -> bool {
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
    let Some(pane) = d.model.state.pane(id) else {
        return;
    };
    if let PaneContent::Browser(b) = &pane.content {
        d.pages
            .addresses
            .insert(id, TextEdit::new(b.url.as_deref().unwrap_or_default()));
    }
    d.pages.hosts.insert(id, Page::new(d, id, background));
}

impl Pages {
    pub(crate) fn overlays(
        &self,
        s: &S,
        win: Win,
        stack: &mut muxy_ui_next::OverlayStack<Desktop>,
    ) {
        if !self.hosts.is_empty()
            && s.visible_panes().into_iter().any(|id| {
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
            })
        {
            stack.over_native_views(|d, tx, covered| {
                if let Some(ui) = d.model.windows.get_mut(&Win::key(tx.window_key())) {
                    ui.native_covered = covered;
                }
            });
        }
    }

    pub(super) fn prune(&mut self, s: &S) {
        self.hosts.retain(|&id, _| available(s, id));
        self.addresses.retain(|id, _| self.hosts.contains_key(id));
    }
}

fn submit(d: &mut Desktop, id: PaneId, tx: &mut Tx) {
    let Some(address) = d.pages.addresses.get_mut(&id) else {
        return;
    };
    let Some(url) = browser::resolve_input(&address.text, d.model.settings.browser.search_engine)
        .filter(|url| browser::engine_loads(url))
    else {
        return;
    };
    let Some(page) = d.pages.hosts.get(&id) else {
        return;
    };
    if let Err(error) = page.load(&url) {
        dispatch(
            d,
            Msg::EditFailed(super::messages::EditError::Change(error)),
            tx,
        );
        return;
    }
    *address = TextEdit::new(&url);
    tx.focus(format!("pane-{id}"), false);
    dispatch(
        d,
        super::messages::change(move |_, out| {
            super::transact(out, super::Then::Changed, move |s| {
                s.set_browser_url(id, Some(url)).map(drop)
            });
        }),
        tx,
    );
}

pub(crate) fn pane(d: &Desktop, win: Win, id: PaneId, mut content: El, k: &Kit) -> El {
    let mut body = col().w_full().h_full().fill(k.c.bg_base);
    if !available(&d.model, id) {
        let (title, reason) = match d.model.state.pane(id).map(|p| &p.content) {
            Some(PaneContent::Webview(w)) => (
                tr!("Extension %@ is not loaded", &w.owner),
                tr!("Tab type: %@", &w.kind),
            ),
            _ => (
                tr!("Browser"),
                tr!(
                    "The built-in browser is off. Browser tabs and browser commands are disabled, and terminal links open in your system browser."
                ),
            ),
        };
        return content.child(ContentState::Empty(Icon::Globe).build(k, title, reason, None));
    }
    let background = k.c.bg_base;
    let Some(page) = d.pages.hosts.get(&id) else {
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
    if let Some(edit) = d.pages.addresses.get(&id) {
        let m = k.ext::<Metrics>();
        let field = TextInput::new(format!("address-{id}"), edit, move |d: &mut Desktop| {
            d.pages
                .addresses
                .entry(id)
                .or_insert_with(|| TextEdit::new(""))
        })
        .label(tr!("Search or enter address"))
        .placeholder(tr!("Search or enter address"))
        .on_submit(move |d, tx| submit(d, id, tx))
        .build(k);
        body = body
            .key_context("Browser")
            .child(
                row()
                    .w_full()
                    .h(m.control_large() + m.space_4())
                    .px(m.space_6())
                    .items_center()
                    .fill(k.ext::<Colors>().surface)
                    .border_sides([0., 0., m.stroke(), 0.], k.c.border_base)
                    .child(field.grow(1.0).min_w(0.0)),
            )
            .child(rune::el().h(m.space_2()));
    }
    content = surface(d, page, id, win, content);
    body.child(content.min_h(0.0).flex_basis(0.0).grow(1.0))
}
