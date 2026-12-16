use rune::{Color, El, Spring, row};
use rune_kit::{ButtonSkin, ButtonVariant, ControlSize, Kit};

use crate::{
    Icon, Size, Text,
    motion::QUICK,
    theme::{Colors, DISABLED_OPACITY, Metrics, TRANSPARENT},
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

pub fn spinner(k: &Kit, size: Size, color: Color) -> El {
    rune_kit::Spinner::new()
        .size(size.icon(*k.ext::<Metrics>()))
        .color(color)
        .build(k)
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
        let variant = match (self, selected) {
            (Self::Danger, _) => ButtonVariant::Danger,
            (Self::Ghost, _) | (_, true) => ButtonVariant::Ghost,
            (Self::Primary, false) => ButtonVariant::Contrast,
            (Self::Secondary, false) => ButtonVariant::Neutral,
        };
        let mut skin = ButtonSkin::for_variant(k, variant).sheen(None);
        let colors = k.ext::<Colors>();
        let ink = match self {
            Self::Danger => {
                skin.fill = k.c.danger.bg;
                colors.danger
            }
            _ if selected => {
                skin.fill = colors.accent_soft;
                colors.selected
            }
            Self::Primary => skin.ink,
            _ => colors.button,
        };
        if selected {
            skin = skin.ring(Some((k.ext::<Metrics>().stroke(), ink)));
        }
        skin.ink(ink).icon(ink)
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
        let size = match self.size {
            Size::Compact => ControlSize::Small,
            Size::Default => ControlSize::Regular,
            Size::Large => ControlSize::Large,
        };
        let skin = self.kind.skin(k, self.selected == Some(true));
        let ink = self.ink.unwrap_or(skin.ink);
        let opacity = if self.state == State::Busy { 0.0 } else { 1.0 };
        let glyph = |icon: Icon| icon.build(k, self.size, ink).opacity(opacity);
        let control = match self.content {
            Content::Icon(icon) => {
                let button = rune_kit::IconButton::from_el(glyph(icon))
                    .label(&self.name)
                    .skin(skin)
                    .control_size(size)
                    .state(self.state.preview())
                    .build(k);
                crate::Tooltip::new(self.name).build(button)
            }
            Content::Label(icon) => {
                let label = Text::Button
                    .truncated(k, self.name.as_str())
                    .color(ink)
                    .opacity(opacity);
                let mut button = rune_kit::Button::new(self.name)
                    .skin(skin)
                    .control_size(size)
                    .state(self.state.preview())
                    .label_with(move |_, _| label);
                if let Some(icon) = icon {
                    button = button.leading(glyph(icon));
                }
                button.build(k).gap(k.ext::<Metrics>().space_6()).shrink()
            }
        };
        let control = match self.selected {
            Some(on) => control.checked(on),
            None => control,
        };
        let control = control
            .no_focus_ring()
            .hover_group()
            .child(focus(k, k.ext::<Metrics>().space_2()));
        self.state.finish(control, k, self.size, ink, TRANSPARENT)
    }
}

fn choice_kit(k: &Kit) -> Kit {
    let mut kit = k.clone();
    kit.motion.control = Spring::NONE;
    kit.c.border_focus = TRANSPARENT;
    kit
}

fn choice(k: &Kit, control: El, state: State) -> El {
    let m = k.ext::<Metrics>();
    let control = control
        .h(m.control_compact())
        .px(m.space_4())
        .radius(k.radius.sm)
        .hover_group()
        .child(focus(k, 0.0));
    let visual = state.preview();
    let control = k.overlay_state(control, visual, state == State::Hover, state == State::Rest);
    let control = if state == State::Focus {
        control.outline(m.focus_width(), 0.0, k.c.border_focus)
    } else {
        control
    };
    state.finish(control, k, Size::Default, k.c.text_base, k.c.layer_01)
}

pub fn toggle(k: &Kit, name: impl Into<String>, checked: bool, state: State) -> El {
    let control = rune_kit::Switch::new(checked)
        .label(name)
        .hide_label()
        .flat()
        .build(&choice_kit(k));
    choice(k, control, state)
}

pub fn checkbox(k: &Kit, name: impl Into<String>, checked: bool, state: State) -> El {
    let control = rune_kit::Checkbox::new(checked)
        .label(name)
        .hide_label()
        .icon(Icon::Check.svg())
        .build(&choice_kit(k));
    choice(k, control, state)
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
    segments(k, group, labels, state)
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
    segments(k, group, labels, State::Rest)
}

fn segments(
    k: &Kit,
    mut group: rune_kit::SegmentedControl,
    labels: &[impl AsRef<str>],
    state: State,
) -> El {
    let width = k.ext::<Metrics>().focus_width();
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
        group.build(&choice_kit(k)).shrink(),
        k,
        Size::Default,
        k.c.text_base,
        k.c.layer_01,
    )
}

#[cfg(test)]
#[test]
fn unavailable_actions_ignore_clicks_and_leave_the_tab_order() {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let (w, h) = crate::DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(
        0,
        |_, _| {
            let k = crate::theme::ColorScheme::default().kit(Metrics::new(1.0));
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
            ])
        },
        (w.into(), h.into()),
        Env::default(),
    );
    rt.set_tab_visits_controls(true);
    rt.click("disabled");
    rt.click("busy");
    assert_eq!(rt.state, 0);
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(
        rt.find_all_by_role("button", "ready")
            .iter()
            .any(|e| e.focus_visible)
    );
    rt.click("ready");
    assert_eq!(rt.state, 1);
}
