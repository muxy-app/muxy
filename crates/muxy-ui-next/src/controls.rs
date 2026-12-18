use rune::{Color, El, Spring, el, row};
use rune_kit::{ButtonSkin, ButtonVariant, ControlSize, Kit, SegmentedLook, headless};

use crate::{
    Icon, Size, Text,
    motion::QUICK,
    theme::{Colors, DISABLED_OPACITY, HOVER_OPACITY, Metrics, TRANSPARENT},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Rest,
    Hover,
    Pressed,
    Focus,
    Disabled,
    Busy,
}

impl State {
    pub fn enabled(enabled: bool) -> Self {
        if enabled { Self::Rest } else { Self::Disabled }
    }

    pub(crate) fn preview(self) -> rune_kit::State {
        match self {
            Self::Hover => rune_kit::State::Hover,
            Self::Pressed => rune_kit::State::Pressed,
            Self::Focus => rune_kit::State::Focus,
            _ => rune_kit::State::Rest,
        }
    }

    pub(crate) fn finish(self, control: El, k: &Kit, size: Size, ink: Color, cover: Color) -> El {
        let control = control.instant_changes().motion(Spring::NONE);
        match self {
            Self::Disabled => control
                .disabled(true)
                .inert()
                .layer_opacity(DISABLED_OPACITY),
            Self::Busy => control.busy(true).disabled(true).inert().child(
                overlay()
                    .center()
                    .radius(k.radius.sm)
                    .fill(cover)
                    .child(spinner(k, size, ink)),
            ),
            _ => control,
        }
    }
}

pub(crate) fn overlay() -> El {
    let edge = Some(0.0);
    row().pin(edge, edge, edge, edge).a11y_hidden()
}

fn focus(k: &Kit, offset: f32) -> El {
    let width = k.ext::<Metrics>().focus_width();
    overlay()
        .radius(k.radius.sm)
        .focus_ring(width, offset, k.c.border_focus)
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
}

fn ring(k: &Kit, value: f32, ink: Color, canvas: f32, diameter: f32) -> El {
    rune_kit::ProgressCircle::new(value.max(0.001))
        .size(canvas)
        .thickness((diameter / 8.0).max(1.0))
        .color(ink)
        .track_color(ink.alpha(ink.a * crate::theme::PROGRESS_TRACK))
        .build(k)
}

pub fn progress_circle(k: &Kit, value: f32, ink: Color, diameter: f32) -> El {
    let canvas = diameter * (8.0 / 7.0);
    let offset = (diameter - canvas) * 0.5;
    el().size(diameter, diameter)
        .child(ring(k, value, ink, canvas, diameter).absolute(offset, offset))
}

pub fn spinner(k: &Kit, size: Size, color: Color) -> El {
    let m = *k.ext::<Metrics>();
    let diameter = if size == Size::Compact {
        m.icon_xs()
    } else {
        size.icon(m)
    };
    let ink = if color == k.c.text_accent {
        k.c.bg_accent
    } else {
        color
    };
    let ring = ring(k, 0.28, ink, diameter, diameter);
    rotating_ring(diameter, ring, 0.9)
}

pub fn spinner_sized(k: &Kit, diameter: f32, color: Color) -> El {
    let ring = progress_circle(k, 0.28, color, diameter);
    rotating_ring(diameter, ring, 0.8)
}

