use rune::{Color, El, row};
use rune_kit::{ButtonSkin, ButtonVariant, ControlSize, Kit};

use crate::{
    Icon, Size, Text,
    motion::QUICK,
    theme::{Colors, DISABLED_OPACITY, Metrics},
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
    fn preview(self) -> rune_kit::State {
        match self {
            Self::Hover => rune_kit::State::Hover,
            Self::Pressed => rune_kit::State::Pressed,
            Self::Focus => rune_kit::State::Focus,
            _ => rune_kit::State::Rest,
        }
    }

    fn finish(self, control: El, k: &Kit, size: Size, ink: Color, cover: Color) -> El {
        let control = control.instant_changes();
        match self {
            Self::Disabled => control
                .disabled(true)
                .inert()
                .layer_opacity(DISABLED_OPACITY),
            Self::Busy => control.disabled(true).inert().child(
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

fn overlay() -> El {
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
    fn skin(self, k: &Kit, selected: bool) -> ButtonSkin {
        let variant = match self {
            Self::Primary => ButtonVariant::Contrast,
            Self::Secondary => ButtonVariant::Neutral,
            Self::Ghost => ButtonVariant::Ghost,
            Self::Danger => ButtonVariant::Danger,
        };
        let mut skin = ButtonSkin::for_variant(k, variant).sheen(None);
        if self == Self::Danger {
            skin.fill = k.c.danger.bg;
        }
        if selected {
            let ink = if self == Self::Danger {
                k.c.danger.fg
            } else {
                k.c.text_accent
            };
            skin = skin
                .fill(k.ext::<Colors>().accent_soft)
                .ink(ink)
                .icon(ink)
                .ring(Some((k.ext::<Metrics>().stroke(), ink)));
        }
        skin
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
        let ink = skin.ink;
        let opacity = if self.state == State::Busy { 0.0 } else { 1.0 };
        let glyph = |icon: Icon| icon.build(k, self.size, ink).opacity(opacity);
        let control = match self.content {
            Content::Icon(icon) => rune_kit::IconButton::from_el(glyph(icon))
                .help(self.name)
                .skin(skin)
                .control_size(size)
                .state(self.state.preview())
                .build(k),
            Content::Label(icon) => {
                let label = Text::Label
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
        let control = control.no_focus_ring().hover_group().child(focus(k, 0.0));
        self.state
            .finish(control, k, self.size, ink, Color::TRANSPARENT)
    }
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
