use super::{
    Effect, Effects, Msg, ProjectId, S, Win,
    messages::{ProjectCmd, WindowCmd},
};
use crate::desktop::{Desktop, dispatch};
use image::{RgbaImage, imageops};
use muxy_core::tr;
use muxy_protocol::ProjectPatch;
use muxy_ui_next::{Button, ButtonKind, Dialog, DialogAnswer, Kit, State, theme::Metrics};
use rune::{El, Phase, Pixels, Tx, col, el, row, text};
use std::io::Cursor;

pub(super) struct Crop {
    image: RgbaImage,
    preview: Pixels,
    center: [f32; 2],
    zoom: f32,
}

impl S {
    pub(super) fn load_logo(
        &mut self,
        win: Win,
        id: ProjectId,
        path: std::path::PathBuf,
        out: &mut Effects,
    ) {
        let Some(ui) = self.windows.get_mut(&win) else {
            return;
        };
        let token = muxy_desktop_core::boot::attach_tag();
        ui.loading_logo = token;
        out.push(Effect::Background(Box::new(move || {
            Msg::Logo(win, id, token, muxy_desktop_core::logo::load(&path))
        })));
    }

    pub(super) fn loaded_logo(
        &mut self,
        win: Win,
        id: ProjectId,
        token: u64,
        image: Result<RgbaImage, String>,
        out: &mut Effects,
    ) {
        let Some(ui) = self.windows.get_mut(&win) else {
            return;
        };
        if ui.loading_logo != token || ui.modal() || self.state.project(id).is_none() {
            return;
        }
        ui.loading_logo = 0;
        let image = match image {
            Ok(image) => image,
            Err(error) => return self.fail(error, out),
        };
        let dialog = Dialog::form(tr!("Crop Logo"), tr!("Apply"), tr!("Cancel"));
        let opened = ui.route.open(dialog, move |d, answer, tx| {
            let Some(crop) = d.model.windows.get_mut(&win).and_then(|w| w.logo.take()) else {
                return;
            };
            if matches!(answer, DialogAnswer::Chosen { .. }) {
                let msg = match crop.encode() {
                    Ok(patch) => Msg::Project(win, ProjectCmd::Edit(id, patch)),
                    Err(error) => Msg::LaunchFailed(error.to_string()),
                };
                dispatch(d, msg, tx);
            }
            dispatch(d, Msg::Window(win, WindowCmd::RefreshFocus), tx);
        });
        if opened.is_ok() {
            let preview = Pixels::from_rgba(image.width(), image.height(), image.as_raw().clone());
            ui.logo = Some(Box::new(Crop {
                image,
                preview,
                center: [0.5; 2],
                zoom: 1.0,
            }));
            out.push(Effect::RedrawShared);
        }
    }
}

fn current(d: &mut Desktop, win: Win) -> Option<&mut Crop> {
    d.model.windows.get_mut(&win)?.logo.as_deref_mut()
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Logo loader bounds dimensions and crops stay within the source"
)]
impl Crop {
    fn dimensions(&self) -> [f32; 2] {
        [self.image.width() as f32, self.image.height() as f32]
    }
    fn side(&self) -> f32 {
        let [w, h] = self.dimensions();
        (w.min(h) / self.zoom).round().max(1.0)
    }
    fn adjust(&mut self, zoom: f32, center: [f32; 2]) {
        self.zoom = zoom.clamp(1.0, 5.0);
        self.center = std::array::from_fn(|i| {
            let inset = self.side() / self.dimensions()[i] / 2.0;
            center[i].clamp(inset, 1.0 - inset)
        });
    }
    fn origin(&self) -> [f32; 2] {
        std::array::from_fn(|i| (self.center[i] * self.dimensions()[i] - self.side() / 2.0).round())
    }
    fn encode(&self) -> image::ImageResult<ProjectPatch> {
        let [x, y] = self.origin().map(|n| n as u32);
        let side = self.side() as u32;
        let crop = imageops::crop_imm(&self.image, x, y, side, side);
        let logo = imageops::resize(&*crop, 256, 256, imageops::FilterType::Lanczos3);
        let mut bytes = Cursor::new(Vec::new());
        logo.write_to(&mut bytes, image::ImageFormat::Png)?;
        Ok(ProjectPatch::Logo(Some(bytes.into_inner().into())))
    }
    fn preview(&self, k: &Kit, size: f32, border: bool) -> El {
        let m = k.ext::<Metrics>();
        let radius = size * k.radius.md / m.icon_xxl();
        let scale = size / self.side();
        let [x, y] = self.origin();
        let [width, height] = self.dimensions();
        let mut tile = el()
            .size(size, size)
            .fill(k.c.bg_base)
            .clip_rounded(radius)
            .child(
                el().pixels(&self.preview)
                    .size(width * scale, height * scale)
                    .absolute(-x * scale, -y * scale),
            );
        if border {
            tile.push_child(
                el().size(size, size)
                    .radius(radius)
                    .border(m.stroke(), k.c.border_base),
            );
        }
        el().size(size, size).fill(k.c.layer_01).child(tile)
    }
    pub(super) fn body(&self, k: &Kit, win: Win, width: f32, height: f32) -> El {
        let m = k.ext::<Metrics>();
        let size = m
            .logo_crop()
            .min(width - m.space_20() * 2.0)
            .min(height - m.logo_controls())
            .max(m.space_1());
        let scale = self.side() / size;
        let [width, height] = self.dimensions();
        let preview = self
            .preview(k, size, true)
            .key("project-logo-crop")
            .cursor(rune::Cursor::Grab)
            .on_drag(move |d: &mut Desktop, p, _| {
                let Some(crop) = current(d, win) else { return };
                if p.phase == Phase::Down {
                    p.set_data_xy(crop.center);
                }
                let [x, y] = p.data_xy();
                crop.adjust(
                    crop.zoom,
                    [x - p.dx * scale / width, y - p.dy * scale / height],
                );
            })
            .on_wheel(move |d: &mut Desktop, p, _| {
                if let Some(crop) = current(d, win) {
                    crop.adjust(crop.zoom * (1.0 + p.dy * 0.01).clamp(0.5, 2.0), crop.center);
                }
                true
            });
        let zoom = |label, name, factor, enabled| {
            Button::new(ButtonKind::Secondary, label)
                .state(if enabled {
                    State::Rest
                } else {
                    State::Disabled
                })
                .build_on_card(k)
                .label(name)
                .on_press(move |d: &mut Desktop, _: &mut Tx| {
                    if let Some(crop) = current(d, win) {
                        crop.adjust(crop.zoom * factor, crop.center);
                    }
                })
        };
        let help = text(tr!("Drag to reposition, scroll to zoom"))
            .font(m.popover_text(m.caption()))
            .color(k.c.text_muted)
            .grow(1.0)
            .shrink()
            .wrap();
        let controls = row()
            .center_y()
            .w_full()
            .gap(m.space_8())
            .child(self.preview(k, m.icon_xxl(), false))
            .child(help)
            .child(zoom("−", tr!("Zoom Out"), 1.0 / 1.2, self.zoom > 1.0))
            .child(zoom("+", tr!("Zoom In"), 1.2, self.zoom < 5.0));
        col()
            .items_center()
            .gap(m.space_12())
            .child(preview)
            .child(controls)
    }
}
