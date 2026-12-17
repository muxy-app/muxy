use libloading::Library;
use std::ffi::c_int;
use std::ptr;
use std::sync::OnceLock;

use super::{
    engine::{self, WebKit},
    ffi::{self, GdkRectangle, gpointer},
};

#[repr(C)]
pub(super) struct Expose {
    kind: c_int,
    window: gpointer,
    send_event: i8,
    area: GdkRectangle,
    region: gpointer,
    count: c_int,
}

pub(super) unsafe extern "C" fn damage(_: gpointer, event: *const Expose, data: gpointer) -> c_int {
    if let Some(view) = engine::get(data)
        && view.shown.get()
    {
        let mut frame = view.frame.borrow_mut();
        let mut rects = rectangles(unsafe { event.as_ref() }, view.unit.get());
        if let Some(opaque) = capture(&view, &mut frame, &mut rects) {
            frame.convert(&rects, opaque);
            frame.publish(&view.pixels, &rects);
        }
    }
    ffi::FALSE
}

fn rectangles(event: Option<&Expose>, scale: u32) -> Vec<[u32; 4]> {
    type Count = unsafe extern "C" fn(gpointer) -> c_int;
    type Read = unsafe extern "C" fn(gpointer, c_int, *mut GdkRectangle);
    static CAIRO: OnceLock<Option<(Library, Count, Read)>> = OnceLock::new();
    let api = CAIRO.get_or_init(|| unsafe {
        let l = Library::new("libcairo.so.2").ok()?;
        let n = *l.get::<Count>(b"cairo_region_num_rectangles").ok()?;
        let get = *l.get::<Read>(b"cairo_region_get_rectangle").ok()?;
        Some((l, n, get))
    });
    let full = || vec![[0, 0, u32::MAX, u32::MAX]];
    let (Some(e), Some((_, count, get))) = (event, api) else {
        return full();
    };
    if e.region.is_null() {
        return full();
    }
    unsafe {
        (0..count(e.region))
            .map(|i| {
                let mut r = std::mem::MaybeUninit::uninit();
                get(e.region, i, r.as_mut_ptr());
                let r = r.assume_init();
                [r.x, r.y, r.width, r.height]
                    .map(|v| u32::try_from(v).unwrap_or_default().saturating_mul(scale))
            })
            .collect()
    }
}

fn capture(
    view: &WebKit,
    frame: &mut super::super::frames::Frame,
    rects: &mut Vec<[u32; 4]>,
) -> Option<bool> {
    let g = view.g;
    let size = view.size.get();
    unsafe {
        let surface = g.gtk_offscreen_window_get_surface(view.window);
        if surface.is_null() {
            return None;
        }
        g.cairo_surface_flush(surface);
        let image = g.cairo_surface_map_to_image(surface, ptr::null_mut());
        let format = g.cairo_image_surface_get_format(image);
        let data = g.cairo_image_surface_get_data(image);
        let stride = usize::try_from(g.cairo_image_surface_get_stride(image)).unwrap_or_default();
        let valid = g.cairo_surface_status(image) == 0
            && !data.is_null()
            && matches!(format, ffi::CAIRO_FORMAT_ARGB32 | ffi::CAIRO_FORMAT_RGB24)
            && g.cairo_image_surface_get_width(image)
                .max(0)
                .cast_unsigned()
                >= size.0
            && g.cairo_image_surface_get_height(image)
                .max(0)
                .cast_unsigned()
                >= size.1
            && frame.capture(
                size,
                stride,
                std::slice::from_raw_parts(data, stride * size.1 as usize),
                rects,
            );
        g.cairo_surface_unmap_image(surface, image);
        valid.then_some(format == ffi::CAIRO_FORMAT_RGB24)
    }
}