fn rotating_ring(diameter: f32, ring: El, period: f64) -> El {
    let ring = ring.looping(rune::LoopSpec::rotation(period)).a11y_hidden();
    el().role("progressbar")
        .label(rune::labels::label(rune::Label::Loading))
        .size(diameter, diameter)
        .child(ring)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

impl ButtonKind {
    pub(crate) fn skin(self, k: &Kit, selected: bool) -> ButtonSkin {
        let colors = k.ext::<Colors>();
        let c = k.c;
        let (fill, edge, ink) = match self {
            Self::Danger if selected => (c.danger.bg, None, colors.danger),
            Self::Danger => (colors.surface, Some(c.border_base), colors.danger),
            _ if selected => (colors.accent_soft, None, colors.selected),
            Self::Primary => (c.bg_contrast, None, c.text_contrast),
            Self::Secondary => (colors.surface, Some(c.border_base), colors.button),
            Self::Ghost => (TRANSPARENT, None, c.text_base),
        };
        ButtonSkin::for_variant(k, ButtonVariant::Ghost)
            .fill(fill)
            .ink(ink)
            .icon(ink)
            .ring(edge.map(|color| (k.ext::<Metrics>().stroke(), color)))
            .hover(TRANSPARENT)
            .pressed(TRANSPARENT)
    }
}

#[derive(Debug)]
enum Content {
    Label(Option<Icon>),
    Icon(Icon),
}

#[derive(Debug)]
#[must_use]
pub struct Button {
    kind: ButtonKind,
    name: String,
    content: Content,
    size: Size,
    state: State,
    selected: Option<bool>,
    ink: Option<Color>,
}

impl Button {
    pub fn workspace(
        k: &Kit,
        label: impl Into<String>,
        primary: bool,
        shortcut: Option<&str>,
    ) -> El {
        let m = k.ext::<Metrics>();
        let label = label.into();
        let mut action = Self::target(k, &label)
            .items_center()
            .radius(k.radius.md)
            .gap(m.space_8());
        let (ink, hint, pad) = if primary {
            let fill = crate::theme::workspace_primary();
            action = action.fill(fill).hover_fill(fill.alpha(HOVER_OPACITY));
            (
                crate::theme::WORKSPACE_INK,
                crate::theme::WORKSPACE_INK.alpha(crate::theme::SHORTCUT_OPACITY),
                0.0,
            )
        } else {
            action = action
                .fill(k.ext::<Colors>().surface)
                .border(m.stroke(), k.c.border_base)
                .hover_fill(k.c.hover);
            (k.c.text_base, k.c.text_muted, m.stroke())
        };
        action
            .px(m.space_12() + pad)
            .py(m.space_6() + pad)
            .child(
                Text::Body
                    .truncated(k, label)
                    .font(m.popover_text(k.ty.body))
                    .color(ink),
            )
            .children(shortcut.map(|key| {
                Text::Button
                    .truncated(k, key)
                    .font(m.popover_text(k.ty.small_medium))
                    .color(hint)
            }))
    }

    #[cfg(target_os = "linux")]
    pub fn window_controls<S: 'static>(
        k: &Kit,
        maximized: bool,
        close: impl Fn(&mut S, &mut rune::Tx) + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        let button = |id: &str, icon: Icon, name: std::borrow::Cow<'static, str>| {
            Self::tool(
                k,
                name,
                m.control_medium(),
                icon.glyph(m.icon_lg(), k.c.icon_muted)
                    .group_color(k.c.text_base),
            )
            .key(id)
            .radius(m.radius_full())
            .hover_group_pointer()
        };
        let (icon, label) = if maximized {
            (Icon::WindowRestore, crate::tr!("Restore Window"))
        } else {
            (Icon::WindowMaximize, crate::tr!("Maximize"))
        };
        row()
            .no_window_drag()
            .h_full()
            .items_center()
            .gap(m.space_4())
            .ml(m.space_4())
            .px(m.space_8())
            .child(
                button("window-minimize", Icon::Minimize, crate::tr!("Minimize"))
                    .on_press(|_: &mut S, tx: &mut rune::Tx| tx.minimize()),
            )
            .child(
                button("window-maximize", icon, label)
                    .on_press(|_: &mut S, tx: &mut rune::Tx| tx.toggle_maximized()),
            )
            .child(
                button(
                    "window-close",
                    Icon::WindowClose,
                    crate::tr!("Close Window"),
                )
                .on_press(move |s: &mut S, tx: &mut rune::Tx| close(s, tx)),
            )
    }

    pub fn toolbar(k: &Kit, icon: Icon, label: impl Into<String>, size: f32, points: f32) -> El {
        Self::tool(k, label, size, icon.glyph(points, k.c.icon_muted))
    }

    pub fn keyboard_action(control: El) -> El {
        control
            .focusable(true)
            .keyboard_focus_only()
            .tab_always(true)
            .press_on_return()
    }

    pub fn target(k: &Kit, label: impl Into<String>) -> El {
        let edge = k.ext::<Metrics>().stroke();
        let name = label.into();
        Self::keyboard_action(row())
            .role("button")
            .label(&name)
            .help(name)
            .focus_ring(edge, -edge, k.c.bg_accent)
            .cursor(rune::Cursor::Pointer)
    }

    pub fn navigation(button: El, enabled: bool) -> El {
        if enabled {
            button
        } else {
            button
                .disabled(true)
                .inert()
                .layer_opacity(crate::theme::NAV_DISABLED)
        }
    }

    pub fn tool(k: &Kit, label: impl Into<String>, size: f32, glyph: El) -> El {
        Self::target(k, label)
            .size(size, size)
            .center()
            .radius(k.radius.sm)
            .hover_fill(k.c.hover)
            .press_fill(k.c.pressed)
            .child(glyph)
    }

    pub fn new(kind: ButtonKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            name: label.into(),
            content: Content::Label(None),
            size: Size::Default,
            state: State::Rest,
            selected: None,
            ink: None,
        }
    }

    pub fn icon_only(kind: ButtonKind, icon: Icon, name: impl Into<String>) -> Self {
        Self {
            content: Content::Icon(icon),
            ..Self::new(kind, name)
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.content = match self.content {
            Content::Icon(_) => Content::Icon(icon),
            Content::Label(_) => Content::Label(Some(icon)),
        };
        self
    }

    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub fn build(self, k: &Kit) -> El {
        self.build_with_label(k, false)
    }

    pub fn build_on_card(self, k: &Kit) -> El {
        self.build_with_label(k, true)
    }

    fn build_with_label(self, k: &Kit, card: bool) -> El {
        let size = match self.size {
            Size::Compact => ControlSize::Small,
            Size::Default => ControlSize::Regular,
            Size::Large => ControlSize::Large,
        };
        let selected = self.selected == Some(true);
        let mut skin = self.kind.skin(k, selected);
        let m = k.ext::<Metrics>();
        let c = k.c;
        let ghost = self.kind == ButtonKind::Ghost;
        let hovered = matches!(self.state, State::Hover | State::Pressed);
        let primary = self.kind == ButtonKind::Primary && !selected;
        if card && primary {
            skin = skin.fill(c.bg_accent);
        }
        let fill = skin.fill;
        let ink = self.ink.unwrap_or(skin.ink);
        let opacity = if self.state == State::Busy { 0.0 } else { 1.0 };
        let content = |el: El| {
            if primary && self.state == State::Rest {
                el.group_opacity(1.0, HOVER_OPACITY)
            } else if primary && hovered {
                el.opacity(HOVER_OPACITY)
            } else {
                el.opacity(opacity)
            }
        };
        let control = match self.content {
            Content::Icon(icon) => {
                let glyph = if ghost && !selected && self.ink.is_none() {
                    let color = if hovered { c.text_base } else { c.icon_muted };
                    icon.build(k, self.size, color).group_color(c.text_base)
                } else {
                    icon.build(k, self.size, ink)
                };
                let button = rune_kit::IconButton::from_el(content(glyph))
                    .label(&self.name)
                    .skin(skin)
                    .control_size(size)
                    .build(k);
                button.help(self.name)
            }
            Content::Label(icon) => {
                let mut label = Text::Button.truncated(k, self.name.as_str()).color(ink);
                if card {
                    label = label.font(m.popover_text(k.caption()));
                }
                let label = content(label);
                let mut button = rune_kit::Button::new(self.name)
                    .skin(skin)
                    .control_size(size)
                    .label_with(move |_, _| label);
                if let Some(icon) = icon {
                    button = button.leading(content(icon.sized(k.caption().size, ink)));
                }
                let control = button.build(k).gap(m.space_6()).shrink();
                if card {
                    control.px(m.space_10() + m.stroke())
                } else {
                    control
                }
            }
        };
        let control = match self.selected {
            Some(on) => control.checked(on),
            None => control,
        };
        let focus = match self.kind {
            ButtonKind::Primary => c.text_base,
            ButtonKind::Danger => c.danger.icon,
            _ => c.bg_accent,
        };
        let edge = m.stroke();
        let control = control.press_on_return();
        let mut control = control.hover_group_pointer().focus_ring(edge, -edge, focus);
        if self.state == State::Focus {
            control = control.outline(edge, -edge, focus);
        }
        let press = if primary {
            fill.alpha(HOVER_OPACITY)
        } else {
            c.pressed
        };
        if self.state == State::Pressed {
            control = control.fill(press);
        } else {
            control = control.press_fill(press);
            if !ghost && !selected {
                let hover = if primary { press } else { c.hover };
                control = if hovered {
                    control.fill(hover)
                } else {
                    control.hover_fill(hover)
                };
            }
        }
        if ghost && !selected {
            control = control.radius(0.0);
        }
        self.state.finish(control, k, self.size, ink, TRANSPARENT)
    }
}

