use rune::{
    Color, Shadow, TextStyle,
    tok::{radius, space, type_},
};
use rune_kit::{
    ButtonMetrics, BySize, DialogMetrics, Elevation, FieldMetrics, FocusRingMetrics,
    IconButtonMetrics, Kit, KitExt, MenuMetrics, PopoverMetrics, PopupRowMetrics, Radius,
    SegmentedMetrics,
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
    pub const ART_SHARE: f32 = 0.56;
    pub const AGENTS_FRAME: [f32; 4] = [80., 80., 320., 360.];
    pub const SESSIONS_FRAME: [f32; 4] = [120., 120., 360., 420.];
    pub const EXTENSION_MIN: [f32; 2] = [24.; 2];
    pub const EXTENSION_CASCADE: f32 = 24.;
    pub const EXTENSION_FRAME: [f32; 4] = [80., 80., 360., 260.];
    pub const COMPOSER_FLOAT_MIN: [f32; 2] = [360., 180.];
    pub const COMPOSER_EXPANDED: [f32; 2] = [880., 620.];
    pub const COMPOSER_MIN: [f32; 2] = [280., 120.];
    pub const COMPOSER_MAX: [f32; 2] = [800., 600.];
    pub const AGENTS_MIN: [f32; 2] = [220., 140.];
    pub const SESSIONS_MIN: [f32; 2] = [260., 200.];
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
        space_3 = 3.0;
        space_4 = space::S1;
        space_5 = 5.0;
        space_6 = 6.0;
        space_7 = 7.0;
        space_8 = space::S2;
        space_9 = 9.0;
        space_10 = 10.0;
        space_11 = 11.0;
        space_12 = space::S3;
        space_13 = 13.0;
        space_18 = 18.0;
        traffic_lights = 75.0;
        panel_width = 320.0;
        panel_height = 220.0;
        panel_max_width = 800.0;
        panel_max_height = 600.0;
        panel_min_width = 240.0;
        panel_min_height = 120.0;
        panel_margin = 100.0;
        agents_min = 140.0;
        agents_max = 260.0;
        space_14 = 14.0;
        space_15 = 15.0;
        qr_size = 196.0;
        art_min = 760.;
        tour_width = 900.0;
        tour_height = 580.0;
        space_16 = 16.0;
        space_20 = 20.0;
        space_22 = 22.0;
        space_24 = space::S6;
        space_30 = 30.0;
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
        sidebar_item = 34.0;
        sidebar_expanded = 270.0;
        sidebar_min = 180.0;
        sidebar_max = 480.0;
        scrollbar_width = 7.0;
        resize_handle_hit_area = 10.0;
        text_area_height = 105.0;
        slider_width = 220.0;
        switch_width = 28.0;
        number_width = 72.0;
        menu_check_border = 1.5;
        tab_menu_width = 230.0;
        menu_width = 180.0;
        servers_width = 300.0;
        symbol_width = 300.0;
        symbol_height = 376.0;
        choice_menu_width = 230.0;
        server_width = 360.0;
        proxy_width = 380.0;
        port_width = 96.0;
        notice_width = 320.0;
        find_counter_width = 140.0;
        prompt_width = 520.0;
        prompt_height = 480.0;
        logo_crop = 240.0;
        logo_controls = 180.0;
        card_width = 300.0;
        toast_top = 40.0;
        toast_text = 360.0;
        toast_problem = 420.0;
        toast_scroll = 120.0;
        editor_width = 320.0;
        editor_height = 220.0;
        editor_offset = 120.0;
        form_width = 460.0;
        dialog_width = 440.0;
        changes_width = 400.0;
        picker_width = 480.0;
        page_top = 60.0;
        picker_top = 48.0;
        picker_compact_header = 28.0;
        picker_compact_status = 40.0;
        picker_status = 48.0;
        picker_row = 32.0;
        picker_height = 360.0;
        picker_popover_width = 340.0;
        picker_compact_height = 260.0;
        settings_gallery = 296.0;
        settings_axis = 60.0;
        settings_color = 84.0;
        settings_unit = 100.0;
        settings_field = 210.0;
        settings_value = 52.0;
        settings_nav = 248.0;
        settings_nav_rows = 66.0;
        settings_compact = 732.0;
        settings_scroll_top = 76.0;
        list_detail = 36.0;
        tree_row = 28.0;
        page_header = 56.0;
        panel_header = 33.0;
        title_bar_height = 32.0;
        status_dot = 5.0;
        alert_accessory_width = 380.0;
        alert_height = 240.0;
        alert_inline_width = 230.0;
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

    pub const fn form_text(self, font: TextStyle) -> TextStyle {
        font.lh(font.size * 1.3)
    }

    pub const fn popover_text(self, font: TextStyle) -> TextStyle {
        font.lh(font.size * 1.2)
    }

    pub(crate) const fn toast_symbol(self) -> f32 {
        self.icon_sm() * if cfg!(target_os = "macos") { 0.97 } else { 1.0 }
    }

    pub(crate) const fn field(self) -> TextStyle {
        TextStyle::new(self.scaled(13.0), 400.0).lh(self.scaled(18.0))
    }

    pub const fn help(self) -> TextStyle {
        let font = self.field();
        font.lh(font.size * 1.55)
    }

    pub const fn headline(self) -> TextStyle {
        TextStyle::new(self.scaled(14.0), 400.0).lh(self.space_20())
    }

    pub const fn bridge_status(self) -> TextStyle {
        TextStyle::new(self.space_11(), 500.)
    }

    pub const fn bridge_shortcut(self) -> TextStyle {
        TextStyle::new(self.space_10(), 500.)
    }

    pub const fn destination(self) -> TextStyle {
        TextStyle::new(self.space_9(), 400.)
    }

    pub const fn caption(self) -> TextStyle {
        TextStyle::new(self.scaled(10.0), 400.0)
    }

    pub const fn semibold(font: TextStyle) -> TextStyle {
        TextStyle {
            weight: 600.0,
            ..font
        }
    }

    pub const fn bold(size: f32) -> TextStyle {
        TextStyle::new(size, 700.0)
    }

    pub const fn shortcut_style(size: f32, wide: bool) -> (f32, TextStyle) {
        (size * 0.25, Self::bold(size * if wide { 0.4 } else { 0.7 }))
    }

    pub const fn micro(self) -> TextStyle {
        Self::bold(self.space_8())
    }

    pub const fn mark(self) -> TextStyle {
        Self::bold(self.space_13())
    }

    pub const fn emoji(self) -> TextStyle {
        TextStyle::new(self.space_16(), 400.0)
    }

    pub const fn title(self) -> TextStyle {
        TextStyle::new(self.scaled(15.0), type_::TITLE.weight).lh(self.space_20())
    }

    pub const fn heading(self) -> TextStyle {
        TextStyle::new(self.scaled(14.0), type_::TITLE.weight).lh(self.space_20())
    }

    pub const fn hero(self) -> TextStyle {
        Self::bold(self.space_24()).lh(self.scaled(30.))
    }
    pub const fn lead(self) -> TextStyle {
        self.field().lh(self.scaled(19.))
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
            height: self.control_medium(),
            padding_x: self.space_8(),
            radius: k.radius.sm + self.space_2(),
            inset: self.space_2(),
            gap: self.space_1(),
        });
        k.metrics.popup_row = Some(PopupRowMetrics {
            height: self.control_compact(),
            radius: k.radius.sm,
            ..PopupRowMetrics::kit(k)
        });
        k.metrics.dialog = Some(DialogMetrics {
            radius: k.radius.lg,
            padding: self.space_20(),
            fill: Some(k.c.bg_base),
            title: Some(self.headline()),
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
