use crate::l10n::tr;
use crate::model::AppModel;
use crate::views::overlays::{Mark, Overlay, OverlayView};
use muxy_app_core::{ProjectId, ProjectStatus};
use muxy_desktop_core::logo::load;
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Color, Context, Entity, IntoElement, Point, RenderImage, Window,
    point, px,
};
use muxy_ui::{
    Align, BorderWidth, Justify, Length, LiveRegion, Paint, ScrollInfo, Sides, Space, Stack,
    TextStyle, navigation,
};
use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) type Cache = HashMap<ProjectId, (Arc<[u8]>, Arc<runtime::Image>)>;

pub(crate) struct Cropper {
    project: ProjectId,
    source: image::RgbaImage,
    preview: Entity<PreviewImage>,
    crop: Crop,
    drag: muxy_ui::PanState,
    error: Option<String>,
}

struct PreviewImage {
    image: Arc<RenderImage>,
}

#[derive(Clone, Copy)]
struct Crop {
    width: f32,
    height: f32,
    zoom: f32,
    offset: Point<f32>,
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Crop dimensions are bounded to 1024 pixels"
)]
impl Crop {
    fn scale(self) -> f32 {
        self.zoom / self.width.min(self.height)
    }
    fn clamp(&mut self) {
        let scale = self.scale();
        let x = (self.width * scale - 1.0) / 2.0;
        let y = (self.height * scale - 1.0) / 2.0;
        self.offset.x = self.offset.x.clamp(-x, x);
        self.offset.y = self.offset.y.clamp(-y, y);
    }
    fn zoom(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(1.0, 5.0);
        self.clamp();
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn rectangle(self) -> (u32, u32, u32) {
        let side = (1.0 / self.scale()).round().max(1.0) as u32;
        let x = ((self.width - side as f32) / 2.0 - self.offset.x / self.scale())
            .round()
            .max(0.0) as u32;
        let y = ((self.height - side as f32) / 2.0 - self.offset.y / self.scale())
            .round()
            .max(0.0) as u32;
        (
            x.min(self.width as u32 - side),
            y.min(self.height as u32 - side),
            side,
        )
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Source dimensions are bounded to 1024 pixels"
)]
impl Cropper {
    pub(crate) fn new(project: ProjectId, source: image::RgbaImage, cx: &mut runtime::App) -> Self {
        let crop = Crop {
            width: source.width() as f32,
            height: source.height() as f32,
            zoom: 1.0,
            offset: point(0.0, 0.0),
        };
        let image = crate::views::render_image(source.clone());
        Self {
            project,
            source,
            preview: cx.new(|cx| {
                cx.on_release(|preview: &mut PreviewImage, cx| {
                    let image = preview.image.clone();
                    cx.defer(move |cx| cx.drop_image(image, None));
                })
                .detach();
                PreviewImage {
                    image: Arc::new(image),
                }
            }),
            crop,
            drag: muxy_ui::PanState::default(),
            error: None,
        }
    }

    fn encode(&self) -> Result<Arc<[u8]>, String> {
        let (x, y, side) = self.crop.rectangle();
        let cropped = image::imageops::crop_imm(&self.source, x, y, side, side).to_image();
        let resized =
            image::imageops::resize(&cropped, 256, 256, image::imageops::FilterType::Lanczos3);
        let mut bytes = Cursor::new(Vec::new());
        resized
            .write_to(&mut bytes, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        Ok(bytes.into_inner().into())
    }
}

impl AppModel {
    pub(crate) fn sync_project_logos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut retired = Vec::new();
        self.project_logos.retain(|id, (_, image)| {
            let keep = self
                .state
                .project(*id)
                .is_some_and(|project| project.logo.is_some());
            if !keep {
                retired.push(image.clone());
            }
            keep
        });
        for project in self.state.projects() {
            let Some(logo) = &project.logo else {
                continue;
            };
            if let Some((cached, _)) = self.project_logos.get_mut(&project.id)
                && (Arc::ptr_eq(cached, logo) || cached == logo)
            {
                *cached = logo.clone();
                continue;
            }
            if let Some((_, previous)) = self.project_logos.insert(
                project.id,
                (
                    logo.clone(),
                    Arc::new(runtime::Image::from_bytes(
                        runtime::ImageFormat::Png,
                        logo.to_vec(),
                    )),
                ),
            ) {
                retired.push(previous);
            }
        }
        for image in retired {
            if self
                .project_logos
                .values()
                .any(|(_, active)| active.id() == image.id())
            {
                continue;
            }
            if let Some(decoded) = image.clone().get_render_image(window, cx) {
                cx.drop_image(decoded, Some(window));
            }
            image.remove_asset(cx);
        }
    }

