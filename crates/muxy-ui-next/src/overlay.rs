use rune::{Cx, El, Side, Transition, Tx, col, memo, row};
use rune_kit::{Kit, Placement};

use crate::{Field, motion::Token, theme::Metrics};

mod dialog;
pub use dialog::{Dialog, DialogAnswer, DialogButton, DialogState, DialogStyle};
mod menu;
mod toast;
pub use menu::{Menu, MenuEntry, MenuItem, MenuMark, MenuState, in_window_popup_menus};
pub use toast::{Toast, ToastRegion};

#[cfg(test)]
mod tests;

pub struct OverlayStack<'a, S: 'static> {
    k: &'a Kit,
    cx: &'a Cx<S>,
    layer: Vec<El>,
    native_cover: Option<fn(&mut S, &mut Tx, bool)>,
    covering: bool,
}

pub struct Popover<'a> {
    pub name: &'a str,
    pub placement: Placement,
    pub boundary: Option<&'a str>,
    pub width: Option<f32>,
    pub body: El,
}

impl<'a> Popover<'a> {
    pub fn sections(k: &Kit) -> El {
        col()
            .w_full()
            .shrink()
            .min_h(0.0)
            .gap(k.ext::<Metrics>().space_1())
    }

    pub const STATUS_PLACEMENT: Placement = Placement::Top;

    pub fn above_status(k: &Kit, window_height: f32) -> El {
        let m = k.ext::<Metrics>();
        let inset = m.space_4() + m.stroke();
        Self::sections(k)
            .max_h((window_height - m.control() - m.space_16() - inset - inset).max(0.0))
            .scroll(rune::ScrollSpec::default())
    }

    pub fn header(k: &Kit, title: &str) -> El {
        let m = k.ext::<Metrics>();
        let label = crate::Text::Caption
            .truncated(k, title)
            .role("heading")
            .color(k.c.text_muted)
            .font(Metrics::semibold(m.popover_text(k.caption())))
            .grow(1.0)
            .shrink();
        row()
            .w_full()
            .center_y()
            .px(m.space_6())
            .pb(m.space_4())
            .gap(m.space_6())
            .child(label)
    }

    pub fn body(k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        col()
            .w_full()
            .px(m.space_6())
            .py(m.space_4())
            .gap(m.space_8())
    }

    pub fn field(k: &Kit, label: &str, control: El) -> El {
        let m = k.ext::<Metrics>();
        col()
            .gap(m.space_6())
            .child(
                rune::text(label)
                    .font(m.popover_text(k.caption()))
                    .color(k.c.text_muted),
            )
            .child(control)
    }

    pub fn footer(k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        row()
            .w_full()
            .center_y()
            .justify_end()
            .px(m.space_6())
            .pt(m.space_4() + m.stroke())
            .gap(m.space_6())
            .border_sides([m.stroke(), 0.0, 0.0, 0.0], k.c.border_base)
    }

    pub fn divider(k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        rune::el()
            .h(m.stroke())
            .my(m.space_4())
            .fill(k.c.border_base)
            .a11y_hidden()
    }

    pub fn picker(k: &Kit, name: &'a str, placement: Placement, body: El) -> Self {
        Self {
            name,
            placement,
            boundary: None,
            width: Some(k.ext::<Metrics>().picker_popover_width()),
            body,
        }
    }
}