fn choice_kit(k: &Kit) -> Kit {
    let mut kit = k.clone();
    kit.c.border_focus = TRANSPARENT;
    kit
}

fn choice(k: &Kit, control: El, state: State) -> El {
    let stroke = k.ext::<Metrics>().stroke();
    let control = if state == State::Focus {
        control.outline(stroke, -stroke, k.c.bg_accent)
    } else {
        control.focus_visible_within_ring(stroke, -stroke, k.c.bg_accent)
    };
    state.finish(control, k, Size::Default, k.c.text_base, k.c.bg_base)
}

pub fn toggle(k: &Kit, name: impl Into<String>, checked: bool, state: State) -> El {
    let m = k.ext::<Metrics>();
    let knob = el()
        .size(m.icon_sm(), m.icon_sm())
        .radius(m.radius_full())
        .fill(if checked {
            k.c.text_contrast
        } else {
            k.c.text_muted
        });
    let track = row()
        .size(m.switch_width(), m.icon_lg())
        .px(m.space_2())
        .center_y()
        .radius(m.radius_full());
    let track = if checked {
        track
            .justify_end()
            .fill(k.c.bg_accent)
            .border(m.stroke(), k.c.bg_accent)
    } else {
        track
            .fill(k.ext::<Colors>().surface)
            .border(m.stroke(), k.c.border_base)
    };
    let control = headless::Switch::new(checked, track.child(knob))
        .label(name)
        .build();
    choice(k, control, state)
}