    pub(crate) fn choose_project_logo(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        self.choose_project_logo_with(project, prompt, cx);
    }

    pub(crate) fn choose_project_logo_with<F>(
        &mut self,
        project: ProjectId,
        prompt: impl FnOnce(Option<&Path>, &mut Context<Self>) -> F,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<Option<PathBuf>, String>> + 'static,
    {
        let Some(target) = self
            .state
            .project(project)
            .filter(|project| project.status() == ProjectStatus::Available)
        else {
            return;
        };
        let directory = target
            .server_id
            .is_local()
            .then_some(target.directory.as_path());
        let result = prompt(directory, cx);
        self.project_logo_task = Some(cx.spawn(async move |model, cx| {
            let path = match result.await {
                Ok(path) => path,
                Err(error) => {
                    let _ = model.update(cx, |model, cx| {
                        model.fail(tr!("Could not choose logo: %@", error).to_string(), cx);
                    });
                    None
                }
            };
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { load(&path) })
                .await;
            let _ = model.update(cx, |model, cx| {
                if model.overlay.is_some()
                    || !model
                        .state
                        .project(project)
                        .is_some_and(|project| project.status() == ProjectStatus::Available)
                {
                    return;
                }
                match result {
                    Ok(source) => {
                        let cropper = Cropper::new(project, source, cx);
                        model.open_overlay(Overlay::ProjectLogo(cropper), cx);
                        model.focus_owner.request(&model.overlay_focus);
                        cx.notify();
                    }
                    Err(error) => {
                        model.fail(tr!("Could not load logo: %@", error).to_string(), cx);
                    }
                }
            });
        }));
    }

    fn zoom_project_logo(&mut self, factor: f32, cx: &mut Context<Self>) {
        if let Some(Overlay::ProjectLogo(cropper)) = &mut self.overlay {
            cropper.crop.zoom(factor);
            cx.notify();
        }
    }

    fn apply_project_logo(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::ProjectLogo(cropper)) = &self.overlay else {
            return;
        };
        let project = cropper.project;
        let result = cropper.encode();
        match result {
            Ok(logo)
                if self.edit_project(
                    |state| state.set_project_logo(project, Some(logo.clone())),
                    cx,
                ) =>
            {
                self.dismiss_overlay(cx);
            }
            Ok(_) => {
                if let Some(Overlay::ProjectLogo(cropper)) = &mut self.overlay {
                    cropper.error.clone_from(&self.error);
                }
            }
            Err(error) => {
                if let Some(Overlay::ProjectLogo(cropper)) = &mut self.overlay {
                    cropper.error = Some(error);
                }
            }
        }
    }
}

fn prompt(
    directory: Option<&Path>,
    cx: &mut Context<AppModel>,
) -> runtime::Task<Result<Option<PathBuf>, String>> {
    if let Some(directory) = directory {
        let (sender, receiver) = async_channel::bounded(1);
        let dialog =
            muxy_ui::dialog::choose_file(cx, &tr!("Choose Logo"), directory, move |path| {
                let _ = sender.try_send(path);
            });
        return cx.spawn(async move |_, _| {
            let _dialog = dialog.map_err(|error| error.to_string())?;
            receiver
                .recv()
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())
        });
    }
    let result = cx.prompt_for_paths(runtime::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(tr!("Choose Logo")),
    });
    cx.spawn(async move |_, _| {
        result
            .await
            .map_err(|error| error.to_string())?
            .map(|paths| paths.and_then(|paths| paths.into_iter().next()))
            .map_err(|error| error.to_string())
    })
}

