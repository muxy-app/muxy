use rune::{Anim, Color, Cx, El, col, el, row};
use rune_kit::{Badge, Kit};

use crate::{Icon, Size, Text, motion::Token, spinner, theme::Metrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Info,
}

impl Status {
    fn colors(self, k: &Kit) -> (Color, Color, Color) {
        let c = k.c;
        let role = match self {
            Self::Neutral => return (c.layer_01, c.text_muted, c.icon_muted),
            Self::Accent => return (c.bg_contrast, c.text_contrast, c.bg_accent),
            Self::Success => c.success,
            Self::Warning => c.warning,
            Self::Danger => c.danger,
            Self::Info => c.info,
        };
        (role.bg, role.fg, role.icon)
    }

    pub fn count<S: 'static>(self, k: &Kit, cx: &Cx<S>, count: usize) -> El {
        self.badge(k, cx, count.to_string())
    }

    pub fn badge<S: 'static>(self, k: &Kit, cx: &Cx<S>, value: impl Into<String>) -> El {
        let (bg, fg, _) = self.colors(k);
        let label = value.into();
        let badge = Badge::new("")
            .colors(bg, fg, None)
            .leading(Text::Label.truncated(k, &label).color(fg))
            .build(k)
            .label(label)
            .shrink();
        crossfade(cx, badge, bg)
    }

    pub fn dot<S: 'static>(self, k: &Kit, cx: &Cx<S>) -> El {
        let (_, _, ink) = self.colors(k);
        let m = k.ext::<Metrics>();
        let side = m.status_dot();
        let dot = el().size(side, side).radius(m.radius_full()).fill(ink);
        crossfade(cx, dot, ink).a11y_hidden()
    }
}

fn crossfade<S: 'static>(cx: &Cx<S>, surface: El, color: Color) -> El {
    let layer = Token::Quick.apply(surface.key(color.hex()), cx);
    row()
        .mount_whole()
        .shrink()
        .child(layer.frame_motion(Anim::INSTANT))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentState {
    Empty(Icon),
    Loading,
    Error,
}

impl ContentState {
    pub fn build(
        self,
        k: &Kit,
        title: impl Into<String>,
        message: impl Into<String>,
        action: Option<El>,
    ) -> El {
        let m = k.ext::<Metrics>();
        let c = k.c;
        let icon = match self {
            Self::Empty(icon) => icon.build(k, Size::Large, c.icon_muted),
            Self::Loading => spinner(k, Size::Large, c.text_accent),
            Self::Error => Icon::TriangleAlert.build(k, Size::Large, c.danger.fg),
        };
        let details = col()
            .w_full()
            .center()
            .gap(m.space_8())
            .busy(self == Self::Loading)
            .role(if self == Self::Error {
                "alert"
            } else {
                "status"
            })
            .child(icon)
            .child(Text::Title.truncated(k, title))
            .child(Text::Body.truncated(k, message).color(c.text_muted));
        col()
            .w_full()
            .shrink()
            .center()
            .padding(m.space_16())
            .gap(m.space_16())
            .child(details)
            .children(action)
    }
}
