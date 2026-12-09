pub(crate) fn ensure(foreground: u32, background: u32, minimum: f32) -> u32 {
    if minimum <= 1.0 || foreground == background {
        return foreground;
    }
    let target = f64::from(minimum);
    let background_luminance = luminance(rgb(background));
    let current = ratio(luminance(rgb(foreground)), background_luminance);
    if current >= target {
        return foreground;
    }
    let lighter_limit = ratio(1.0, background_luminance);
    let darker_limit = ratio(0.0, background_luminance);
    let lighter = if luminance(rgb(foreground)) >= background_luminance {
        lighter_limit >= target || lighter_limit >= darker_limit
    } else {
        !(darker_limit >= target || darker_limit >= lighter_limit)
    };
    let (lightness, green_red, blue_yellow) = oklab(rgb(foreground));
    let end = if lighter { 1.0 } else { 0.0 };
    let at = |step: f64| {
        pack(in_gamut(
            lightness + (end - lightness) * step,
            green_red,
            blue_yellow,
        ))
    };
    let passes = |color: u32| ratio(luminance(rgb(color)), background_luminance) >= target;
    if !passes(at(1.0)) {
        return at(1.0);
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let middle = f64::midpoint(low, high);
        if passes(at(middle)) {
            high = middle;
        } else {
            low = middle;
        }
    }
    at(high)
}

pub(crate) fn exempt(text: &str) -> bool {
    text.chars().all(|ch| {
        ch == ' '
            || matches!(
                u32::from(ch),
                0x2500..=0x259f | 0xe0b0..=0xe0d7 | 0x1_fb00..=0x1_fbff | 0x1_cc00..=0x1_cebf
            )
    })
}

pub(crate) fn mix(top: u32, bottom: u32, alpha: f64) -> u32 {
    let (top, bottom) = (rgb(top), rgb(bottom));
    pack(std::array::from_fn(|channel| {
        top[channel] * alpha + bottom[channel] * (1.0 - alpha)
    }))
}

#[cfg(test)]
pub(crate) fn contrast(foreground: u32, background: u32) -> f64 {
    ratio(luminance(rgb(foreground)), luminance(rgb(background)))
}

#[cfg(test)]
pub(crate) fn is_dark(background: u32) -> bool {
    luminance(rgb(background)) < 0.18
}

fn ratio(first: f64, second: f64) -> f64 {
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn rgb(color: u32) -> [f64; 3] {
    let [_, r, g, b] = color.to_be_bytes();
    [r, g, b].map(|channel| f64::from(channel) / 255.0)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn pack(color: [f64; 3]) -> u32 {
    let [red, green, blue] = color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u32);
    (red << 16) | (green << 8) | blue
}

fn linear(channel: f64) -> f64 {
    if channel <= 0.040_45 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(channel: f64) -> f64 {
    if channel <= 0.003_130_8 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    }
}

fn luminance(color: [f64; 3]) -> f64 {
    let [red, green, blue] = color.map(linear);
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn oklab(color: [f64; 3]) -> (f64, f64, f64) {
    let [red, green, blue] = color.map(linear);
    let long = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
    let medium = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
    let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    (
        0.210_454_255_3 * long + 0.793_617_785 * medium - 0.004_072_046_8 * short,
        1.977_998_495_1 * long - 2.428_592_205 * medium + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766 * short,
    )
}

fn linear_rgb(lightness: f64, green_red: f64, blue_yellow: f64) -> [f64; 3] {
    let long = (lightness + 0.396_337_777_4 * green_red + 0.215_803_757_3 * blue_yellow).powi(3);
    let medium = (lightness - 0.105_561_345_8 * green_red - 0.063_854_172_8 * blue_yellow).powi(3);
    let short = (lightness - 0.089_484_177_5 * green_red - 1.291_485_548 * blue_yellow).powi(3);
    [
        4.076_741_662_1 * long - 3.307_711_591_3 * medium + 0.230_969_929_2 * short,
        -1.268_438_004_6 * long + 2.609_757_401_1 * medium - 0.341_319_396_5 * short,
        -0.004_196_086_3 * long - 0.703_418_614_7 * medium + 1.707_614_701 * short,
    ]
}

fn in_gamut(lightness: f64, green_red: f64, blue_yellow: f64) -> [f64; 3] {
    let fits = |chroma: f64| {
        linear_rgb(lightness, green_red * chroma, blue_yellow * chroma)
            .iter()
            .all(|channel| (-1e-9..=1.0 + 1e-9).contains(channel))
    };
    let chroma = if fits(1.0) {
        1.0
    } else {
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let middle = f64::midpoint(low, high);
            if fits(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    };
    linear_rgb(lightness, green_red * chroma, blue_yellow * chroma)
        .map(|channel| encoded(channel.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue(color: u32) -> f64 {
        let (_, green_red, blue_yellow) = oklab(rgb(color));
        blue_yellow.atan2(green_red)
    }

    #[test]
    fn dim_text_is_lifted_to_the_minimum_keeping_its_hue() {
        let cases = [
            (0x41_48_68, 0x1a_1b_26),
            (0x58_6e_75, 0x00_2b_36),
            (0xdf_8e_1d, 0xef_f1_f5),
            (0x2a_a1_98, 0xfd_f6_e3),
            (0x80_20_20, 0x10_10_10),
        ];
        for (foreground, background) in cases {
            for minimum in [3.0, 4.5, 7.0] {
                let adjusted = ensure(foreground, background, minimum);
                let reached = contrast(adjusted, background);
                assert!(
                    reached >= f64::from(minimum) - 0.05,
                    "{foreground:06x} on {background:06x} reached {reached:.2}, wanted {minimum}"
                );
                assert!(
                    reached < f64::from(minimum) + 0.6,
                    "{foreground:06x} on {background:06x} overshot to {reached:.2}"
                );
                assert!(
                    (hue(adjusted) - hue(foreground)).abs() < 0.08,
                    "{foreground:06x} on {background:06x} changed hue to {adjusted:06x}"
                );
            }
        }
    }

    #[test]
    fn readable_and_hidden_text_is_left_alone() {
        assert_eq!(ensure(0xc0_ca_f5, 0x1a_1b_26, 3.0), 0xc0_ca_f5);
        assert_eq!(ensure(0x1a_1b_26, 0x1a_1b_26, 3.0), 0x1a_1b_26);
        assert_eq!(ensure(0x41_48_68, 0x1a_1b_26, 1.0), 0x41_48_68);
    }

    #[test]
    fn text_moves_toward_the_side_with_room() {
        let on_dark = ensure(0x30_30_30, 0x20_20_20, 4.5);
        assert!(luminance(rgb(on_dark)) > luminance(rgb(0x30_30_30)));
        let on_light = ensure(0xd0_d0_d0, 0xf0_f0_f0, 4.5);
        assert!(luminance(rgb(on_light)) < luminance(rgb(0xd0_d0_d0)));
        let mid = ensure(0x10_10_10, 0x76_76_76, 4.5);
        assert!(contrast(mid, 0x76_76_76) >= 4.5);
    }
}