fn preview(
    style: &muxy_ui::Style,
    cropper: &Cropper,
    side: runtime::Pixels,
    radius: runtime::Pixels,
    background: Color,
    cx: &runtime::App,
) -> Stack {
    let scale = f32::from(side) * cropper.crop.scale();
    let width = px(cropper.crop.width * scale);
    let height = px(cropper.crop.height * scale);
    Stack::block(style)
        .relative()
        .fixed()
        .size(side)
        .clip(true)
        .child(
            muxy_ui::Image::bitmap(style, cropper.preview.read(cx).image.clone())
                .into_element()
                .absolute()
                .width(width)
                .height(height)
                .left((side - width) / 2.0 + side * cropper.crop.offset.x)
                .top((side - height) / 2.0 + side * cropper.crop.offset.y),
        )
        .child(corner_mask(style, radius, background))
}

fn corner_mask(style: &muxy_ui::Style, radius: runtime::Pixels, color: Color) -> impl IntoElement {
    use muxy_ui::Segment;
    muxy_ui::Drawing::new(style, move |bounds, drawing| {
        for (origin, sx, sy) in [
            (bounds.origin, 1.0, 1.0),
            (point(bounds.right(), bounds.top()), -1.0, 1.0),
            (point(bounds.right(), bounds.bottom()), -1.0, -1.0),
            (point(bounds.left(), bounds.bottom()), 1.0, -1.0),
        ] {
            let p = |x: f32, y: f32| origin + point(radius * x * sx, radius * y * sy);
            drawing.fill(
                p(0.0, 0.0),
                [
                    Segment::Line(p(1.0, 0.0)),
                    Segment::Cubic {
                        end: p(0.0, 1.0),
                        first: p(0.447_715_25, 0.0),
                        second: p(0.0, 0.447_715_25),
                    },
                ],
                color,
            );
        }
    })
    .absolute()
    .inset(Sides::ALL, Length::ZERO)
}

impl OverlayView for Cropper {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(self, model, window, cx)
    }
}

