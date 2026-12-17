mod extension;
mod keys;
mod snapshot;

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

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use muxy_app_core::{PaneContent, PaneId, browser};
use muxy_ui_next::{
    ContentState, Icon, Kit, TextInput,
    theme::{Colors, Metrics},
    tr,
};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_web_kit::WKWebView;
use polybrowser::{Browser, Engine, NewWindowPolicy, ProfileManager};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::{El, NativeView, TextEdit, Tx, col, row};

use super::{Msg, S, Win, tabs::TabCmd, timers::Clock, window::WindowUi};
use crate::desktop::{Desktop, dispatch};

#[derive(Default)]
pub(crate) struct Pages {
    hosts: HashMap<PaneId, Page>,
    waiting: HashMap<PaneId, (Win, f64)>,
    addresses: HashMap<PaneId, TextEdit>,
}

struct Page {
    monitor: Option<keys::Monitor>,
    preview: snapshot::Preview,
    native: Result<Option<Native>, String>,
    slot: NativeView,
    escape: Rc<Cell<bool>>,
}

struct Native {
    view: Retained<WKWebView>,
    browser: Option<Browser>,
    extension: Option<Retained<extension::Delegate>>,
}

impl Drop for Native {
    fn drop(&mut self) {
        unsafe { self.view.stopLoading() }
        self.view.removeFromSuperview();
    }
}

fn host(slot: &NativeView) -> Result<&NSView, String> {
    let handle = slot.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return Err("Missing AppKit host".into());
    };
    Ok(unsafe { raw.ns_view.cast::<NSView>().as_ref() })
}

