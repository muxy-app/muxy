macro_rules! listen {
    ($g:expr, $view:expr, $id:expr, $name:expr, $($handler:ident)::+ ($($arg:ty),*) $(-> $out:ty)?) => {{
        let handler = std::mem::transmute::<unsafe extern "C" fn($($arg),*) $(-> $out)?, ffi::Callback>($($handler)::+);
        $g.g_signal_connect_data($view, $name.as_ptr(), handler, $id as ffi::gpointer, std::ptr::null_mut(), 0);
    }};
}

mod capture;
pub(in crate::state) mod engine;
mod input;
mod policy;

#[allow(
    dead_code,
    reason = "Shared WebKitGTK bindings also cover browser automation"
)]
#[path = "../../../../muxy-ui/src/webview/linux/ffi.rs"]
mod ffi;

use rune::{AppHandle, Color, Cursor, El, Pixels, Tx};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Desktop, PaneContent, PaneId, Win, WindowUi, assets, browser, profile, source};
use crate::state::{input::focus, timers::Clock};

pub(super) struct Page {
    id: usize,
    pixels: Pixels,
    error: Option<String>,
    cursor: Cursor,
    owner: Option<Win>,
    live: bool,
}

#[derive(Clone)]
struct Target {
    pane: PaneId,
    id: usize,
    handle: AppHandle<Desktop>,
}

impl Target {
    fn update(&self, f: impl FnOnce(&mut Page, &mut Tx) + Send + 'static) {
        let (pane, id) = (self.pane, self.id);
        self.handle.update(move |d, tx| {
            if let Some(page) = d.pages.hosts.get_mut(&pane)
                && page.id == id
            {
                f(page, tx);
            }
        });
    }
}

struct Setup {
    script: String,
    target: Target,
    pixels: Pixels,
    url: String,
    source: Option<assets::Source>,
    directory: Option<std::path::PathBuf>,
    background: Color,
}

