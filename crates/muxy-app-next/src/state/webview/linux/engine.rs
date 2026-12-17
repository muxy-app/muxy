use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_int};
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;
use std::sync::{OnceLock, mpsc};
use std::time::Instant;

use super::super::frames::Frame;
use super::{
    Setup, Target, assets,
    ffi::{self, Api, FALSE, GType, GValue, GdkEventSelection, TRUE, gpointer},
    policy,
};
use muxy_core::{tr, worker::WorkerPool};
use rune::Pixels;

type Job = Box<dyn FnOnce() + Send>;

thread_local! {
    static VIEWS: RefCell<HashMap<usize, Rc<WebKit>>> = RefCell::default();
}

fn start() -> Result<&'static Api, String> {
    let (ready, wait) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("webview".into())
        .spawn(move || {
            let result = ffi::load().and_then(|g| unsafe {
                g.g_set_prgname(c"muxy-next".as_ptr());
                g.gtk_disable_setlocale();
                if g.gtk_init_check(ptr::null_mut(), ptr::null_mut()) == FALSE {
                    return Err(
                        tr!("Extension pages need a desktop session to render in.").to_string()
                    );
                }
                g.gdk_error_trap_push();
                g.gdk_event_handler_set(on_event, ptr::null_mut(), None);
                Ok(g)
            });
            let api = result.as_ref().ok().copied();
            let _ = ready.send(result);
            if let Some(g) = api {
                unsafe { g.gtk_main() };
            }
        })
        .map_err(|e| e.to_string())?;
    wait.recv().map_err(|e| e.to_string())?
}

unsafe extern "C" fn run(data: gpointer) -> c_int {
    let job = unsafe { Box::from_raw(data.cast::<Job>()) };
    job();
    FALSE
}

pub(super) fn post(job: impl FnOnce() + Send + 'static) {
    if let Some(g) = ffi::loaded() {
        let job: Job = Box::new(job);
        unsafe {
            g.g_idle_add_full(
                ffi::PRIORITY_DEFAULT,
                run,
                Box::into_raw(Box::new(job)).cast(),
                None,
            );
        }
    }
}

pub(super) fn get(data: gpointer) -> Option<Rc<WebKit>> {
    VIEWS.with_borrow(|views| views.get(&(data as usize)).cloned())
}

pub(super) fn send(id: usize, f: impl FnOnce(&WebKit) + Send + 'static) {
    post(move || {
        if let Some(p) = get(id as gpointer) {
            f(&p);
        }
    });
}

pub(super) fn close(id: usize) {
    post(move || drop(VIEWS.with_borrow_mut(|views| views.remove(&id))));
}

fn gtk() -> Result<&'static Api, String> {
    static GTK: OnceLock<Result<&'static Api, String>> = OnceLock::new();
    GTK.get_or_init(start).clone()
}

use polybrowser::{Engine, Error, webkitgtk::SiteData};
pub(in crate::state) fn site_data<T: 'static>(
    profile: &polybrowser::Profile,
    op: impl FnOnce(&SiteData, Box<dyn FnOnce(polybrowser::Result<T>)>) -> polybrowser::Result<()>
    + Send
    + 'static,
    done: impl Fn(polybrowser::Result<T>) + Clone + Send + 'static,
) -> polybrowser::Result<()> {
    let backend = |e| Error::backend(Engine::WebKit, e);
    let g = gtk().map_err(backend)?;
    let dir = profile.engine_data_dir(Engine::WebKit);
    post(move || {
        let result = Context::open(g, dir.as_deref(), false)
            .map_err(backend)
            .and_then(|ctx| unsafe { SiteData::from_raw(ctx.0) })
            .and_then(|store| op(&store, Box::new(done.clone())));
        if let Err(e) = result {
            done(Err(e));
        }
    });
    Ok(())
}

pub(super) fn open(setup: Setup) -> Result<(), String> {
    let g = gtk()?;
    post(move || {
        let target = setup.target.clone();
        if let Err(e) = WebKit::open(g, setup) {
            target.update(move |page, _| page.error = Some(e));
        }
    });
    Ok(())
}

pub(super) struct WebKit {
    pub(super) g: &'static Api,
    pub(super) window: gpointer,
    pub(super) view: gpointer,
    pub(super) target: Target,
    pub(super) pixels: Pixels,
    pub(super) frame: RefCell<Frame>,
    pub(super) size: Cell<(u32, u32)>,
    pub(super) unit: Cell<u32>,
    pub(super) factor: Cell<f64>,
    pub(super) shown: Cell<bool>,
    pub(super) focused: Cell<bool>,
    pub(super) started: Instant,
    pub(super) source: Option<assets::Source>,
    pub(super) worker: Option<WorkerPool>,
    pub(super) pending: RefCell<HashMap<usize, gpointer>>,
    pub(super) token: String,
    pub(super) replies: Cell<usize>,
    pub(super) zoom: Cell<f64>,
    pub(super) native: Option<polybrowser::webkitgtk::NativeView>,
    context: Rc<Context>,
}

