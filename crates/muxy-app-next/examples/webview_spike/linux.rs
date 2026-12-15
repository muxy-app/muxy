use std::cell::{Cell, OnceCell};
use std::ffi::{CString, c_int};
use std::fmt::Write as _;
use std::io::Write as _;
use std::ptr;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rune::{
    AppSpec, Cx, El, FrameOutcome, FrameStage, Key, KeyEvent, Pixels, StageBoundary, Tx, el, marks,
};

#[path = "../../../muxy-ui/src/webview/linux/ffi.rs"]
#[allow(
    dead_code,
    reason = "The spike uses only rendering and input from the full WebKit API"
)]
mod ffi;

use ffi::{
    Api, FALSE, GdkEventAny, GdkEventButton, GdkEventFocus, GdkEventKey, TRUE, gboolean, gpointer,
};

const WIDTH: i32 = 1920;
const HEIGHT: i32 = 1080;
const SIZE: (f32, f32) = (1920.0, 1080.0);

struct Page {
    g: &'static Api,
    window: gpointer,
    view: gpointer,
    pixels: Pixels,
    started: Instant,
    unit: i32,
}

thread_local! {
    static PAGE: OnceCell<Page> = const { OnceCell::new() };
}

fn uri() -> CString {
    let html = format!(
        "{}<script>document.body.classList.add('animate')</script>",
        super::PAGE
    );
    let mut url = String::from("data:text/html;charset=utf-8,");
    for byte in html.bytes() {
        let _ = write!(url, "%{byte:02X}");
    }
    CString::new(url).unwrap_or_default()
}

fn start(pixels: Pixels) -> Result<(), String> {
    let g = ffi::load()?;
    unsafe {
        g.g_set_prgname(c"webview_spike".as_ptr());
        g.gtk_disable_setlocale();
        if g.gtk_init_check(ptr::null_mut(), ptr::null_mut()) == FALSE {
            return Err("GTK could not connect to Wayland".into());
        }
        let window = g.gtk_offscreen_window_new();
        let visual = g.gdk_screen_get_rgba_visual(g.gtk_widget_get_screen(window));
        if !visual.is_null() {
            g.gtk_widget_set_visual(window, visual);
        }
        g.gtk_widget_set_app_paintable(window, TRUE);
        let view = g.g_object_new_with_properties(
            g.webkit_web_view_get_type(),
            0,
            ptr::null(),
            ptr::null(),
        );
        g.webkit_settings_set_hardware_acceleration_policy(
            g.webkit_web_view_get_settings(view),
            ffi::HARDWARE_ACCELERATION_NEVER,
        );
        g.webkit_web_view_set_input_method_context(view, ptr::null_mut());
        g.gtk_container_add(window, view);
        g.gtk_widget_show(window);
        g.gtk_widget_realize(view);
        let unit = g.gtk_widget_get_scale_factor(window).max(1);
        g.gtk_widget_set_size_request(view, WIDTH / unit, HEIGHT / unit);
        g.gtk_window_resize(window, WIDTH / unit, HEIGHT / unit);
        g.webkit_web_view_set_zoom_level(view, 2.0 / f64::from(unit));
        let _ = writeln!(std::io::stdout(), "gtk_scale {unit}");
        PAGE.with(|slot| {
            slot.set(Page {
                g,
                window,
                view,
                pixels,
                started: Instant::now(),
                unit,
            })
            .map_err(|_| "GTK already initialized")
        })?;
        let handler = std::mem::transmute::<
            unsafe extern "C" fn(gpointer, gpointer, gpointer) -> gboolean,
            ffi::Callback,
        >(damage);
        g.g_signal_connect_data(
            window,
            c"damage-event".as_ptr(),
            handler,
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );
        g.gtk_widget_show(view);
        g.webkit_web_view_load_uri(view, uri().as_ptr());
    }
    Ok(())
}

unsafe extern "C" fn damage(_: gpointer, _: gpointer, _: gpointer) -> gboolean {
    PAGE.with(|slot| {
        if let Some(page) = slot.get() {
            page.publish();
        }
    });
    FALSE
}