impl<'a, S: 'static> OverlayStack<'a, S> {
    pub fn new(k: &'a Kit, cx: &'a Cx<S>) -> Self {
        Self {
            k,
            cx,
            layer: Vec::new(),
            native_cover: None,
            covering: false,
        }
    }

    pub fn over_native_views(&mut self, cover: fn(&mut S, &mut Tx, bool)) {
        self.native_cover = Some(cover);
    }

    pub fn mount(self, mut root: El) -> El {
        if self.covering
            && let Some(cover) = self.native_cover
        {
            root = root.child(
                rune::el()
                    .absolute(0., 0.)
                    .key("native-cover")
                    .on_mount(move |s, tx| cover(s, tx, true))
                    .on_unmount(move |s, tx| cover(s, tx, false)),
            );
        }
        root.children(self.layer)
    }

    fn shadow_inset(&self) -> f32 {
        if cfg!(target_os = "linux")
            && !self.cx.is_maximized()
            && !self.cx.is_full_screen()
            && !rune::is_headless()
        {
            self.k.ext::<Metrics>().space_10()
        } else {
            0.
        }
    }

    fn floating(&mut self, surface: El, side: Side) {
        self.covering = true;
        let m = self.k.ext::<Metrics>();
        let side = surface
            .key_ref()
            .and_then(memo::anchor_placement)
            .map_or(side, |p| p.0);
        let d = m.space_4();
        let (x, y) = match side {
            Side::Bottom => (0.0, d),
            Side::Top => (0.0, -d),
            Side::Left => (-d, 0.0),
            Side::Right => (d, 0.0),
        };
        let transition = Transition::offset(x, y).combined(Transition::opacity());
        let surface = surface
            .anchored_margin((m.space_8() - self.shadow_inset()).max(0.))
            .transition(transition);
        self.layer.push(Token::Standard.apply(surface, self.cx));
    }

    fn dropdown(&mut self, field: Field<'_>, build: impl FnOnce(&Kit, &mut Vec<El>) -> El) -> El {
        let m = self.k.ext::<Metrics>();
        let start = self.layer.len();
        let mut kit = self.k.clone();
        kit.c.border_focus = crate::theme::TRANSPARENT;
        kit.ty.ui_compact = kit.caption();
        kit.glyph.chevron_down = crate::Icon::ChevronsUpDown.svg();
        kit.glyph.chevron_up = kit.glyph.chevron_down;
        kit.metrics.select = Some(rune_kit::SelectMetrics {
            chevron: m.icon_xs(),
            chevron_box: m.icon_xs(),
        });
        let trigger = build(&kit, &mut self.layer);
        let edge = if field.error.is_some() {
            kit.c.danger.fg
        } else if self.layer.len() > start || field.state == crate::State::Focus {
            kit.c.bg_accent
        } else {
            kit.c.border_base
        };
        let trigger = trigger
            .radius(kit.radius.sm)
            .fill(kit.ext::<crate::theme::Colors>().surface)
            .hover(kit.c.hover)
            .child(
                crate::controls::overlay()
                    .radius(kit.radius.sm)
                    .border(m.stroke(), edge),
            )
            .focus_visible_within_ring(m.stroke(), -m.stroke(), kit.c.bg_accent);
        if matches!(field.state, crate::State::Busy | crate::State::Disabled) {
            self.layer.truncate(start);
        } else if self.layer.len() > start
            && let Some(surface) = self.layer.pop()
        {
            self.floating(
                surface
                    .fill(kit.c.bg_base)
                    .radius(kit.radius.lg)
                    .border(m.stroke(), kit.c.border_base),
                Side::Bottom,
            );
        }
        field.build(self.k, trigger)
    }

    pub fn select(&mut self, field: Field<'_>, select: rune_kit::Select) -> El {
        self.dropdown(field, |k, layer| {
            select
                .label(field.label)
                .appearance(rune_kit::SelectAppearance::Field)
                .control_size(rune_kit::ControlSize::Regular)
                .fill()
                .match_trigger_width()
                .placement(Placement::BottomStart)
                .invalid(field.error.is_some())
                .state(field.state.preview())
                .build(k, layer)
                .px(k.ext::<Metrics>().space_8())
                .gap(k.ext::<Metrics>().space_6())
                .tab_always(true)
                .press_on_return()
        })
    }

    pub fn combobox(&mut self, field: Field<'_>, combo: rune_kit::Combobox<S>) -> El {
        self.dropdown(field, |k, layer| {
            let mut trigger = k.clone();
            trigger.c.bg_base = crate::theme::TRANSPARENT;
            trigger.radius.md = k.radius.sm;
            combo
                .label(field.label)
                .search_label(field.label)
                .search_placeholder(crate::tr!("Search"))
                .empty_message(crate::tr!("No results"))
                .fill()
                .menu_width(k.ext::<Metrics>().picker_popover_width())
                .max_height(k.ext::<Metrics>().picker_height())
                .build(&trigger, layer)
                .focus_group()
                .tab_always(true)
        })
    }

    pub fn popover(
        &mut self,
        key: &str,
        trigger: El,
        open: Option<Popover<'_>>,
        close: impl Fn(&mut S, &mut Tx) + Clone + 'static,
    ) -> El {
        let trigger = trigger
            .key(key)
            .press_on_return()
            .tab_always(true)
            .expanded(open.is_some())
            .has_popup(rune::HasPopup::Dialog);
        let Some(p) = open else { return trigger };
        self.anchored_popover(key, p, close.clone());
        trigger.on_unmount(close)
    }

    pub fn anchored_popover(
        &mut self,
        key: &str,
        p: Popover<'_>,
        close: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let m = self.k.ext::<Metrics>();
        self.inset_popover(key, p, m.space_4() + m.stroke(), close);
    }

    pub fn inset_popover(
        &mut self,
        key: &str,
        p: Popover<'_>,
        padding: f32,
        close: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let m = self.k.ext::<Metrics>();
        let mut popup = rune_kit::Popover::new(key)
            .anchor_key(key)
            .label(p.name)
            .placement(p.placement)
            .gutter(m.space_4())
            .padding(padding)
            .surface_fill(self.k.c.bg_base)
            .open(true)
            .child(p.body);
        if let Some(width) = p.width {
            popup = popup.width(width.min((self.cx.window_width() - m.space_16()).max(0.0)));
        }
        if let Some(boundary) = p.boundary {
            popup = popup.boundary(boundary);
        }
        let surface = if self.native_cover.is_some() {
            popup
                .on_close_tx(close)
                .build_overlay(self.k, &mut self.layer);
            self.layer.pop()
        } else {
            popup.build_overlay(self.k, &mut self.layer);
            self.layer.pop().map(|el| el.modal_tx(true, close))
        };
        if let Some(surface) = surface {
            self.floating(surface.radius(self.k.radius.lg), p.placement.split().0);
        }
    }
}

impl<S> std::fmt::Debug for OverlayStack<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverlayStack")
            .field("elements", &self.layer.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Popover<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover")
            .field("name", &self.name)
            .field("placement", &self.placement)
            .field("boundary", &self.boundary)
            .finish_non_exhaustive()
    }
}