pub fn checkbox(k: &Kit, name: impl Into<String>, checked: bool, state: State) -> El {
    checkbox_state(k, name, Some(checked), state)
}

pub fn checkbox_state(k: &Kit, name: impl Into<String>, checked: Option<bool>, state: State) -> El {
    let m = k.ext::<Metrics>();
    let slot = el()
        .size(m.icon_lg(), m.icon_lg())
        .radius(k.radius.sm)
        .center();
    let mark = match checked {
        Some(false) => slot
            .fill(k.ext::<Colors>().surface)
            .border(m.stroke(), k.c.border_strong),
        Some(true) => slot
            .fill(k.c.bg_accent)
            .child(Icon::Check.sized(m.icon_sm(), k.c.text_contrast)),
        None => slot.fill(k.c.bg_accent).child(
            el().size(m.space_8(), m.space_2())
                .radius(m.radius_full())
                .fill(k.c.text_contrast),
        ),
    };
    let control = headless::Checkbox::new(
        checked == Some(true),
        row().center_y().radius(k.radius.sm).child(mark),
    )
    .indeterminate(checked.is_none())
    .label(name)
    .build();
    choice(k, control, state)
}

pub fn chip(k: &Kit, label: &str, selected: bool) -> El {
    let (m, colors) = (k.ext::<Metrics>(), k.ext::<Colors>());
    let (fill, edge, ink) = if selected {
        (colors.accent_soft, k.c.bg_accent, k.c.bg_accent)
    } else {
        (colors.surface, k.c.border_base, k.c.text_muted)
    };
    row()
        .center_y()
        .h(m.control_small())
        .px(m.space_10())
        .radius(m.radius_full())
        .fill(fill)
        .border(m.stroke(), edge)
        .role("radio")
        .label(label)
        .checked(selected)
        .focusable(true)
        .press_on_return()
        .focus_ring(m.stroke(), -m.stroke(), k.c.bg_accent)
        .child(rune::text(label.to_owned()).font(k.caption()).color(ink))
}