impl Page {
    fn capture(&self) -> Option<Vec<u8>> {
        let g = self.g;
        unsafe {
            let surface = g.gtk_offscreen_window_get_surface(self.window);
            if surface.is_null() {
                return None;
            }
            g.cairo_surface_flush(surface);
            let image = g.cairo_surface_map_to_image(surface, ptr::null_mut());
            let format = g.cairo_image_surface_get_format(image);
            let stride =
                usize::try_from(g.cairo_image_surface_get_stride(image)).unwrap_or_default();
            let data = g.cairo_image_surface_get_data(image);
            let row = WIDTH as usize * 4;
            let readable = g.cairo_surface_status(image) == 0
                && matches!(format, ffi::CAIRO_FORMAT_ARGB32 | ffi::CAIRO_FORMAT_RGB24)
                && g.cairo_image_surface_get_width(image) == WIDTH
                && g.cairo_image_surface_get_height(image) == HEIGHT
                && stride >= row
                && !data.is_null();
            let snapshot = readable.then(|| {
                let mut bgra = Vec::with_capacity(row * HEIGHT as usize);
                for y in 0..HEIGHT as usize {
                    bgra.extend_from_slice(std::slice::from_raw_parts(data.add(y * stride), row));
                }
                if format == ffi::CAIRO_FORMAT_RGB24 {
                    for pixel in bgra.as_chunks_mut::<4>().0 {
                        pixel[3] = 255;
                    }
                }
                bgra
            });
            g.cairo_surface_unmap_image(surface, image);
            snapshot
        }
    }

    fn publish(&self) {
        let _scope = marks::test_scope();
        marks::record_spans();
        let Some(mut bytes) = marks::timed(("capture.begin", "capture.end"), || self.capture())
        else {
            return;
        };
        marks::timed(("convert.begin", "convert.end"), || {
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        });
        marks::timed(("set.begin", "set.end"), || {
            self.pixels.set(WIDTH as u32, HEIGHT as u32, bytes);
        });
        let mut line = String::from("snapshot");
        for span in marks::spans() {
            let _ = write!(line, " {}={}", span.name, span.duration().as_nanos());
        }
        let _ = writeln!(std::io::stdout(), "{line}");
    }

    unsafe fn dispatch<T>(
        &self,
        kind: c_int,
        target: gpointer,
        device: gpointer,
        fill: impl FnOnce(&mut T),
    ) {
        let g = self.g;
        unsafe {
            let window = g.gtk_widget_get_window(target);
            if window.is_null() {
                return;
            }
            let event = g.gdk_event_new(kind);
            let any = &mut *event.cast::<GdkEventAny>();
            any.window = g.g_object_ref(window);
            any.send_event = 1;
            fill(&mut *event.cast::<T>());
            if !device.is_null() {
                g.gdk_event_set_device(event, device);
            }
            g.gtk_main_do_event(event);
            g.gdk_event_free(event);
        }
    }

    fn replay(&self, input: Input) {
        let g = self.g;
        let time = u32::try_from(self.started.elapsed().as_millis()).unwrap_or_default();
        unsafe {
            let display = g.gdk_display_get_default();
            let seat = g.gdk_display_get_default_seat(display);
            let keyboard = g.gdk_seat_get_keyboard(seat);
            match input {
                Input::Click(x, y) => {
                    self.dispatch::<GdkEventFocus>(
                        ffi::EVENT_FOCUS_CHANGE,
                        self.window,
                        keyboard,
                        |e| e.focused = 1,
                    );
                    g.gtk_widget_grab_focus(self.view);
                    let device = g.gdk_seat_get_pointer(seat);
                    for kind in [ffi::EVENT_BUTTON_PRESS, ffi::EVENT_BUTTON_RELEASE] {
                        self.dispatch::<GdkEventButton>(kind, self.view, device, |e| {
                            e.x = x / f64::from(self.unit);
                            e.y = y / f64::from(self.unit);
                            e.time = time;
                            e.button = 1;
                            e.device = device;
                            e.state = if kind == ffi::EVENT_BUTTON_PRESS {
                                0
                            } else {
                                ffi::BUTTON1_MASK
                            };
                        });
                    }
                }
                Input::Text(text) => {
                    let keymap = g.gdk_keymap_get_for_display(display);
                    for ch in text.chars() {
                        let keyval = g.gdk_unicode_to_keyval(u32::from(ch));
                        let mut keys = ptr::null_mut();
                        let mut count = 0;
                        let mut code = 0;
                        let mut group = 0;
                        if g.gdk_keymap_get_entries_for_keyval(
                            keymap,
                            keyval,
                            &raw mut keys,
                            &raw mut count,
                        ) != FALSE
                            && count > 0
                        {
                            code = u16::try_from((*keys).keycode).unwrap_or_default();
                            group = u8::try_from((*keys).group).unwrap_or_default();
                        }
                        g.g_free(keys.cast());
                        for kind in [ffi::EVENT_KEY_PRESS, ffi::EVENT_KEY_RELEASE] {
                            self.dispatch::<GdkEventKey>(kind, self.view, keyboard, |e| {
                                e.time = time;
                                e.keyval = keyval;
                                e.hardware_keycode = code;
                                e.group = group;
                            });
                        }
                    }
                }
            }
        }
    }
}

