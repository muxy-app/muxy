use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use image::ImageDecoder;
use muxy_core::tr;

const MAX_SIDE: u32 = 8192;
const MAX_DECODED: u64 = 64 * 1024 * 1024;

pub fn load(path: &Path) -> Result<image::RgbaImage, String> {
    const MAX_FILE: u64 = 20 * 1024 * 1024;
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(tr!("Choose an image smaller than 20 MB.").to_string());
    }
    decode(&bytes)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<image::RgbaImage, String> {
    if image::guess_format(bytes).is_err() {
        return rasterize_svg(bytes);
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unsupported())?;
    let (width, height) = decoder.dimensions();
    if decoder.total_bytes() > MAX_DECODED || u64::from(width) * u64::from(height) > MAX_DECODED / 4
    {
        return Err(unsupported());
    }
    let orientation = decoder.orientation().map_err(|error| error.to_string())?;
    let mut image =
        image::DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    image.apply_orientation(orientation);
    if image.width() == 0 || image.height() == 0 {
        return Err(tr!("The image is empty.").to_string());
    }
    if image.width() <= 1024 && image.height() <= 1024 {
        return Ok(image.into_rgba8());
    }
    Ok(image.thumbnail(1024, 1024).to_rgba8())
}

fn unsupported() -> String {
    tr!("Choose a PNG, JPEG, GIF, WebP, or SVG image up to 8192 pixels and 64 MB decoded.")
        .to_string()
}

fn system_fonts() -> Arc<resvg::usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = resvg::usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            Arc::new(fonts)
        })
        .clone()
}

fn fits_decode_limits(kind: &resvg::usvg::ImageKind) -> bool {
    use resvg::usvg::ImageKind;
    let (ImageKind::JPEG(data)
    | ImageKind::PNG(data)
    | ImageKind::GIF(data)
    | ImageKind::WEBP(data)) = kind
    else {
        return true;
    };
    let dimensions = image::ImageReader::new(Cursor::new(data.as_slice()))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok());
    let Some((width, height)) = dimensions else {
        return false;
    };
    width <= MAX_SIDE
        && height <= MAX_SIDE
        && u64::from(width) * u64::from(height) * 4 <= MAX_DECODED
}

fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1f, 0x8b])
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Both sides are clamped to 1..=1024 before the cast"
)]
fn rasterize_svg(bytes: &[u8]) -> Result<image::RgbaImage, String> {
    use resvg::{tiny_skia, usvg};
    const SIDE: f32 = 1024.0;
    if is_gzip(bytes) {
        return Err(unsupported());
    }
    let mut options = usvg::Options::default();
    let select_font = usvg::FontResolver::default_font_selector();
    options.font_resolver.select_font = Box::new(move |font, fonts| {
        if fonts.is_empty() {
            *fonts = system_fonts();
        }
        select_font(font, fonts)
    });
    let resolve_data = usvg::ImageHrefResolver::default_data_resolver();
    options.image_href_resolver.resolve_data = Box::new(move |mime, data, svg_options| {
        if is_gzip(&data) {
            return None;
        }
        resolve_data(mime, data, svg_options).filter(fits_decode_limits)
    });
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_data(bytes, &options).map_err(|_| unsupported())?;
    let size = tree.size();
    let scale = SIDE / size.width().max(size.height());
    let width = (size.width() * scale).round().clamp(1.0, SIDE) as u32;
    let height = (size.height() * scale).round().clamp(1.0, SIDE) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| tr!("The image is empty.").to_string())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    image::RgbaImage::from_raw(width, height, pixels).ok_or_else(unsupported)
}

#[cfg(test)]
mod tests {
    use super::{load, rasterize_svg};

    #[test]
    fn decode_rejects_oversized_pixel_buffers_before_decoding() {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 4, image::Rgb([255, 0, 0]))
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .expect("jpeg fixture");
        let original = jpeg.into_inner();
        let frame = original
            .windows(2)
            .position(|bytes| bytes == [0xff, 0xc0])
            .expect("frame header");
        for (width, height) in [(8192_u16, 8192_u16), (4096, 4097)] {
            let mut bytes = original.clone();
            bytes[frame + 5..frame + 7].copy_from_slice(&height.to_be_bytes());
            bytes[frame + 7..frame + 9].copy_from_slice(&width.to_be_bytes());
            let dimensions = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format()
                .expect("format")
                .into_dimensions()
                .expect("dimensions");
            assert_eq!(dimensions, (u32::from(width), u32::from(height)));
            assert_eq!(super::decode(&bytes), Err(super::unsupported()));
        }
    }

    #[test]
    fn load_draws_svg_bounded_whatever_size_it_declares() {
        let file = tempfile::Builder::new()
            .suffix(".svg")
            .tempfile()
            .expect("file");
        std::fs::write(
            file.path(),
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="1000000" height="1000"><rect width="1000000" height="1000" fill="red"/></svg>"#,
        )
        .expect("write");
        let image = load(file.path()).expect("svg");
        assert_eq!((image.width(), image.height()), (1024, 1));
        assert!(image.pixels().any(|pixel| pixel.0[3] != 0));
    }

    #[test]
    fn svg_draws_embedded_images_within_limits_but_not_linked_or_gzipped_ones() {
        let red = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#;
        let file = tempfile::Builder::new()
            .suffix(".svg")
            .tempfile()
            .expect("file");
        std::fs::write(file.path(), red).expect("write");
        let svg = |href: &str| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image href="{href}" width="4" height="4" preserveAspectRatio="none"/></svg>"#
            )
        };
        let opaque = |href: &str| {
            rasterize_svg(svg(href).as_bytes())
                .expect("svg")
                .pixels()
                .any(|pixel| pixel.0[3] != 0)
        };
        let embedded = format!(
            "data:image/svg+xml;base64,{}",
            muxy_core::base64::encode(red)
        );
        let gzipped = "data:image/svg+xml;base64,H4sIAAAAAAAC/22MSQ6AIAwAv9L0AZaoJwN8RpCS4BJorM9X7t4mmcnYdid49nI0hyxyLUSqOug0nDXRaIyhr0DQHIQdzggcc2Lp6G2Nq/wq2HIpDmsMSN72hX8BNPb9iWoAAAA=";
        let raster = |format: image::ImageFormat, width, height| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(width, height, image::Rgb([255, 0, 0]))
                .write_to(&mut bytes, format)
                .expect("encode");
            format!(
                "data:{};base64,{}",
                format.to_mime_type(),
                muxy_core::base64::encode(bytes.get_ref())
            )
        };
        assert!(opaque(&embedded));
        assert!(!opaque(gzipped));
        assert!(!opaque(&file.path().to_string_lossy()));
        assert!(opaque(&raster(image::ImageFormat::Png, 4, 1)));
        for format in [
            image::ImageFormat::Png,
            image::ImageFormat::Jpeg,
            image::ImageFormat::Gif,
            image::ImageFormat::WebP,
        ] {
            assert!(
                !opaque(&raster(format, super::MAX_SIDE + 1, 1)),
                "{format:?}"
            );
        }
        assert!(!opaque(&raster(image::ImageFormat::Png, 4096, 4097)));
    }
}
