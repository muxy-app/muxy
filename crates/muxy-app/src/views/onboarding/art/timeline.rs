pub(super) fn progress(t: f32, start: f32, duration: f32) -> f32 {
    if duration <= 0.0 {
        return if t >= start { 1.0 } else { 0.0 };
    }
    ((t - start) / duration).clamp(0.0, 1.0)
}

pub(super) fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

pub(super) fn ease_in_out(x: f32) -> f32 {
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

pub(super) fn rise(t: f32, start: f32, duration: f32) -> f32 {
    ease_out(progress(t, start, duration))
}

pub(super) fn span(t: f32, start: f32, end: f32, fade: f32) -> f32 {
    ease_in_out(progress(t, start, fade)) * (1.0 - ease_in_out(progress(t, end - fade, fade)))
}

pub(super) fn wave(t: f32, period: f32) -> f32 {
    0.5 - 0.5 * (t / period * std::f32::consts::TAU).cos()
}

pub(super) fn cycle(t: f32, period: f32) -> f32 {
    t.rem_euclid(period)
}

pub(super) fn lerp(from: f32, to: f32, x: f32) -> f32 {
    from + (to - from) * x
}

pub(super) fn typed(text: &str, t: f32, start: f32, rate: f32) -> &str {
    let elapsed = ((t - start) * rate).max(0.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Non-negative, and only ever a short line's length"
    )]
    let count = elapsed as usize;
    match text.char_indices().nth(count) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}