pub fn segmented_row<S: 'static>(
    k: &Kit,
    name: impl Into<String>,
    labels: &[&str],
    selected: usize,
    on_pick: impl Fn(&mut S, usize, &mut rune::Tx) + Clone + 'static,
) -> El {
    let m = k.ext::<Metrics>();
    let mut kit = choice_kit(k);
    kit.ty.ui = k.caption();
    kit.segments_fit_labels = true;
    let Some(mut metrics) = kit.metrics.segmented else {
        return segmented(k, name, labels, Some(selected), State::Rest, on_pick);
    };
    metrics.inset = m.stroke() + m.stroke();
    metrics.gap = m.stroke();
    kit.metrics.segmented = Some(metrics);
    let mut width = metrics.inset + metrics.inset;
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            width += metrics.gap;
        }
        width += rune::text::measure(label, &[], kit.ty.ui, None).0.ceil()
            + metrics.padding_x
            + metrics.padding_x;
    }
    let look = SegmentedLook {
        track_fill: TRANSPARENT,
        track_border_width: 0.0,
        indicator_fill: k.c.bg_accent,
        indicator_border_width: 0.0,
        active_ink: k.c.text_contrast,
        inactive_ink: k.c.text_base,
        ..SegmentedLook::kit(k)
    };
    let control = rune_kit::SegmentedControl::new(labels, Some(selected))
        .label(name)
        .width(Some(width))
        .look(look)
        .on_pick(on_pick)
        .build(&kit);
    let frame = if k.segments_fit_labels {
        row().w(width)
    } else {
        row().w_full()
    };
    frame
        .radius(k.radius.sm)
        .fill(k.ext::<Colors>().surface)
        .border(m.stroke(), k.c.border_base)
        .child(control.shrink())
        .focus_visible_within_ring(m.stroke(), -m.stroke(), k.c.bg_accent)
}

pub fn segmented<S: 'static>(
    k: &Kit,
    name: impl Into<String>,
    labels: &[impl AsRef<str>],
    selected: Option<usize>,
    state: State,
    on_pick: impl Fn(&mut S, usize, &mut rune::Tx) + Clone + 'static,
) -> El {
    let group = rune_kit::SegmentedControl::new(labels, selected)
        .label(name)
        .fit()
        .on_pick(on_pick);
    segments(k, group, labels, state, false)
}

