mod extension;
mod keys;
mod snapshot;

use super::{
    Desktop, Pages, PaneContent, PaneId, S, Win, WindowUi, assets, browser, dispatch, rules,
};
use crate::state::{Msg, effects::Runner, tabs::TabCmd, timers::Clock};
use objc2::{MainThreadOnly, rc::Retained};
use objc2_app_kit::{NSApplication, NSView};
use objc2_web_kit::WKWebView;
use polybrowser::{Browser, Engine, NewWindowPolicy};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::{El, NativeView, Tx};
use std::cell::Cell;
use std::rc::Rc;

pub(super) struct Page {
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
    id: PaneId,
    pane: &browser::BrowserPane,
    slot: &NativeView,
) -> Result<Native, String> {
    let profile = super::profile(d, pane)?;
    let handle = d.runner.handle.clone().ok_or("Missing app handle")?;
    let token = d.pages.controls[&id].token;
    let mut builder = Browser::builder()
        .on_event(move |event| handle.update(move |d, tx| super::event(d, id, token, event, tx)))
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

impl Page {
    pub(super) fn new(_: &Desktop, _: PaneId, _: rune::Color) -> Self {
        Self {
            monitor: None,
            preview: snapshot::Preview::default(),
            native: Ok(None),
            slot: NativeView::new(),
            escape: Rc::default(),
        }
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.native.as_ref().err().map(String::as_str)
    }

    pub(super) fn load(&self, url: &str) -> Result<(), String> {
        if let Ok(Some(native)) = &self.native
            && let Some(browser) = &native.browser
        {
            browser.load_url(url).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

pub(super) fn prepare(d: &mut Desktop, id: PaneId) -> Result<(), String> {
    if !rune::is_headless()
        && matches!(d.runner.clock, Clock::Running(_))
        && let Some(page) = d.pages.hosts.get(&id)
        && matches!(page.native, Ok(None))
    {
        let slot = page.slot.clone();
        let parent = host(&slot)?;
        let temporary = if slot.in_window() {
            None
        } else {
            let app = NSApplication::sharedApplication(parent.mtm());
            let window = app
                .mainWindow()
                .or_else(|| app.keyWindow())
                .ok_or("No browser window")?;
            let content = window.contentView().ok_or("Missing window content")?;
            let clip = unsafe { parent.superview() }
                .filter(|v| v.isHidden())
                .ok_or("Missing hidden browser host")?;
            parent.setFrameSize(content.bounds().size);
            content.addSubview(&clip);
            Some(clip)
        };
        if slot.in_window() {
            initialize(d, id);
        }
        if let Some(clip) = temporary {
            clip.removeFromSuperview();
        }
    }
    Ok(())
}

fn initialize(d: &mut Desktop, id: PaneId) {
    let slot = &d.pages.hosts[&id].slot;
    let native = match d.model.state.pane(id).map(|p| &p.content) {
        Some(PaneContent::Browser(b)) => open_browser(d, id, b, slot),
        Some(PaneContent::Webview(w)) => extension::open(d, id, w, slot),
        _ => {
            let Some(w) = d.model.extension_descriptor(id) else {
                return;
            };
            extension::open(d, id, w, slot)
        }
    };
    if let Ok(native) = &native
        && let Ok(parent) = host(slot)
    {
        native.view.setFrame(parent.bounds());
    }
    if let Some(page) = d.pages.hosts.get_mut(&id) {
        page.native = native.map(Some);
    }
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
            if !d
                .pages
                .controls
                .get(&id)
                .is_some_and(|c| c.editing || c.finding)
                && d.model.active(win) == Some(id)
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
        initialize(d, id);
        changed = true;
    }
    changed
}

impl Pages {
    pub(in crate::state) fn refresh_keys(&mut self, s: &S, runner: &Runner) {
        for (&id, page) in &mut self.hosts {
            if let Some(win) = page.monitor.as_ref().map(|m| m.win) {
                page.listen(win, id, s, runner);
            }
        }
    }

    pub(in crate::state) fn slot(&self, id: PaneId) -> Option<rune::NativeViewId> {
        self.hosts.get(&id).map(|p| p.slot.id())
    }
}

impl Page {
    fn listen(&mut self, win: Win, id: PaneId, s: &S, runner: &Runner) {
        if let Ok(Some(native)) = &self.native
            && let Some(handle) = &runner.handle
        {
            self.monitor = keys::Monitor::new(
                win,
                id,
                native.view.clone(),
                native.browser.is_some(),
                crate::commands::keymap::active(s),
                handle.clone(),
                self.escape.clone(),
            );
        }
    }
}

fn focus(d: &mut Desktop, win: Win, id: PaneId, active: bool, tx: &mut Tx) {
    if active && !d.model.host.views.contains_key(&id) && d.model.active(win) != Some(id) {
        dispatch(d, Msg::Tab(win, TabCmd::Focus(id)), tx);
    }
    if let Some(page) = d.pages.hosts.get_mut(&id) {
        if active || d.model.state.browser(id).is_some() {
            if page.monitor.as_ref().is_none_or(|m| m.win != win) {
                page.listen(win, id, &d.model, &d.runner);
            }
        } else {
            page.monitor.take_if(|m| m.win == win);
        }
    }
}

pub(super) fn surface(d: &Desktop, page: &Page, id: PaneId, win: Win, mut content: El) -> El {
    if let Some(v) = d.model.host.views.get(&id)
        && let Ok(Some(native)) = &page.native
    {
        let edges = v.resize_edges(d.model.settings.appearance.interface_size.multiplier());
        extension::regions(&native.view, v.hits(), v.drags(), edges);
    }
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
            .focusable(true)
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
            .focusable(true)
            .on_mount(move |d: &mut Desktop, tx: &mut Tx| {
                if d.pages.controls.contains_key(&id) {
                    focus(d, win, id, false, tx);
                }
                if d.model.windows.get(&win).and_then(WindowUi::focused_pane) == Some(id) {
                    if super::toolbar::initial_focus(d, id, tx) {
                        return;
                    }
                    tx.focus(format!("pane-{id}"), false);
                    if !rune::is_headless() && matches!(d.runner.clock, Clock::Running(_)) {
                        d.pages.waiting.insert(id, (win, tx.clock()));
                        tx.wake_after(std::time::Duration::ZERO);
                    }
                }
            })
            .on_focus_change(move |d, on, tx| focus(d, win, id, on, tx))
            .on_unmount(move |d: &mut Desktop, _| {
                if d.pages.waiting.get(&id).is_some_and(|&(w, _)| w == win) {
                    d.pages.waiting.remove(&id);
                }
                if let Some(page) = d.pages.hosts.get_mut(&id) {
                    page.monitor.take_if(|m| m.win == win);
                }
            });
        if ui.is_some_and(|ui| ui.native_covered) {
            content = content.inert();
        }
    }
    if d.model
        .host
        .views
        .get(&id)
        .is_some_and(|v| v.hits().is_some())
    {
        content = content.focusable(false);
    }
    content
}

impl Page {
    pub(super) fn with_browser(
        &self,
        f: impl FnOnce(&Browser) -> polybrowser::Result<()> + Send + 'static,
    ) -> Result<(), String> {
        let b = self
            .native
            .as_ref()
            .map_err(Clone::clone)?
            .as_ref()
            .and_then(|n| n.browser.as_ref())
            .ok_or("browser engine unavailable")?;
        f(b).map_err(|e| e.to_string())
    }

    pub(super) fn action(&self, key: Option<super::Id>, zoom: f64) -> Result<(), String> {
        use super::Id::{BrowserBack, BrowserForward, BrowserInspect, BrowserReload, Find};
        self.with_browser(move |b| match key {
            Some(BrowserReload) => b.reload(),
            Some(BrowserBack) => b.go_back(),
            Some(BrowserForward) => b.go_forward(),
            Some(BrowserInspect) if b.is_devtools_open() => b.close_devtools(),
            Some(BrowserInspect) => b.open_devtools(),
            Some(Find) => b.clear_find(),
            None => b.stop(),
            _ => b.set_zoom(zoom),
        })
    }
}
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
pub(super) fn installed_browsers() -> Vec<(String, std::path::PathBuf)> {
    let Some(page) = NSURL::URLWithString(&NSString::from_str("https://example.com")) else {
        return Vec::new();
    };
    let mut found: Vec<_> = NSWorkspace::sharedWorkspace()
        .URLsForApplicationsToOpenURL(&page)
        .iter()
        .filter_map(|app| {
            let path = std::path::PathBuf::from(app.path()?.to_string());
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some((name, path))
        })
        .collect();
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found.dedup_by(|a, b| a.0 == b.0);
    found
}

impl Page {
    pub(super) fn evaluate(&self, js: &str) {
        if let Ok(Some(n)) = &self.native {
            unsafe {
                n.view
                    .evaluateJavaScript_completionHandler(&NSString::from_str(js), None);
            }
        }
    }
}
