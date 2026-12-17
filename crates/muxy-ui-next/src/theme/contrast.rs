use rune::{
    Color,
    theme::{srgb_decode, srgb_encode},
};
use rune_kit::over;

pub(super) fn rgb8(c: Color) -> Color {
    let channel = |x| srgb_decode((srgb_encode(x) * 255.0).round() / 255.0);
    Color {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
        ..c
    }
}

pub(super) fn ratio(text: Color, surface: Color) -> f32 {
    let wcag = |a: f32, b: f32| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let raw = wcag(over(text, surface).luminance(), surface.luminance());
    let bg = rgb8(surface);
    raw.min(wcag(rgb8(over(text, bg)).luminance(), bg.luminance()))
}

pub(super) fn light_warning(icon: Color, surfaces: &[Color]) -> Color {
    let [r, g, b] = [icon.r, icon.g, icon.b].map(srgb_encode);
    if r <= g || g <= b {
        return rune_kit::legible_on_all(icon, surfaces, 4.5);
    }
    let at = |scale: f32| Color {
        r: srgb_decode(r * scale),
        g: srgb_decode(g * scale),
        b: srgb_decode(b * scale),
        ..icon
    };
    let (mut low, mut high) = (0., 1. / r);
    for _ in 0..16 {
        let mid = f32::midpoint(low, high);
        if surfaces.iter().all(|&bg| ratio(at(mid), bg) >= 4.5) {
            low = mid;
        } else {
            high = mid;
        }
    }
    if low > 0. {
        at(low)
    } else {
        rune_kit::legible_on_all(icon, surfaces, 4.5)
    }
}

pub(super) fn muted(fg: Color, surfaces: &[Color]) -> Color {
    let passes = |alpha| surfaces.iter().all(|&bg| ratio(fg.alpha(alpha), bg) >= 4.5);
    let (mut low, mut high) = (0.65, 1.0);
    if passes(low) {
        return fg.alpha(low);
    }
    for _ in 0..16 {
        let mid = f32::midpoint(low, high);
        if passes(mid) {
            high = mid;
        } else {
            low = mid;
        }
    }
    fg.alpha(high)
}

#[cfg(test)]
#[test]
fn text_meets_aa_on_every_bundled_surface() {
    use crate::ButtonKind::{Danger, Ghost, Primary, Secondary};

    for &(name, source) in super::THEMES {
        let k = super::ColorScheme::parse(source).kit(super::Metrics::new(1.0));
        let c = k.c;
        let check = |role, text, surface| {
            let contrast = ratio(text, surface);
            assert!(
                contrast >= 4.5,
                "{name} {role} on {} reaches {contrast}",
                surface.hex()
            );
        };
        for bg in [c.bg_base, c.layer_01, c.layer_02, c.layer_03] {
            check("fg", c.text_base, bg);
            check("fg_muted", c.text_muted, bg);
            check("accent", c.text_accent, bg);
            let matched = k.ext::<super::Colors>().selected;
            check("picker match", matched, bg);
            check("active picker match", matched, over(c.hover, bg));
            check("success", c.success.fg, bg);
            check("warning", c.warning.fg, bg);
            check("danger", c.danger.fg, bg);
            check("info", c.info.fg, bg);
            for kind in [Primary, Secondary, Ghost, Danger] {
                for selected in [false, true] {
                    let skin = kind.skin(&k, selected);
                    let fill = over(skin.fill, bg);
                    check("button", skin.ink, fill);
                    check("hover", skin.ink, over(skin.hover, fill));
                    check("press", skin.ink, over(skin.pressed, fill));
                }
            }
        }
        check("primary", c.text_contrast, c.bg_contrast);
        for state in [c.success, c.warning, c.danger, c.info] {
            check("status", state.fg, state.bg);
        }
    }
}