impl Page {
    pub(super) fn new(d: &Desktop, pane: PaneId, background: Color) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut slot = Self {
            id,
            pixels: Pixels::new(),
            cursor: Cursor::Default,
            owner: None,
            live: false,
            error: None,
        };
        if let Some(handle) = &d.runner.handle
            && matches!(d.runner.clock, Clock::Running(_))
            && !rune::is_headless()
        {
            let target = Target {
                pane,
                id,
                handle: handle.clone(),
            };
            slot.error = slot.open(d, target, background).err();
            slot.live = slot.error.is_none();
        }
        slot
    }

    fn open(&self, d: &Desktop, target: Target, background: Color) -> Result<(), String> {
        let mut setup = Setup {
            script: super::bridge::script(&d.model, target.pane),
            pixels: self.pixels.clone(),
            directory: Some(d.runner.state_path.with_file_name("webviews")),
            background,
            target,
            source: None,
            url: String::new(),
        };
        match d.model.state.pane(setup.target.pane).map(|p| &p.content) {
            Some(PaneContent::Browser(b)) => {
                setup.directory = profile(d, b)?.engine_data_dir(polybrowser::Engine::WebKit);
                setup.url = b
                    .url
                    .clone()
                    .filter(|url| browser::engine_loads(url))
                    .unwrap_or_else(|| "about:blank".into());
            }
            _ => {
                let w = d
                    .model
                    .extension_descriptor(setup.target.pane)
                    .ok_or("Missing web pane")?;
                let src = source(d, setup.target.pane, w)?;
                setup.url = src.entry_url().map_err(|e| e.to_string())?;
                setup.source = Some(src);
            }
        }
        engine::open(setup)
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(super) fn load(&self, url: &str) -> Result<(), String> {
        let url = std::ffi::CString::new(url).map_err(|e| e.to_string())?;
        self.send(move |p| unsafe { p.g.webkit_web_view_load_uri(p.view, url.as_ptr()) });
        Ok(())
    }

    fn send(&self, f: impl FnOnce(&engine::WebKit) + Send + 'static) {
        if self.live {
            engine::send(self.id, f);
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        if self.live {
            engine::close(self.id);
        }
    }
}

pub(super) fn surface(d: &Desktop, page: &Page, id: PaneId, win: Win, content: El) -> El {
    let ui = d.model.windows.get(&win);
    if ui.is_some_and(WindowUi::hides_webviews) {
        return rune::el()
            .w_full()
            .key(format!("page-preview-{id}"))
            .pixels(&page.pixels);
    }
    let content = content
        .pixels(&page.pixels)
        .cursor(page.cursor)
        .focusable(true)
        .on_mount(move |d: &mut Desktop, tx: &mut Tx| {
            if let Some(p) = d.pages.hosts.get_mut(&id) {
                p.owner = Some(win);
                let active = d.model.windows.get(&win).and_then(WindowUi::focused_pane) == Some(id);
                p.send(move |v| {
                    v.show(true);
                    v.focus(active);
                });
                if active && !super::toolbar::initial_focus(d, id, tx) {
                    tx.focus(format!("pane-{id}"), false);
                }
            }
        })
        .on_unmount(move |d: &mut Desktop, _| {
            if let Some(p) = d.pages.hosts.get_mut(&id)
                && p.owner == Some(win)
            {
                p.owner = None;
                p.send(|v| v.show(false));
            }
        })
        .on_focus_change(move |d: &mut Desktop, on, tx| {
            if on && !d.model.host.views.contains_key(&id) && !focus(d, id, tx) {
                return;
            }
            if let Some(p) = d.pages.hosts.get(&id)
                && p.owner == Some(win)
            {
                p.send(move |v| v.focus(on));
            }
        })
        .on_layout_tx(move |d: &mut Desktop, [_, _, w, h], tx| {
            let scale = tx.scale();
            if let Some(p) = d.pages.hosts.get(&id) {
                p.send(move |v| v.place(w, h, scale));
            }
        });
    if ui.is_some_and(|ui| ui.native_covered) {
        content.inert()
    } else if let Some(hits) = d.model.host.views.get(&id).and_then(|v| v.hits()) {
        rune::col()
            .w_full()
            .h_full()
            .clip_rounded(0.)
            .child(content.inert().w_full().h_full())
            .children(hits.iter().map(|r| {
                input::bind(
                    rune::el()
                        .absolute(r.x, r.y)
                        .size(r.width, r.height)
                        .cursor(page.cursor),
                    id,
                    [r.x, r.y],
                )
            }))
    } else {
        input::bind(content, id, [0., 0.])
    }
}

impl Page {
    pub(super) fn with_browser(
        &self,
        f: impl FnOnce(&polybrowser::webkitgtk::NativeView) -> polybrowser::Result<()> + Send + 'static,
    ) -> Result<(), String> {
        if !self.live {
            return Err("browser engine unavailable".into());
        }
        self.send(move |p| {
            if let Some(b) = &p.native {
                let _ = f(b);
            }
        });
        Ok(())
    }
    pub(super) fn action(&self, key: Option<super::Id>, zoom: f64) -> Result<(), String> {
        use super::Id::{BrowserBack, BrowserForward, BrowserInspect, BrowserReload, Find};
        if !self.live {
            return Err("browser engine unavailable".into());
        }
        self.send(move |p| unsafe {
            let (g, v) = (p.g, p.view);
            match key {
                Some(BrowserReload) => g.webkit_web_view_reload(v),
                Some(BrowserBack) => g.webkit_web_view_go_back(v),
                Some(BrowserForward) => g.webkit_web_view_go_forward(v),
                Some(BrowserInspect) => {
                    g.webkit_web_inspector_show(g.webkit_web_view_get_inspector(v));
                }
                Some(Find) => {
                    if let Some(b) = &p.native {
                        let _ = b.run_script(
                            "window.getSelection()?.removeAllRanges()",
                            Box::new(|_| {}),
                        );
                    }
                }
                None => g.webkit_web_view_stop_loading(v),
                _ => {
                    p.zoom.set(zoom);
                    g.webkit_web_view_set_zoom_level(v, p.factor.get() * zoom);
                }
            }
        });
        Ok(())
    }
}

impl Page {
    pub(super) fn evaluate(&self, js: &str) {
        let Ok(script) = std::ffi::CString::new(js) else {
            return;
        };
        self.send(move |p| unsafe {
            p.g.webkit_web_view_evaluate_javascript(
                p.view,
                script.as_ptr(),
                -1,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                None,
                std::ptr::null_mut(),
            );
        });
    }
    pub(super) fn screenshot(&self, tx: super::bridge::Sender) {
        self.send(move |p| {
            let f = p.frame.borrow();
            let (width, height) = f.size;
            let _ = tx.send(super::automation::png(polybrowser::Image {
                width,
                height,
                rgba: f.rgba.clone(),
            }));
        });
    }
}