static SANDBOX: OnceLock<bool> = OnceLock::new();
struct Context(gpointer, Option<PathBuf>, &'static Api);

impl Drop for Context {
    fn drop(&mut self) {
        unsafe { self.2.g_object_unref(self.0) };
    }
}

impl Context {
    fn open(
        g: &'static Api,
        directory: Option<&Path>,
        extension: bool,
    ) -> Result<Rc<Self>, String> {
        if let Some(path) = directory {
            if let Some(c) = VIEWS.with_borrow(|m| {
                m.values()
                    .find(|p| p.context.1.as_deref() == Some(path))
                    .map(|p| p.context.clone())
            }) {
                return Ok(c);
            }
            std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
        }
        unsafe {
            let ctx = Rc::new(Self(
                web_context(g, directory),
                directory.map(Path::to_owned),
                g,
            ));
            g.webkit_web_context_set_sandbox_enabled(
                ctx.0,
                i32::from(*SANDBOX.get_or_init(sandbox_available)),
            );
            if extension {
                g.webkit_web_context_register_uri_scheme(
                    ctx.0,
                    c"muxy-ext".as_ptr(),
                    policy::asset,
                    ptr::null_mut(),
                    None,
                );
            } else if let Some(path) = directory {
                let cookies =
                    CString::new(path.join("cookies.sqlite").as_os_str().as_encoded_bytes())
                        .map_err(|e| e.to_string())?;
                g.webkit_cookie_manager_set_persistent_storage(
                    g.webkit_web_context_get_cookie_manager(ctx.0),
                    cookies.as_ptr(),
                    1,
                );
            }
            Ok(ctx)
        }
    }
}

impl WebKit {
    fn open(g: &'static Api, setup: Setup) -> Result<(), String> {
        let url = CString::new(setup.url.as_str()).map_err(|e| e.to_string())?;
        let browser = setup.source.is_none();
        let worker = if browser {
            polybrowser::webkitgtk::probe().map_err(|e| e.to_string())?;
            None
        } else {
            Some(WorkerPool::new("webview-assets", 2, 32).map_err(|e| e.to_string())?)
        };
        let context = Context::open(g, setup.directory.as_deref(), !browser)?;
        let id = setup.target.id;
        let token = policy::token();
        unsafe {
            let manager = g.webkit_user_content_manager_new();
            let view = object(
                g,
                g.webkit_web_view_get_type(),
                [c"web-context", c"user-content-manager"],
                |[ctx, mgr]| {
                    g.g_value_init(ctx, g.webkit_web_context_get_type());
                    g.g_value_set_object(ctx, context.0);
                    g.g_value_init(mgr, g.webkit_user_content_manager_get_type());
                    g.g_value_set_object(mgr, manager);
                },
            );
            g.webkit_settings_set_hardware_acceleration_policy(
                g.webkit_web_view_get_settings(view),
                ffi::HARDWARE_ACCELERATION_NEVER,
            );
            g.webkit_web_view_set_input_method_context(view, ptr::null_mut());
            policy::install(g, view, manager, id, browser, &token, &setup.script);
            g.g_object_unref(manager);
            let window = g.gtk_offscreen_window_new();
            let visual = g.gdk_screen_get_rgba_visual(g.gtk_widget_get_screen(window));
            if !visual.is_null() {
                g.gtk_widget_set_visual(window, visual);
            }
            g.gtk_widget_set_app_paintable(window, TRUE);
            if !browser {
                let color = background(setup.background);
                g.webkit_web_view_set_background_color(view, &raw const color);
            }
            g.gtk_container_add(window, view);
            g.gtk_widget_show(window);
            g.gtk_widget_realize(view);
            let mut page = Self {
                g,
                window,
                view,
                target: setup.target,
                pixels: setup.pixels,
                frame: RefCell::default(),
                size: Cell::default(),
                unit: Cell::new(1),
                factor: Cell::new(1.),
                shown: Cell::default(),
                focused: Cell::default(),
                started: Instant::now(),
                source: setup.source,
                worker,
                pending: RefCell::default(),
                replies: Cell::new(0),
                token,
                zoom: Cell::new(1.),
                native: None,
                context,
            };
            if browser {
                page.native = Some(
                    polybrowser::webkitgtk::NativeView::from_raw(view)
                        .map_err(|e| e.to_string())?,
                );
            }
            VIEWS.with_borrow_mut(|m| m.insert(id, Rc::new(page)));
            listen!(
                g,
                window,
                id,
                c"damage-event",
                super::capture::damage(gpointer, *const super::capture::Expose, gpointer) -> c_int
            );
            g.webkit_web_view_load_uri(view, url.as_ptr());
        }
        Ok(())
    }

    pub(super) fn show(&self, on: bool) {
        if self.shown.replace(on) == on {
            return;
        }
        if !on {
            self.focus(false);
        }
        if let Some(native) = &self.native {
            native.set_visible(on);
        } else if on {
            unsafe { self.g.gtk_widget_show(self.view) };
        } else {
            unsafe { self.g.gtk_widget_hide(self.view) };
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn place(&self, w: f32, h: f32, scale: f32) {
        let pixels = |v: f32| (v * scale).round().clamp(1., 16384.) as u32;
        let size = (pixels(w), pixels(h));
        let g = self.g;
        unsafe {
            let unit = g.gtk_widget_get_scale_factor(self.window).max(1) as u32;
            let factor = f64::from(scale) / f64::from(unit);
            self.unit.set(unit);
            self.size.set(size);
            self.factor.set(factor);
            let logical = |n: u32| c_int::try_from(n.div_ceil(unit)).unwrap_or(1);
            g.gtk_widget_set_size_request(self.view, logical(size.0), logical(size.1));
            g.gtk_window_resize(self.window, logical(size.0), logical(size.1));
            g.webkit_web_view_set_zoom_level(self.view, factor * self.zoom.get());
        }
    }
}

impl Drop for WebKit {
    fn drop(&mut self) {
        unsafe {
            for req in self.pending.take().into_values() {
                policy::fail(self.g, req);
                self.g.g_object_unref(req);
            }
            self.native.take();
            self.g.webkit_web_view_stop_loading(self.view);
            self.g.gtk_widget_destroy(self.window);
        }
    }
}

pub(super) fn background(c: rune::Color) -> ffi::GdkRGBA {
    let [red, green, blue] = [c.r, c.g, c.b].map(|v| f64::from(rune::theme::srgb_encode(v)));
    ffi::GdkRGBA {
        red,
        green,
        blue,
        alpha: if c.a > 0.0 { 1.0 } else { 0.0 },
    }
}

fn sandbox_available() -> bool {
    use std::process::{Command, Stdio};
    Path::new("/usr/bin/xdg-dbus-proxy").exists()
        && Command::new("bwrap")
            .args(["--ro-bind", "/", "/", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}

unsafe extern "C" fn on_event(event: gpointer, _data: gpointer) {
    let Some(g) = ffi::loaded() else {
        return;
    };
    unsafe {
        let selection = &*event.cast::<GdkEventSelection>();
        if selection.kind == ffi::EVENT_SELECTION_CLEAR
            && selection.selection as usize == ffi::SELECTION_PRIMARY
        {
            return;
        }
        g.gtk_main_do_event(event);
    }
}

unsafe fn web_context(g: &Api, data: Option<&Path>) -> gpointer {
    let Some(data) = data else {
        return unsafe { g.webkit_web_context_new_ephemeral() };
    };
    unsafe {
        let manager = object(
            g,
            g.webkit_website_data_manager_get_type(),
            [c"base-data-directory", c"base-cache-directory"],
            |values| {
                for (v, key) in values.iter_mut().zip(["data", "cache"]) {
                    let path = CString::new(data.join(key).as_os_str().as_encoded_bytes())
                        .unwrap_or_default();
                    g.g_value_init(v, ffi::TYPE_STRING);
                    g.g_value_set_string(v, path.as_ptr());
                }
            },
        );
        let context = g.webkit_web_context_new_with_website_data_manager(manager);
        g.g_object_unref(manager);
        context
    }
}

unsafe fn object(
    g: &Api,
    kind: GType,
    keys: [&CStr; 2],
    init: impl FnOnce(&mut [GValue; 2]),
) -> gpointer {
    let names = keys.map(CStr::as_ptr);
    let mut values = [GValue::EMPTY, GValue::EMPTY];
    init(&mut values);
    unsafe {
        let obj = g.g_object_new_with_properties(kind, 2, names.as_ptr(), values.as_ptr());
        for v in &mut values {
            g.g_value_unset(v);
        }
        obj
    }
}

pub(super) fn for_view(view: gpointer) -> Option<Rc<WebKit>> {
    VIEWS.with_borrow(|views| views.values().find(|p| p.view == view).cloned())
}
