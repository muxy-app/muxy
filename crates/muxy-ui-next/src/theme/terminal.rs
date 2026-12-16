use rune::{Color, TextStyle, theme::srgb_encode};

use super::contrast::rgb8;

pub const BLINK: std::time::Duration = std::time::Duration::from_millis(530);
pub const SEARCH: [f32; 2] = [0.25, 0.65];
const SELECTION: f32 = 0.35;
pub const UNFOCUSED_OPACITY: f32 = 0.65;
pub const FAINT: f32 = 0.5;
pub const BOLD: f32 = 700.0;

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn selection(bg: Color, accent: Color) -> Color {
    let channel = |a, b| {
        ((srgb_encode(a) * (1.0 - SELECTION) + srgb_encode(b) * SELECTION) * 255.0).round() as u8
    };
    Color::srgb_u8(
        channel(bg.r, accent.r),
        channel(bg.g, accent.g),
        channel(bg.b, accent.b),
    )
}

pub fn text(size: f32) -> TextStyle {
    TextStyle::new(size, 400.0)
}

pub fn extended(index: u8) -> Color {
    if index >= 232 {
        let level = 8 + (index - 232) * 10;
        return Color::srgb_u8(level, level, level);
    }
    let cube = index.saturating_sub(16);
    let channel = |n| if n == 0 { 0 } else { 55 + 40 * n };
    Color::srgb_u8(channel(cube / 36), channel(cube / 6 % 6), channel(cube % 6))
}

pub fn readable_on(background: Color, [first, second]: [Color; 2]) -> Color {
    let luma =
        |c: Color| 299.0 * srgb_encode(c.r) + 587.0 * srgb_encode(c.g) + 114.0 * srgb_encode(c.b);
    let bg = luma(background);
    if (luma(first) - bg).abs() >= (luma(second) - bg).abs() {
        first
    } else {
        second
    }
}

pub fn ensure(fg: Color, bg: Color, minimum: f32) -> Color {
    if minimum <= 1.0 || fg == bg {
        return fg;
    }
    let background = bg.luminance();
    let ratio = |v: f32| (v.max(background) + 0.05) / (v.min(background) + 0.05);
    if ratio(fg.luminance()) >= minimum {
        return fg;
    }
    let lighter = ratio(1.0);
    let darker = ratio(0.0);
    let brighten = if fg.luminance() >= background {
        lighter >= minimum || lighter >= darker
    } else {
        darker < minimum && darker < lighter
    };
    let [mut start, a, b, alpha] = fg.to_oklab();
    let mut end = if brighten { 1.0 } else { 0.0 };
    let mut result = if brighten { Color::WHITE } else { Color::BLACK };
    for _ in 0..24 {
        let l = f32::midpoint(start, end);
        let candidate = rgb8(in_gamut([l, a, b, alpha]));
        if ratio(candidate.luminance()) >= minimum {
            end = l;
            result = candidate;
        } else {
            start = l;
        }
    }
    result
}

fn in_gamut([l, a, b, alpha]: [f32; 4]) -> Color {
    let fits = |chroma: f32| {
        let c = Color::from_oklab_unclamped([l, a * chroma, b * chroma, alpha]);
        [c.r, c.g, c.b].iter().all(|v| (0.0..=1.0).contains(v))
    };
    let (mut low, mut high) = (0.0, 1.0);
    if fits(high) {
        return Color::from_oklab([l, a, b, alpha]);
    }
    for _ in 0..20 {
        let middle = f32::midpoint(low, high);
        if fits(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Color::from_oklab([l, a * low, b * low, alpha])
}

#[cfg(test)]
mod tests {
    use super::super::contrast::ratio;
    use super::*;

    #[test]
    fn text_uses_the_candidate_with_greater_luma_difference() {
        let [light, dark] = [0xee_ee_ee, 0x11_11_11].map(Color::srgb);
        for (bg, expected) in [(0x10_10_10, light), (0xf0_f0_f0, dark), (0x20_60_e0, light)] {
            assert_eq!(readable_on(Color::srgb(bg), [light, dark]), expected);
        }
    }

    #[test]
    fn dim_text_reaches_the_minimum_while_preserving_hue() {
        let hue = |c: Color| {
            let [_, a, b, _] = c.to_oklab();
            b.atan2(a)
        };
        for pair in [
            [0x41_48_68, 0x1a_1b_26],
            [0x58_6e_75, 0x00_2b_36],
            [0xdf_8e_1d, 0xef_f1_f5],
            [0x2a_a1_98, 0xfd_f6_e3],
            [0x80_20_20, 0x10_10_10],
        ] {
            let [fg, bg] = pair.map(Color::srgb);
            for minimum in [3.0, 4.5, 7.0] {
                let adjusted = ensure(fg, bg, minimum);
                assert!((minimum - 0.05..minimum + 0.6).contains(&ratio(adjusted, bg)));
                assert!((hue(adjusted) - hue(fg)).abs() < 0.08);
            }
        }
    }

    #[test]
    fn readable_and_hidden_text_is_left_alone() {
        let [bright, dim, bg] = [0xc0_ca_f5, 0x41_48_68, 0x1a_1b_26].map(Color::srgb);
        for (fg, minimum) in [(bright, 3.0), (bg, 3.0), (dim, 1.0)] {
            assert_eq!(ensure(fg, bg, minimum), fg);
        }
    }

    #[test]
    fn text_moves_toward_the_side_with_room() {
        let [dark, light, mid] = [0x30_30_30, 0xd0_d0_d0, 0x76_76_76].map(Color::srgb);
        assert!(ensure(dark, Color::srgb(0x20_20_20), 4.5).luminance() > dark.luminance());
        assert!(ensure(light, Color::srgb(0xf0_f0_f0), 4.5).luminance() < light.luminance());
        assert!(ratio(ensure(Color::srgb(0x10_10_10), mid, 4.5), mid) >= 4.5);
    }
}
