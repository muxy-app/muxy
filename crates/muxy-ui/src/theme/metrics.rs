use crate::{Length, Radius, Space, TextStyle};
use gpui::{Pixels, Window, px};

macro_rules! metrics {
    ($($name:ident = $value:expr;)*) => {
        $(pub fn $name(&self) -> Pixels { self.scaled($value) })*
    };
}

macro_rules! scale {
    ($visibility:vis $token:ident { $($step:ident => $name:ident = $value:expr;)* }) => {
        impl $token {
            $($visibility const $step: Self = Self::scaled($value);)*
        }

        impl Metrics {
            metrics! { $($name = $value;)* }
        }
    };
}

const ROOT_TEXT_SIZE: f32 = 16.0;

scale! {
    pub TextStyle {
        MICRO => font_micro = 8.0;
        XS => font_xs = 9.0;
        CAPTION => font_caption = 10.0;
        FOOTNOTE => font_footnote = 11.0;
        BODY => font_body = 12.0;
        EMPHASIS => font_emphasis = 13.0;
        HEADLINE => font_headline = 14.0;
        TITLE => font_title = 15.0;
        TITLE_LARGE => font_title_large = 16.0;
        DISPLAY => font_display = 20.0;
        HERO => font_hero = 24.0;
    }
}

scale! {
    pub(crate) Length {
        LINE_HEIGHT_FIELD => line_height_field = 18.0;
        LINE_HEIGHT_COMPACT => line_height_compact = 16.0;
    }
}

scale! {
    pub Length {
        ICON_XS => icon_xs = 10.0;
        ICON_SM => icon_sm = 12.0;
        ICON_MD => icon_md = 14.0;
        ICON_LG => icon_lg = 16.0;
        ICON_XXL => icon_xxl = 28.0;

        CONTROL_SMALL => control_small = 20.0;
        CONTROL_MEDIUM => control_medium = 24.0;
        CONTROL_LARGE => control_large = 32.0;
    }
}

scale! {
    pub Space {
        S1 => spacing1 = 2.0;
        S2 => spacing2 = 4.0;
        S3 => spacing3 = 6.0;
        S4 => spacing4 = 8.0;
        S5 => spacing5 = 10.0;
        S6 => spacing6 = 12.0;
        S7 => spacing7 = 16.0;
        S8 => spacing8 = 20.0;
        S9 => spacing9 = 24.0;
        S10 => spacing10 = 32.0;
    }
}

scale! {
    pub Radius {
        SM => radius_sm = 4.0;
        MD => radius_md = 6.0;
        LG => radius_lg = 8.0;
        XL => radius_xl = 10.0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    multiplier: f32,
}

impl Metrics {
    pub const fn new(multiplier: f32) -> Self {
        Self { multiplier }
    }

    pub fn of_window(window: &Window) -> Self {
        Self::new(f32::from(window.rem_size()) / ROOT_TEXT_SIZE)
    }

    pub fn apply_to_window(&self, window: &mut Window) {
        window.set_rem_size(self.rem_size());
    }

    pub(crate) fn rem_size(self) -> Pixels {
        self.scaled(ROOT_TEXT_SIZE)
    }

    pub const fn multiplier(&self) -> f32 {
        self.multiplier
    }

    #[must_use]
    pub const fn times(&self, factor: f32) -> Self {
        Self::new(self.multiplier * factor)
    }

    pub fn scaled(&self, value: f32) -> Pixels {
        px(value * self.multiplier)
    }

    metrics! {
        resize_handle_hit_area = 10.0;

        sidebar_collapsed_width = 44.0;
        sidebar_expanded_width = 270.0;
        sidebar_expanded_min_width = 180.0;
        sidebar_expanded_max_width = 480.0;

        header_height = 36.0;
        title_bar_height = 32.0;
        status_bar_height = 28.0;

        traffic_light_width = 75.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_size_keeps_every_value_and_others_multiply_it() {
        assert_eq!(Metrics::new(1.0).scaled(13.0), px(13.0));
        assert_eq!(Metrics::new(1.0).title_bar_height(), px(32.0));
        assert_eq!(Metrics::new(2.0).title_bar_height(), px(64.0));
        assert_eq!(Metrics::new(2.0).times(1.5), Metrics::new(3.0));
        assert_eq!(Metrics::new(1.5).multiplier().to_bits(), 1.5_f32.to_bits());
    }

    #[gpui::test]
    fn a_window_reports_the_metrics_it_was_given(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, _| {
            Metrics::new(1.5).apply_to_window(window);
            assert_eq!(window.rem_size(), px(24.0));
            assert_eq!(Metrics::of_window(window), Metrics::new(1.5));
        });
    }
}
