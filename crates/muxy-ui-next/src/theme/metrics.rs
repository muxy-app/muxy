use rune::{
    Color, Shadow, TextStyle,
    tok::{radius, space, type_},
};
use rune_kit::{
    BadgeMetrics, ButtonMetrics, BySize, CheckboxColors, DialogMetrics, Elevation, FieldMetrics,
    FocusRingMetrics, IconButtonMetrics, Kit, KitExt, MenuMetrics, PopoverMetrics, PopupRowMetrics,
    Radius, SegmentedMetrics, SwitchLook, SwitchMetrics,
};

use crate::Icon;

pub(crate) const fn stroke_scale(icon: Icon) -> f32 {
    const STROKE: f32 = 2.6;
    match icon {
        Icon::Minimize => STROKE / 24.0 * 16.0 / 1.25,
        Icon::PinOff => STROKE / 2.4,
        Icon::Archive
        | Icon::Broadcast
        | Icon::BroadcastOff
        | Icon::Check
        | Icon::Eye
        | Icon::GitBranch
        | Icon::Keyboard
        | Icon::PanelBottom
        | Icon::PanelRight
        | Icon::Settings
        | Icon::Trash => STROKE / 2.0,
        _ => 1.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics(f32);

impl KitExt for Metrics {
    fn derive(kit: &Kit) -> Self {
        Self::new(kit.text_scale())
    }
}

macro_rules! sizes {
    ($($name:ident = $value:expr;)*) => {
        $(pub const fn $name(self) -> f32 { self.scaled($value) })*
    };
}

impl Metrics {
    pub const fn new(multiplier: f32) -> Self {
        Self(multiplier)
    }

    pub const fn multiplier(self) -> f32 {
        self.0
    }

    pub const fn scaled(self, value: f32) -> f32 {
        self.0 * value
    }

    #[must_use]
    pub const fn times(self, factor: f32) -> Self {
        Self(self.scaled(factor))
    }

    sizes! {
        space_1 = 1.0;
        space_2 = 2.0;
        space_4 = space::S1;
        space_5 = 5.0;
        space_6 = 6.0;
        space_8 = space::S2;
        space_9 = 9.0;
        space_10 = 10.0;
        space_12 = space::S3;
        space_16 = 16.0;
        space_20 = 20.0;
        space_22 = 22.0;
        space_24 = space::S6;
        space_32 = 32.0;
        floating_width = 560.0;
        floating_height = 340.0;
        floating_min_width = 300.0;
        floating_min_height = 160.0;
        floating_pill = 176.0;
        tab_min = 44.0;
        tab_max = 200.0;
        tab_with_title = 80.0;
        sidebar_collapsed = 44.0;
        sidebar_expanded = 270.0;
        sidebar_min = 180.0;
        sidebar_max = 480.0;
        scrollbar_width = 7.0;
        resize_handle_hit_area = 10.0;
        number_width = 72.0;
        menu_check_border = 1.5;
        menu_width = 180.0;
        notice_width = 320.0;
        dialog_width = 440.0;
        picker_width = 480.0;
        picker_top = 48.0;
        picker_compact_header = 28.0;
        picker_compact_status = 40.0;
        picker_status = 48.0;
        picker_row = 32.0;
        picker_height = 360.0;
        picker_popover_width = 340.0;
        picker_compact_height = 260.0;
        panel_header = 33.0;
        title_bar_height = 32.0;
        status_dot = 5.0;
        alert_inline_width = 230.0;
        alert_accessory_width = 380.0;
        alert_height = 240.0;
        icon_xs = 10.0;
        icon_sm = 12.0;
        icon_md = 14.0;
        icon_lg = 16.0;
        icon_xxl = 28.0;
        control_small = 20.0;
        control_medium = 24.0;
        control_compact = 24.0;
        control = 28.0;
        control_large = 32.0;
        radius_full = 9999.0;
        focus_width = 2.0;
    }

    pub const fn stroke(self) -> f32 {
        1.0
    }

    pub fn titlebar(self, scale: f32) -> rune::Titlebar {
        const INSET: f32 = 9.0;
        let y = INSET + (self.title_bar_height() - Self::new(1.0).title_bar_height()) / 2.0;
        rune::Titlebar::new(self.title_bar_height())
            .traffic_lights(INSET, (y * scale).round() / scale)
            .own_frame(true)
    }

    pub(crate) const fn field(self) -> TextStyle {
        TextStyle::new(self.scaled(13.0), 400.0).lh(self.scaled(18.0))
    }

    pub(crate) const fn caption(self) -> TextStyle {
        TextStyle::new(self.scaled(10.0), 400.0)
    }

    pub(crate) const fn semibold(font: TextStyle) -> TextStyle {
        TextStyle {
            weight: 600.0,
            ..font
        }
    }

    pub const fn title(self) -> TextStyle {
        TextStyle::new(self.scaled(15.0), type_::TITLE.weight).lh(self.space_20())
    }

    pub const fn heading(self) -> TextStyle {
        TextStyle::new(self.scaled(14.0), type_::TITLE.weight).lh(self.space_20())
    }

    pub const fn display(self) -> TextStyle {
        TextStyle::new(self.scaled(20.0), type_::TITLE.weight).lh(self.space_24())
    }

    pub(super) fn apply(self, k: &mut Kit) {
        k.ty.body = k.ty.text_xsmall.lh(16.0);
        k.ty.body_medium = k.ty.text_xsmall_medium.lh(16.0);
        k.ty.ui = k.ty.ui.lh(18.0);
        k.radius = Radius {
            xs: self.scaled(4.0),
            sm: self.scaled(4.0),
            md: self.scaled(radius::SM),
            lg: self.scaled(radius::MD),
            xl: self.scaled(10.0),
        };
        *k = k.with_text_scale(self.multiplier());
        self.buttons(k);
        k.metrics.focus_ring = Some(FocusRingMetrics {
            width: self.focus_width(),
            offset: self.space_2(),
        });
        k.metrics.field = Some(FieldMetrics {
            height: self.control_medium(),
            large_height: self.control_large(),
            padding_x: self.space_8(),
            radius: k.radius.sm,
            focus_width: self.focus_width(),
            focus_offset: 0.0,
        });
        k.metrics.divider_thickness = Some(self.stroke());
        k.metrics.badge = Some(BadgeMetrics {
            height: self.space_20(),
            padding_x: self.space_6(),
            radius: self.radius_full(),
            border_width: self.stroke(),
        });
        k.metrics.popover = Some(PopoverMetrics {
            border_color: Some(k.c.border_base),
            ..PopoverMetrics::kit(k)
        });
        k.metrics.menu = Some(MenuMetrics {
            fill: Some(k.c.bg_base),
            border_width: self.stroke(),
            border_color: Some(k.c.border_base),
            padding: self.space_4(),
            ..MenuMetrics::kit(k)
        });
        k.metrics.segmented = Some(SegmentedMetrics {
            height: self.control(),
            padding_x: self.space_12(),
            radius: k.radius.sm,
            inset: self.space_2(),
            ..SegmentedMetrics::kit(k)
        });
        k.metrics.checkbox = Some(CheckboxColors {
            fill: k.c.bg_accent,
            border: k.c.bg_accent,
            mark: k.c.text_contrast,
            unchecked_fill: Some(k.c.layer_01),
            unchecked_border: Some(k.c.border_strong),
            size: self.icon_lg(),
            radius: k.radius.sm,
            border_width: self.stroke(),
        });
        let switch = SwitchMetrics {
            track_width: self.scaled(28.0),
            track_height: self.icon_lg(),
            knob_width: self.icon_sm(),
            knob_height: self.icon_sm(),
            inset: self.space_2(),
        };
        k.metrics.switch = Some(by_size(switch, switch, switch));
        k.metrics.switch_look = Some(SwitchLook {
            track_border: self.stroke(),
            track_border_off: k.c.border_strong,
            ..SwitchLook::flat(k)
        });
        k.metrics.popup_row = Some(PopupRowMetrics {
            height: self.control_compact(),
            radius: k.radius.sm,
            ..PopupRowMetrics::kit(k)
        });
        k.metrics.dialog = Some(DialogMetrics {
            radius: k.radius.lg,
            padding: self.space_16(),
            title: Some(self.title()),
            ..DialogMetrics::kit(k)
        });
        k.ring = None;
        k.elevation = Self::elevation(k.dark);
    }

    fn buttons(self, k: &mut Kit) {
        let button = |height| ButtonMetrics {
            height,
            padding_x: self.space_10(),
            icon: k.caption().size,
            radius: k.radius.sm,
        };
        k.metrics.button = Some(by_size(
            button(self.control_small()),
            button(self.control_medium()),
            button(self.control_large()),
        ));
        let icon = |size, icon| IconButtonMetrics {
            size,
            radius: k.radius.sm,
            icon,
        };
        k.metrics.icon_button = Some(by_size(
            icon(self.control_medium(), self.icon_sm()),
            icon(self.control_medium(), self.icon_md()),
            icon(self.control_large(), self.icon_lg()),
        ));
    }

    fn elevation(dark: bool) -> Elevation {
        let layer = |y, blur, opacity| Shadow {
            y,
            blur,
            color: Color::BLACK.alpha(opacity),
            ..Shadow::default()
        };
        let mut elevation = Elevation::default();
        elevation.floating = vec![
            layer(2.0, 3.0, 0.12),
            layer(1.0, 0.0, if dark { 0.06 } else { 0.03 }),
        ];
        elevation.md.clone_from(&elevation.floating);
        elevation.overlay = vec![
            layer(2.0, 3.0, if dark { 0.12 } else { 0.06 }),
            layer(3.0, 6.0, if dark { 0.08 } else { 0.06 }),
            layer(6.0, 12.0, 0.04),
            layer(1.0, 0.0, if dark { 0.12 } else { 0.04 }),
        ];
        elevation
    }
}

fn by_size<T: Copy>(small: T, regular: T, large: T) -> BySize<T> {
    BySize {
        mini: small,
        small,
        regular,
        large,
        extra_large: large,
    }
}

#[cfg(test)]
#[test]
fn ui_scale_changes_text_and_geometry_together() -> Result<(), &'static str> {
    let scheme = super::ColorScheme::default();
    let metrics = Metrics::new(1.0);
    let factor = 1.25;
    let dimensions = |m| {
        let k = scheme.kit(m);
        let tokens = k.ext::<Metrics>();
        let button = k.metrics.button.ok_or("no button metrics")?.regular;
        Ok::<_, &'static str>([
            k.ty.body.size,
            k.ty.body.line_height,
            tokens.heading().size,
            tokens.space_16(),
            button.height,
            button.padding_x,
            button.icon,
            k.radius.md,
        ])
    };
    let scaled = dimensions(metrics.times(factor))?;
    assert_eq!(scaled, dimensions(metrics)?.map(|size| size * factor));
    let elevation = |m| scheme.kit(m).elevation.overlay;
    assert_eq!(elevation(metrics), elevation(metrics.times(factor)));
    Ok(())
}
