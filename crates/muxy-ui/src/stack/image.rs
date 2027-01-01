use super::{Image, Options, Stack, StackState};
use crate::icon::Icon;
use crate::{Color, Length, Paint, Radius, Style};
use gpui::{
    App, Bounds, Global, ImageSource, IntoElement, IsZero, ObjectFit, ParentElement, Pixels,
    RenderImage, Resource, SharedString, Size, Styled, StyledImage, TransformationMatrix, Window,
    canvas, div, img, px, size,
};
use image::{Frame, RgbaImage};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Bitmap(Arc<RenderImage>);

impl Bitmap {
    pub(crate) fn into_texture(self) -> Arc<RenderImage> {
        self.0
    }

    pub fn from_rgba(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Self> {
        let pixels = u64::from(width) * u64::from(height);
        if pixels == 0 || pixels.checked_mul(4)? != rgba.len() as u64 {
            return None;
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let buffer = RgbaImage::from_raw(width, height, rgba)?;
        Some(Self(Arc::new(RenderImage::new([Frame::new(buffer)]))))
    }
}

impl From<Arc<RenderImage>> for Bitmap {
    fn from(image: Arc<RenderImage>) -> Self {
        Self(image)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageFit {
    Contain,
    Cover,
    Fill,
    ScaleDown,
    None,
}

impl ImageFit {
    fn resolve(self) -> ObjectFit {
        match self {
            Self::Contain => ObjectFit::Contain,
            Self::Cover => ObjectFit::Cover,
            Self::Fill => ObjectFit::Fill,
            Self::ScaleDown => ObjectFit::ScaleDown,
            Self::None => ObjectFit::None,
        }
    }

    fn svg_bounds(self, bounds: Bounds<Pixels>, source: Size<Pixels>) -> Bounds<Pixels> {
        let x = bounds.size.width / source.width;
        let y = bounds.size.height / source.height;
        let scale = match self {
            Self::Contain => x.min(y),
            Self::Cover => x.max(y),
            Self::ScaleDown => x.min(y).min(1.0),
            Self::Fill => return bounds,
            Self::None => return Bounds::new(bounds.origin, source),
        };
        Bounds::centered_at(bounds.center(), source.map(|dimension| dimension * scale))
    }
}

#[derive(Default)]
struct SvgSizes(HashMap<SharedString, Option<Size<Pixels>>>);

impl Global for SvgSizes {}

fn svg_size(path: &SharedString, cx: &mut App) -> Option<Size<Pixels>> {
    if let Some(cached) = cx
        .try_global::<SvgSizes>()
        .and_then(|sizes| sizes.0.get(path))
    {
        return *cached;
    }
    let dimensions = load_svg_size(path, cx);
    cx.default_global::<SvgSizes>()
        .0
        .insert(path.clone(), dimensions);
    dimensions
}

fn load_svg_size(path: &str, cx: &App) -> Option<Size<Pixels>> {
    let bytes = cx.asset_source().load(path).ok()??;
    let intrinsic = usvg::Tree::from_data(&bytes, &usvg::Options::default())
        .ok()?
        .size();
    Some(size(px(intrinsic.width()), px(intrinsic.height())))
}

fn paint_svg(
    path: SharedString,
    color: Color,
    fit: ImageFit,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if bounds.size.is_zero() {
        return;
    }
    let Some(source) = svg_size(&path, cx) else {
        return;
    };
    let fitted = fit.svg_bounds(bounds, source);
    let transform = if fit == ImageFit::Fill {
        let native_height = bounds.size.width * (source.height / source.width);
        let center = bounds.center().scale(window.scale_factor());
        TransformationMatrix::unit()
            .translate(center)
            .scale(size(1.0, bounds.size.height / native_height))
            .translate(-center)
    } else {
        TransformationMatrix::unit()
    };
    let _ = window.paint_svg(fitted, path, None, transform, color, cx);
}

pub(super) enum Source {
    Image(ImageSource),
    Svg(SharedString, Color),
}

impl Image {
    #[track_caller]
    fn new(style: &Style, source: Source) -> Self {
        Self {
            style: style.clone(),
            element: div().overflow_hidden(),
            options: Options::default(),
            source,
            fit: ImageFit::Contain,
            radius: gpui::Corners::default(),
        }
    }

    #[track_caller]
    pub fn snapshot<T: Into<Bitmap>>(
        style: &Style,
        data: T,
        radius: Radius,
    ) -> impl IntoElement + use<T> {
        Self::snapshot_on(style, data, crate::Sides::ALL, radius)
    }

    #[track_caller]
    pub fn snapshot_on<T: Into<Bitmap>>(
        style: &Style,
        data: T,
        sides: crate::Sides,
        radius: Radius,
    ) -> impl IntoElement + use<T> {
        let radius = style.radius(radius);
        let mut image = img(data.into().0).absolute().size_full();
        if sides.contains(crate::Sides::TOP) {
            image = image.rounded_t(radius);
        }
        if sides.contains(crate::Sides::BOTTOM) {
            image = image.rounded_b(radius);
        }
        image
    }

    #[track_caller]
    pub fn bitmap(style: &Style, data: impl Into<Bitmap>) -> Self {
        Self::new(style, Source::Image(data.into().0.into()))
    }

    #[track_caller]
    pub fn encoded(style: &Style, data: Arc<crate::runtime::Image>) -> Self {
        Self::new(style, Source::Image(data.into()))
    }

    #[track_caller]
    pub fn asset(style: &Style, path: impl Into<SharedString>) -> Self {
        let resource = Resource::Embedded(path.into());
        Self::new(style, Source::Image(ImageSource::Resource(resource)))
    }

    #[track_caller]
    pub fn svg(style: &Style, path: impl Into<SharedString>, paint: impl Into<Paint>) -> Self {
        Self::new(style, Source::Svg(path.into(), style.paint(paint)))
    }

    #[track_caller]
    pub fn icon(style: &Style, icon: Icon, paint: impl Into<Paint>) -> Self {
        Self::svg(style, icon.path(), paint).size(style.metrics.icon_md())
    }

    #[track_caller]
    pub fn named_icon(style: &Style, name: &str, paint: impl Into<Paint>) -> Option<Self> {
        Some(Self::icon(style, Icon::named(name)?, paint))
    }
}

impl<S: StackState> Image<S> {
    pub fn size(self, side: impl Into<Length>) -> Self {
        let side = side.into();
        self.width(side).height(side)
    }

    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn radius(self, radius: Radius) -> Self {
        self.radius_on(crate::Sides::ALL, radius)
    }

    pub fn radius_on(mut self, sides: crate::Sides, radius: Radius) -> Self {
        let radius = self.style.radius(radius);
        for (corner, vertical, horizontal) in [
            (
                &mut self.radius.top_left,
                crate::Sides::TOP,
                crate::Sides::LEFT,
            ),
            (
                &mut self.radius.top_right,
                crate::Sides::TOP,
                crate::Sides::RIGHT,
            ),
            (
                &mut self.radius.bottom_left,
                crate::Sides::BOTTOM,
                crate::Sides::LEFT,
            ),
            (
                &mut self.radius.bottom_right,
                crate::Sides::BOTTOM,
                crate::Sides::RIGHT,
            ),
        ] {
            if sides.contains(vertical) || sides.contains(horizontal) {
                *corner = radius;
            }
        }
        self
    }
}

impl<S: StackState> IntoElement for Image<S> {
    type Element = Stack<S>;

    fn into_element(self) -> Self::Element {
        let element = match self.source {
            Source::Image(source) => self.element.child(
                img(source)
                    .size_full()
                    .object_fit(self.fit.resolve())
                    .rounded_tl(self.radius.top_left)
                    .rounded_tr(self.radius.top_right)
                    .rounded_bl(self.radius.bottom_left)
                    .rounded_br(self.radius.bottom_right),
            ),
            Source::Svg(path, color) => self.element.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        paint_svg(path, color, self.fit, bounds, window, cx);
                    },
                )
                .size_full(),
            ),
        };
        Stack {
            style: self.style,
            element,
            options: self.options,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct BrokenSvgs(AtomicUsize);

    impl gpui::AssetSource for BrokenSvgs {
        fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
            if matches!(path, "missing.svg" | "invalid.svg") {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
            Ok((path == "invalid.svg").then_some(Cow::Borrowed(b"<svg")))
        }

        fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn missing_and_malformed_svgs_are_loaded_only_once_per_path() {
        let assets = Arc::new(BrokenSvgs::default());
        let mut cx = gpui::HeadlessAppContext::with_asset_source(
            Arc::new(gpui::NoopTextSystem),
            assets.clone(),
        );
        for path in ["missing.svg", "invalid.svg"] {
            let path = SharedString::from(path);
            for _ in 0..2 {
                assert_eq!(cx.update(|cx| svg_size(&path, cx)), None);
            }
        }
        assert_eq!(assets.0.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn bitmap_rejects_bad_dimensions_and_swaps_red_and_blue_without_premultiplying_alpha() {
        let pixels = [12, 72, 254, 118, 230, 15, 2, 0];
        let bitmap = Bitmap::from_rgba(2, 1, pixels.to_vec()).expect("two pixels");
        assert_eq!(
            bitmap.0.as_bytes(0).expect("first frame"),
            [254, 72, 12, 118, 2, 15, 230, 0]
        );
        for (width, height) in [(0, 0), (1, 1), (2, 2), (u32::MAX, u32::MAX)] {
            assert!(Bitmap::from_rgba(width, height, pixels.to_vec()).is_none());
        }
    }
}