enum Input {
    Click(f64, f64),
    Text(String),
}

unsafe extern "C" fn replay(data: gpointer) -> gboolean {
    let input = unsafe { Box::from_raw(data.cast::<Input>()) };
    PAGE.with(|slot| {
        if let Some(page) = slot.get() {
            page.replay(*input);
        }
    });
    FALSE
}

fn post(input: Input) {
    if let Some(g) = ffi::loaded() {
        unsafe {
            g.g_idle_add_full(
                ffi::PRIORITY_DEFAULT,
                replay,
                Box::into_raw(Box::new(input)).cast(),
                None,
            );
        }
    }
}

fn view(pixels: &Pixels, cx: &mut Cx<Pixels>) -> El {
    let scale = cx.env().scale;
    let (width, height) = cx.window_size();
    el().key("page")
        .w_full()
        .h_full()
        .pixels(pixels)
        .on_mount_any(move |_| {
            let _ = writeln!(
                std::io::stdout(),
                "rune_scale {scale} window {width}x{height}"
            );
        })
        .focusable(true)
        .on_press(|_: &mut Pixels, tx: &mut Tx| {
            if let Some(point) = tx.press_point() {
                tx.focus("page", false);
                post(Input::Click(
                    f64::from(point.x / point.w) * f64::from(WIDTH),
                    f64::from(point.y / point.h) * f64::from(HEIGHT),
                ));
            }
        })
        .on_key(|_: &mut Pixels, event: &KeyEvent, _: &mut Tx| {
            if let Key::Text(text) = &event.key {
                post(Input::Text(text.clone()));
                return true;
            }
            false
        })
}

pub(super) fn run() -> Result<(), String> {
    if std::env::args().nth(1).as_deref() != Some("window")
        || std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return Err("Use window in the Wayland guest".into());
    }
    let pixels = Pixels::new();
    let source = pixels.clone();
    let (ready, wait) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = start(source);
        let success = result.is_ok();
        let _ = ready.send(result);
        if success && let Some(g) = ffi::loaded() {
            unsafe { g.gtk_main() };
        }
    });
    wait.recv().map_err(|error| error.to_string())??;
    let upload = Rc::new(Cell::new(Duration::ZERO));
    let total = upload.clone();
    let mut begin = None;
    let mut first = None;
    AppSpec::without_init("Muxy WebKitGTK", SIZE, view)
        .with_state(pixels)
        .window_options(rune::WindowOptions::default().borderless(true))
        .on_frame_stage(move |event| {
            if event.stage() == FrameStage::Upload {
                match event.boundary() {
                    StageBoundary::Begin => begin = Some(event.at()),
                    StageBoundary::End => {
                        if let Some(start) = begin.take() {
                            total.set(total.get() + event.at().duration_since(start));
                        }
                    }
                }
            }
        })
        .on_frame_encoded(move |frame| {
            let ns = upload.take().as_nanos();
            if frame.outcome() == FrameOutcome::Drawn
                && let Some(cpu) = procwatch::usage().cpu_time
            {
                let start = *first.get_or_insert(frame.at());
                let elapsed = frame.at().duration_since(start).as_nanos();
                let _ = writeln!(
                    std::io::stdout(),
                    "draw {} {elapsed} {} {ns}",
                    frame.seq(),
                    cpu.as_nanos()
                );
            }
        })
        .try_run()
}