pub fn tabs<S: 'static>(
    k: &Kit,
    name: &str,
    panel_key: &str,
    labels: &[impl AsRef<str>],
    selected: usize,
    on_pick: impl Fn(&mut S, usize, &mut rune::Tx) + Clone + 'static,
) -> El {
    let mut group = rune_kit::SegmentedControl::new(labels, Some(selected))
        .as_tabs()
        .label(name)
        .fit()
        .on_pick(on_pick);
    for i in 0..labels.len() {
        group = group.controls(i, panel_key);
    }
    let m = k.ext::<Metrics>();
    row()
        .pt(m.space_8())
        .px(m.space_10())
        .pb(m.space_4())
        .shrink()
        .child(segments(k, group, labels, State::Rest, true))
}

fn segments(
    k: &Kit,
    mut group: rune_kit::SegmentedControl,
    labels: &[impl AsRef<str>],
    state: State,
    tabs: bool,
) -> El {
    let mut kit = choice_kit(k);
    let m = k.ext::<Metrics>();
    let width = m.stroke();
    if tabs && let Some(metrics) = &mut kit.metrics.segmented {
        metrics.inset = 0.0;
        metrics.padding_x = m.space_10();
        metrics.radius = k.radius.sm;
    }
    kit.ty.ui = if tabs { k.ty.body_medium } else { k.caption() };
    let palette = k.ext::<Colors>();
    let look = SegmentedLook {
        track_fill: if tabs { TRANSPARENT } else { palette.surface },
        track_border_width: width,
        indicator_fill: if tabs {
            palette.accent_soft
        } else {
            k.c.bg_accent
        },
        indicator_border_width: 0.0,
        active_ink: if tabs {
            palette.selected
        } else {
            k.c.text_contrast
        },
        inactive_ink: if tabs { k.c.text_muted } else { k.c.text_base },
        ..SegmentedLook::kit(k)
    };
    for (i, label) in labels.iter().enumerate() {
        let highlight = match (i, state) {
            (0, State::Pressed) => overlay().radius(k.radius.sm).fill(k.c.pressed),
            (0, State::Focus) => {
                overlay()
                    .radius(k.radius.sm)
                    .outline(width, -width, k.c.border_focus)
            }
            _ => focus(k, -width).group_focus_within(format!("segment{i}")),
        };
        group = group.trailing(i, highlight).help(i, label.as_ref());
    }
    if state == State::Hover {
        group = group.segment_state(0, rune_kit::State::Hover);
    }
    state.finish(
        group.look(look).build(&kit).radius(k.radius.sm).shrink(),
        k,
        Size::Default,
        k.c.text_base,
        k.c.layer_01,
    )
}

#[cfg(test)]
#[test]
fn unavailable_actions_ignore_clicks_and_leave_the_tab_order() {
    use rune::{Env, Key, Runtime};

    let (w, h) = crate::DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(
        0,
        |_, _| {
            let k = crate::theme::ColorScheme::default().kit(Metrics::new(1.0));
            let m = k.ext::<Metrics>();
            let action = |key: &'static str, state| {
                Button::icon_only(ButtonKind::Danger, Icon::Trash, key)
                    .state(state)
                    .build(&k)
                    .key(key)
                    .on_press(|n: &mut i32| *n += 1)
            };
            row().children([
                action("disabled", State::Disabled),
                action("busy", State::Busy),
                action("ready", State::Rest),
                Button::toolbar(&k, Icon::Settings, "tool", m.control(), m.icon_md())
                    .on_press(|n: &mut i32| *n += 10),
            ])
        },
        (w.into(), h.into()),
        Env::default(),
    );
    rt.set_tab_visits_controls(true);
    rt.click("disabled");
    rt.click("busy");
    assert_eq!(rt.state, 0);
    rt.key(Key::Tab.into());
    rt.frame(0.0);
    assert!(
        rt.find_all_by_role("button", "ready")
            .iter()
            .any(|e| e.focus_visible)
    );
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    assert_eq!(rt.state, 1);
    rt.key(Key::Tab.into());
    rt.frame(0.0);
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    assert_eq!(rt.state, 11);
    rt.click("ready");
    assert_eq!(rt.state, 12);
}
