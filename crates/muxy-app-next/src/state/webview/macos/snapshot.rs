use block2::RcBlock;
use objc2_app_kit::NSImage;
use objc2_foundation::NSError;
use rune::{El, Pixels, el};

use super::{Desktop, PaneId};

#[derive(Default)]
pub(super) struct Preview {
    generation: u64,
    image: Option<Pixels>,
}

impl Preview {
    pub(super) fn surface(&self, id: PaneId) -> El {
        let surface = el()
            .key(format!("page-preview-{id}"))
            .w_full()
            .on_mount(move |d: &mut Desktop, _| capture(d, id))
            .on_unmount(move |d: &mut Desktop, _| {
                if let Some(page) = d.pages.hosts.get_mut(&id) {
                    page.preview.clear();
                }
            });
        if let Some(image) = &self.image {
            surface.pixels(image)
        } else {
            surface
        }
    }

    fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.image = None;
    }

    fn finish(&mut self, generation: u64, image: Pixels) {
        if self.generation == generation {
            self.image = Some(image);
        }
    }
}

fn capture(d: &mut Desktop, id: PaneId) {
    let Some(page) = d.pages.hosts.get_mut(&id) else {
        return;
    };
    let (Ok(Some(native)), Some(handle)) = (&page.native, d.runner.handle.clone()) else {
        return;
    };
    let Some(window) = native.view.window() else {
        return;
    };
    let size = native.view.bounds().size;
    let scale = window.backingScaleFactor();
    let (Some(w), Some(h)) = (
        dimension(size.width * scale),
        dimension(size.height * scale),
    ) else {
        return;
    };
    let slot = page.slot.id();
    let generation = page.preview.generation;
    let done = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        let Some(mut data) =
            unsafe { image.as_ref() }.and_then(|image| muxy_ui_next::image_rgba(image, w, h))
        else {
            return;
        };
        unpremultiply(&mut data);
        handle.update(move |d, _| {
            if let Some(page) = d.pages.hosts.get_mut(&id)
                && page.slot.id() == slot
            {
                page.preview
                    .finish(generation, Pixels::from_rgba(w, h, data));
            }
        });
    });
    unsafe {
        native
            .view
            .takeSnapshotWithConfiguration_completionHandler(None, &done);
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn dimension(pixels: f64) -> Option<u32> {
    (1.0..=16384.0)
        .contains(&pixels)
        .then(|| pixels.round() as u32)
}

fn unpremultiply(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            let scaled = u32::from(*channel) * 255 + alpha / 2;
            *channel = u8::try_from(scaled.checked_div(alpha).unwrap_or(0)).unwrap_or(u8::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dismissal_releases_the_snapshot_and_rejects_late_frames() {
        let mut preview = Preview::default();
        let generation = preview.generation;
        let image = Pixels::from_rgba(1, 1, vec![0; 4]);
        preview.finish(generation, image.clone());
        assert!(preview.image.is_some());
        preview.clear();
        preview.finish(generation, image);
        assert!(preview.image.is_none());
    }

    #[test]
    fn snapshots_use_straight_alpha_even_at_transparent_edges() {
        let mut data = [
            64, 32, 128, 128, 10, 20, 30, 0, 255, 255, 255, 255, 200, 0, 0, 100,
        ];
        unpremultiply(&mut data);
        assert_eq!(
            data,
            [
                128, 64, 255, 128, 0, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 100
            ]
        );
    }
}

impl super::Page {
    pub(in crate::state::webview) fn screenshot(&self, tx: super::super::bridge::Sender) {
        let Ok(Some(n)) = &self.native else {
            return;
        };
        let size = n.view.bounds().size;
        let scale = n.view.window().map_or(1., |w| w.backingScaleFactor());
        let (Some(width), Some(height)) = (
            dimension(size.width * scale),
            dimension(size.height * scale),
        ) else {
            return;
        };
        let done = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            let Some(mut rgba) = unsafe { image.as_ref() }
                .and_then(|img| muxy_ui_next::image_rgba(img, width, height))
            else {
                return;
            };
            unpremultiply(&mut rgba);
            let _ = tx.send(super::super::automation::png(polybrowser::Image {
                width,
                height,
                rgba,
            }));
        });
        unsafe {
            n.view
                .takeSnapshotWithConfiguration_completionHandler(None, &done);
        }
    }
}