fn render(
    cropper: &Cropper,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let width = m
        .scaled(300.0)
        .min((window.viewport_size().width - px(16.0)).max(px(1.0)));
    let side = m
        .scaled(240.0)
        .min((width - m.spacing8() * 2.0).max(px(1.0)))
        .min((window.viewport_size().height - m.scaled(180.0)).max(px(1.0)));
    let style = &model.style();
    let popover = muxy_ui::popover::Popover::new(style);
    popover
        .backdrop(
            popover
                .modal(
                    window.viewport_size(),
                    "project-logo-dialog",
                    tr!("Project Logo"),
                    width,
                )
                .test_selector(|| "project-logo-cropper".into())
                .padding_on(Sides::TOP, Space::S6)
                .gap(Space::S6)
                .track_focus(&model.overlay_focus)
                .on_key_down(cx.listener(|model, event: &runtime::KeyDownEvent, _, cx| {
                    match event.keystroke.key.as_str() {
                        "escape" => model.dismiss_overlay(cx),
                        "enter" => model.apply_project_logo(cx),
                        _ => {}
                    }
                }))
                .child(popover.modal_title(tr!("Crop Logo")))
                .child(
                    Stack::new(style)
                        .fixed()
                        .justify(Justify::Center)
                        .child(crop_surface(cropper, side, model, cx)),
                )
                .child(
                    Stack::new(style)
                        .align(Align::Center)
                        .gap(Space::S4)
                        .child(preview(
                            style,
                            cropper,
                            m.icon_xxl(),
                            m.radius_md(),
                            theme.raised(),
                            cx,
                        ))
                        .child(
                            Stack::block(style)
                                .flexible()
                                .min_width(Length::ZERO)
                                .text_style(TextStyle::CAPTION)
                                .text_paint(Paint::FgMuted)
                                .child(tr!("Drag to reposition, scroll to zoom")),
                        )
                        .child(
                            muxy_ui::controls::Button::new(
                                style,
                                "settings-button-logo-zoom-out",
                                "−",
                            )
                            .named(&tr!("Zoom Out"))
                            .enabled(cropper.crop.zoom > 1.0)
                            .on_activate(cx.listener(
                                |model, _, _, cx| {
                                    model.zoom_project_logo(1.0 / 1.2, cx);
                                },
                            )),
                        )
                        .child(
                            muxy_ui::controls::Button::new(
                                style,
                                "settings-button-logo-zoom-in",
                                "+",
                            )
                            .named(&tr!("Zoom In"))
                            .enabled(cropper.crop.zoom < 5.0)
                            .on_activate(
                                cx.listener(|model, _, _, cx| model.zoom_project_logo(1.2, cx)),
                            ),
                        ),
                )
                .children(cropper.error.as_ref().map(|error| {
                    Stack::block(style)
                        .id("project-logo-error")
                        .text_paint(Paint::Danger)
                        .label(error.clone())
                        .live_region(LiveRegion::Assertive)
                        .child(error.clone())
                }))
                .child(footer(model, cx)),
        )
        .into_any_element()
}

fn crop_surface(
    cropper: &Cropper,
    side: runtime::Pixels,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> impl IntoElement {
    let theme = &model.theme;
    let radius = model
        .style()
        .radius(navigation::mark_radius(&model.style(), side));
    let owner = cx.weak_entity();
    preview(&model.style(), cropper, side, radius, theme.raised(), cx)
        .child(
            Stack::block(&model.style())
                .absolute()
                .inset(Sides::ALL, Length::ZERO)
                .radius(navigation::mark_radius(&model.style(), side))
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border),
        )
        .id("project-logo-crop")
        .background(Paint::Bg)
        .cursor(muxy_ui::Cursor::PointingHand)
        .pan(
            &cropper.drag,
            move |cx| {
                let owner = owner.upgrade()?;
                let Some(Overlay::ProjectLogo(cropper)) = &owner.read(cx).overlay else {
                    return None;
                };
                Some(cropper.crop.offset)
            },
            side,
            cx.listener(|model, offset: &Point<f32>, _, cx| {
                if let Some(Overlay::ProjectLogo(cropper)) = &mut model.overlay {
                    cropper.crop.offset = *offset;
                    cropper.crop.clamp();
                    cx.notify();
                }
            }),
        )
        .on_scroll(cx.listener(|model, event: &ScrollInfo, _, cx| {
            let delta = f32::from(event.delta.pixel_delta(px(20.0)).y);
            model.zoom_project_logo((1.0 + delta * 0.01).clamp(0.5, 2.0), cx);
            cx.stop_propagation();
        }))
}

fn footer(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let style = &model.style();
    muxy_ui::popover::Popover::new(style)
        .modal_footer()
        .justify(Justify::SpaceBetween)
        .child(
            muxy_ui::controls::Button::new(style, "settings-button-logo-cancel", &tr!("Cancel"))
                .kind(muxy_ui::controls::ButtonKind::Ghost)
                .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx)))
                .test_selector(|| "logo-cancel".into()),
        )
        .child(apply_button(model, cx))
}

fn apply_button(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    muxy_ui::controls::Button::new(&model.style(), "settings-button-logo-apply", &tr!("Apply"))
        .kind(muxy_ui::controls::ButtonKind::Primary)
        .on_activate(cx.listener(|model, _, _, cx| model.apply_project_logo(cx)))
        .test_selector(|| "logo-apply".into())
}