fn open_browser(
    d: &Desktop,
    pane: &browser::BrowserPane,
    slot: &NativeView,
) -> Result<Native, String> {
    let profiles = ProfileManager::open_at(d.runner.state_path.with_file_name("browser"))
        .map_err(|e| e.to_string())?;
    let profile = pane
        .profile
        .iter()
        .chain([&d.model.settings.browser.default_profile])
        .find_map(|name| profiles.get(name.parse().ok()?).ok())
        .map_or_else(|| profiles.get_or_create("Default"), Ok)
        .map_err(|e| e.to_string())?;
    let mut builder = Browser::builder()
        .engine(Engine::WebKit)
        .profile(&profile)
        .devtools(true)
        .new_window_policy(NewWindowPolicy::Block)
        .on_navigation(browser::engine_loads);
    if let Some(url) = pane.url.as_deref().filter(|url| browser::engine_loads(url)) {
        builder = builder.url(url);
    }
    let browser = builder
        .build(slot, polybrowser::Rect::default())
        .map_err(|e| e.to_string())?;
    let view = host(slot)?
        .subviews()
        .lastObject()
        .and_then(|v| v.downcast::<WKWebView>().ok())
        .ok_or("Missing browser view")?;
    Ok(Native {
        view,
        browser: Some(browser),
        extension: None,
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

fn mount(d: &mut Desktop, id: PaneId) {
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
    d.pages.hosts.insert(
        id,
        Page {
            monitor: None,
            preview: snapshot::Preview::default(),
            native: Ok(None),
            slot: NativeView::new(),
            escape: Rc::default(),
        },
    );
}

pub(crate) fn attach(d: &mut Desktop, tx: &mut Tx) -> bool {
    if d.pages.waiting.is_empty() {
        return false;
    }
    let win = Win::key(tx.window_key());
    let mut changed = false;
    for (id, (owner, start)) in std::mem::take(&mut d.pages.waiting) {
        let Some(page) = d.pages.hosts.get(&id) else {
            continue;
        };
        if owner != win || !page.slot.in_window() {
            if owner == win {
                tx.wake_after(std::time::Duration::ZERO);
            }
            d.pages.waiting.insert(id, (owner, start));
            continue;
        }
        if let Ok(Some(native)) = &page.native {
            if d.model.active(win) == Some(id)
                && d.model
                    .windows
                    .get(&win)
                    .is_some_and(|ui| !ui.native_covered && !ui.hides_webviews())
                && let Some(window) = native.view.window()
                && window.isKeyWindow()
            {
                if native.view.isHiddenOrHasHiddenAncestor() {
                    if tx.clock() - start < 1.0 {
                        d.pages.waiting.insert(id, (owner, start));
                        tx.wake_after(std::time::Duration::ZERO);
                    }
                } else {
                    window.makeFirstResponder(Some(&native.view));
                }
            }
            continue;
        }
        let slot = &page.slot;
        let native = match d.model.state.pane(id).map(|p| &p.content) {
            Some(PaneContent::Browser(b)) => open_browser(d, b, slot),
            Some(PaneContent::Webview(w)) => extension::open(d, id, w, slot),
            _ => continue,
        };
        if let Ok(native) = &native
            && let Ok(parent) = host(slot)
        {
            native.view.setFrame(parent.bounds());
        }
        if let Some(page) = d.pages.hosts.get_mut(&id) {
            page.native = native.map(Some);
            changed = true;
        }
    }
    changed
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

    pub(super) fn refresh_keys(&mut self, s: &S, runner: &super::effects::Runner) {
        for (&id, page) in &mut self.hosts {
            if let Some(win) = page.monitor.as_ref().map(|m| m.win) {
                page.listen(win, id, s, runner);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn slot(&self, id: PaneId) -> Option<rune::NativeViewId> {
        self.hosts.get(&id).map(|p| p.slot.id())
    }
}

impl Page {
    fn listen(&mut self, win: Win, id: PaneId, s: &S, runner: &super::effects::Runner) {
        if let Ok(Some(native)) = &self.native
            && let Some(handle) = &runner.handle
        {
            self.monitor = keys::Monitor::new(
                win,
                id,
                native.view.clone(),
                native.browser.is_some(),
                crate::commands::keymap::build(&s.settings, &s.terminal.keybindings),
                handle.clone(),
                self.escape.clone(),
            );
        }
    }
}

fn focus(d: &mut Desktop, win: Win, id: PaneId, active: bool, tx: &mut Tx) {
    if active && d.model.active(win) != Some(id) {
        dispatch(d, Msg::Tab(win, TabCmd::Focus(id)), tx);
    }
    if let Some(page) = d.pages.hosts.get_mut(&id) {
        if active {
            page.listen(win, id, &d.model, &d.runner);
        } else {
            page.monitor.take_if(|m| m.win == win);
        }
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
    if let Ok(Some(native)) = &page.native
        && let Some(browser) = &native.browser
        && let Err(error) = browser.load_url(&url)
    {
        dispatch(
            d,
            Msg::EditFailed(super::messages::EditError::Change(error.to_string())),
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
    let Some(page) = d.pages.hosts.get(&id) else {
        return body
            .key(format!("mount-page-{id}"))
            .on_mount(move |d: &mut Desktop, _| mount(d, id));
    };
    if let Err(message) = &page.native {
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

fn surface(d: &Desktop, page: &Page, id: PaneId, win: Win, mut content: El) -> El {
    page.escape.set(d.model.gesture.is_some());
    let ui = d.model.windows.get(&win);
    if ui.is_some_and(WindowUi::hides_webviews) {
        content = page.preview.surface(id);
    } else if matches!(page.native, Ok(None))
        && matches!(d.runner.clock, Clock::Running(_))
        && !rune::is_headless()
    {
        content = content
            .key(format!("attach-page-{id}"))
            .native_view(&page.slot)
            .on_mount(move |d: &mut Desktop, tx: &mut Tx| {
                d.pages.waiting.insert(id, (win, tx.clock()));
                tx.wake_after(std::time::Duration::ZERO);
            })
            .on_unmount(move |d: &mut Desktop, _| {
                if d.pages.waiting.get(&id).is_some_and(|&(w, _)| w == win) {
                    d.pages.waiting.remove(&id);
                }
            });
    } else {
        content = content
            .native_view(&page.slot)
            .on_mount(move |d: &mut Desktop, tx: &mut Tx| {
                if d.model.windows.get(&win).and_then(WindowUi::focused_pane) == Some(id) {
                    tx.focus(format!("pane-{id}"), false);
                    if !rune::is_headless() && matches!(d.runner.clock, Clock::Running(_)) {
                        d.pages.waiting.insert(id, (win, tx.clock()));
                        tx.wake_after(std::time::Duration::ZERO);
                    }
                }
            })
            .on_focus_change(move |d, on, tx| focus(d, win, id, on, tx))
            .on_unmount(move |d: &mut Desktop, tx| {
                if d.pages.waiting.get(&id).is_some_and(|&(w, _)| w == win) {
                    d.pages.waiting.remove(&id);
                }
                focus(d, win, id, false, tx);
            });
        if ui.is_some_and(|ui| ui.native_covered) {
            content = content.inert();
        }
    }
    content
}
