use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use muxy_app_core::extensions::Extension;
use muxy_ui::components::IconGlyph;
use muxy_ui::controls::collection;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{self, Context, Pixels, RenderImage};
use muxy_ui::task::then;
use muxy_ui::{Align, BorderWidth, Justify, Paint, Radius, Sides, Stack};

use super::ExtensionsView;
use crate::extensions::pictures::{self, Size, Source};

pub(super) const MAX_SCREENSHOTS: usize = 6;

enum State {
    Loading(u64),
    Ready(Arc<RenderImage>),
    Missing,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Art {
    pub(super) icon: Option<Source>,
    pub(super) screenshots: Vec<Source>,
}

impl Art {
    pub(super) fn marketplace(icon: Option<&String>, screenshots: &[String]) -> Self {
        Self {
            icon: icon.cloned().map(Source::Marketplace),
            screenshots: screenshots
                .iter()
                .take(MAX_SCREENSHOTS)
                .cloned()
                .map(Source::Marketplace)
                .collect(),
        }
    }

    fn installed(extension: &Extension) -> Self {
        let listing = &extension.manifest.marketplace;
        let file = |path: &String| extension.resource(path).ok().map(Source::File);
        Self {
            icon: listing.icon.as_ref().and_then(file),
            screenshots: listing
                .screenshots
                .iter()
                .take(MAX_SCREENSHOTS)
                .filter_map(file)
                .collect(),
        }
    }
}

fn drop_later(images: Vec<Arc<RenderImage>>, cx: &mut runtime::App) {
    if !images.is_empty() {
        cx.defer(move |cx| {
            for image in images {
                cx.drop_image(image, None);
            }
        });
    }
}

#[derive(Default)]
pub(super) struct Pictures {
    loaded: RefCell<HashMap<(Source, Size), State>>,
    requests: std::cell::Cell<u64>,
    installed: RefCell<HashMap<(PathBuf, String), Art>>,
}

impl Pictures {
    pub(super) fn release(&self, cx: &mut runtime::App) {
        self.installed.borrow_mut().clear();
        self.forget(|_, _| true, cx);
    }

    pub(super) fn forget_files(&self, cx: &mut runtime::App) {
        self.installed.borrow_mut().clear();
        self.forget(|source, _| matches!(source, Source::File(_)), cx);
    }

    pub(super) fn forget_listed_screenshots(&self, cx: &mut runtime::App) {
        self.forget(
            |source, size| matches!(source, Source::Marketplace(_)) && *size != Size::Icon,
            cx,
        );
    }

    fn forget(&self, matches: impl Fn(&Source, &Size) -> bool, cx: &mut runtime::App) {
        let mut images = Vec::new();
        self.loaded.borrow_mut().retain(|(source, size), state| {
            if !matches(source, size) {
                return true;
            }
            if let State::Ready(image) = state {
                images.push(image.clone());
            }
            false
        });
        drop_later(images, cx);
    }

    pub(super) fn installed(&self, extension: &Extension) -> Art {
        self.installed
            .borrow_mut()
            .entry((extension.directory.clone(), extension.version.clone()))
            .or_insert_with(|| Art::installed(extension))
            .clone()
    }
}

impl ExtensionsView {
    pub(super) fn picture(
        &self,
        source: &Source,
        size: Size,
        cx: &Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let key = (source.clone(), size);
        let request = self.pictures.requests.get() + 1;
        {
            let mut loaded = self.pictures.loaded.borrow_mut();
            match loaded.get(&key) {
                Some(State::Ready(image)) => return Some(image.clone()),
                Some(State::Loading(_) | State::Missing) => return None,
                None => {
                    self.pictures.requests.set(request);
                    loaded.insert(key.clone(), State::Loading(request));
                }
            }
        }
        let source = source.clone();
        then(
            cx,
            async move {
                crate::extensions::io::pictures(move || {
                    pictures::load(&source, size).map(crate::views::render_image)
                })
                .await
            },
            move |view, result, cx| {
                let state = match result {
                    Ok(image) => State::Ready(Arc::new(image)),
                    Err(error) => {
                        crate::diagnostics::event(
                            "extension-picture-skipped",
                            format_args!("error={error}"),
                        );
                        State::Missing
                    }
                };
                let mut loaded = view.pictures.loaded.borrow_mut();
                if let Some(slot) = loaded
                    .get_mut(&key)
                    .filter(|slot| matches!(slot, State::Loading(owner) if *owner == request))
                {
                    *slot = state;
                } else if let State::Ready(image) = state {
                    drop_later(vec![image], cx);
                }
                cx.notify();
            },
        )
        .detach();
        None
    }

    pub(super) fn icon_tile(
        &self,
        source: Option<&Source>,
        side: Pixels,
        cx: &Context<Self>,
    ) -> Stack {
        let radius = side * 0.22;
        let tile = Stack::new(&self.style())
            .align(Align::Center)
            .fixed()
            .justify(Justify::Center)
            .size(side)
            .radius(Radius::px(f32::from(radius)));
        match source.and_then(|source| self.picture(source, Size::Icon, cx)) {
            Some(image) => tile.child(
                muxy_ui::Image::bitmap(&self.style(), image)
                    .fill()
                    .radius(Radius::px(f32::from(radius)))
                    .fit(muxy_ui::ImageFit::Contain),
            ),
            None => collection::artwork_well(tile)
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .child(IconGlyph::new(
                    Icon::Puzzle,
                    side * 0.5,
                    self.theme.fg_muted,
                )),
        }
    }

    pub(super) fn screenshot_fill(
        &self,
        source: Option<&Source>,
        size: Size,
        rounding: impl Fn(muxy_ui::Image) -> muxy_ui::Image,
        cx: &Context<Self>,
    ) -> runtime::AnyElement {
        use muxy_ui::runtime::IntoElement;
        match source.and_then(|source| self.picture(source, size, cx)) {
            Some(image) => rounding(
                muxy_ui::Image::bitmap(&self.style(), image)
                    .fill()
                    .fit(muxy_ui::ImageFit::Cover),
            )
            .into_any_element(),
            None => Stack::new(&self.style())
                .align(Align::Center)
                .fill()
                .justify(Justify::Center)
                .child(IconGlyph::new(
                    Icon::Image,
                    self.metrics.icon_xxl(),
                    self.theme.fg_dim,
                ))
                .into_any_element(),
        }
    }
}
