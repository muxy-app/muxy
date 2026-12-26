use std::fmt::Write;
use std::sync::Arc;

use gpui::{RenderImage, SharedString};
use image::{Frame, RgbaImage, imageops};

pub(crate) const SUFFIX: &str = "#cut";
const CENTER: f32 = 1.05;
const RADIUS: f32 = 0.72;
const SOFT_EDGE: f32 = 0.05;
const BITMAP_SIDE: u32 = 32;

pub(crate) fn path(whole: &str) -> SharedString {
    format!("{whole}{SUFFIX}").into()
}

pub(crate) fn svg(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let document = roxmltree::Document::parse_with_options(text, options).ok()?;
    let root = document.root_element();
    let start = root.first_child()?.range().start;
    let end = root.last_child()?.range().end;
    let [x, y, width, height] = view_box(root)?;
    let side = width.max(height);
    let center_x = x + width / 2.0 + side * (CENTER - 0.5);
    let center_y = y + height / 2.0 + side * (CENTER - 0.5);
    let radius = side * RADIUS;
    let mut cut = String::with_capacity(text.len() + 320);
    cut.push_str(&text[..start]);
    let _ = write!(
        cut,
        r##"<mask id="muxy-cut" maskUnits="userSpaceOnUse" x="{x}" y="{y}" width="{width}" height="{height}"><rect x="{x}" y="{y}" width="{width}" height="{height}" fill="#fff" stroke="none"/><circle cx="{center_x}" cy="{center_y}" r="{radius}" fill="#000" stroke="none"/></mask><g mask="url(#muxy-cut)">"##
    );
    cut.push_str(&text[start..end]);
    cut.push_str("</g>");
    cut.push_str(&text[end..]);
    Some(cut.into_bytes())
}

fn view_box(root: roxmltree::Node<'_, '_>) -> Option<[f32; 4]> {
    let sides = if let Some(value) = root.attribute("viewBox") {
        let numbers: Vec<f32> = value
            .split(|character: char| character == ',' || character.is_whitespace())
            .filter(|part| !part.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        numbers.try_into().ok()?
    } else {
        let side = |name| {
            root.attribute(name)?
                .trim()
                .trim_end_matches("px")
                .parse()
                .ok()
        };
        [0.0, 0.0, side("width")?, side("height")?]
    };
    let valid =
        sides.iter().all(|value: &f32| value.is_finite()) && sides[2] > 0.0 && sides[3] > 0.0;
    valid.then_some(sides)
}

pub fn image(image: &gpui::Image) -> Option<gpui::Image> {
    (image.format() == gpui::ImageFormat::Svg)
        .then(|| svg(image.bytes()))
        .flatten()
        .map(|bytes| gpui::Image::from_bytes(gpui::ImageFormat::Svg, bytes))
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "Icons are at most 32 pixels here"
)]
pub fn bitmap(image: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = image.size(0);
    let width = u32::try_from(size.width.0).ok()?;
    let height = u32::try_from(size.height.0).ok()?;
    let source = RgbaImage::from_raw(width, height, image.as_bytes(0)?.to_vec())?;
    let longer = width.max(height);
    let mut icon = if longer > BITMAP_SIDE {
        let scaled = |side: u32| (side * BITMAP_SIDE).div_ceil(longer).max(1);
        imageops::thumbnail(&source, scaled(width), scaled(height))
    } else {
        source
    };
    let (width, height) = (icon.width() as f32, icon.height() as f32);
    let extent = width.max(height);
    let offset = CENTER - 0.5;
    for (x, y, pixel) in icon.enumerate_pixels_mut() {
        let dx = (x as f32 + 0.5 - width / 2.0) / extent - offset;
        let dy = (y as f32 + 0.5 - height / 2.0) / extent - offset;
        let distance = dx.hypot(dy);
        let kept = ((distance - RADIUS) / SOFT_EDGE + 0.5).clamp(0.0, 1.0);
        pixel.0[3] = (f32::from(pixel.0[3]) * kept).round() as u8;
    }
    Some(Arc::new(RenderImage::new([Frame::new(icon)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon::{ICONS, svg::within_budget};
    use gpui::AssetSource as _;

    fn alpha(image: &RenderImage) -> Vec<u8> {
        image
            .as_bytes(0)
            .expect("one frame")
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[3])
            .collect()
    }

    #[gpui::test]
    fn every_icon_keeps_its_drawing_outside_the_cut_and_nothing_inside(
        cx: &mut gpui::TestAppContext,
    ) {
        let assets = crate::assets::Assets::default();
        for icon in &ICONS {
            let whole = assets.load(icon.path).expect("load").expect("icon");
            let cut = assets
                .load(&format!("{}{SUFFIX}", icon.path))
                .expect("load")
                .expect("cut icon");
            assert!(within_budget(&cut), "{}", icon.name);
            let [whole, cut] = [whole, cut].map(|bytes| {
                let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, bytes.into_owned());
                let image = cx
                    .update(|cx| image.to_image_data(cx.svg_renderer()))
                    .expect("renders");
                (image.size(0).width.0, alpha(&image))
            });
            assert_eq!(whole.0, cut.0);
            let side = usize::try_from(whole.0).expect("small");
            let mut kept = [0_u32; 2];
            for (index, (before, after)) in whole.1.iter().zip(&cut.1).enumerate() {
                let place = |pixel: usize| f32::from(u16::try_from(pixel).expect("small"));
                let at = |pixel: usize| (place(pixel) + 0.5) / place(side) - CENTER;
                let distance = at(index % side).hypot(at(index / side));
                if distance > RADIUS + 0.05 {
                    kept[0] += u32::from(*before);
                    kept[1] += u32::from(*after);
                } else if distance < RADIUS - 0.05 {
                    assert_eq!(*after, 0, "{}", icon.name);
                }
            }
            let [before, after] = kept;
            assert!(before > 0, "{}", icon.name);
            assert!(before.abs_diff(after) * 50 <= before, "{}", icon.name);
        }
    }

    #[test]
    fn a_website_icon_shrinks_and_loses_only_the_corner() {
        let source = RgbaImage::from_pixel(64, 64, image::Rgba([9, 8, 7, 255]));
        let cut = bitmap(&RenderImage::new([Frame::new(source)])).expect("cut");
        assert_eq!(cut.size(0).width.0, 32);
        let alpha = alpha(&cut);
        assert_eq!(alpha[0], 255);
        assert_eq!(alpha[31 * 32 + 31], 0);
    }
}
