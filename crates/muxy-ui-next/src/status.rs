use rune::{Anim, Color, Cx, El, col, el, row};
use rune_kit::Kit;

use crate::{
    Icon, Size, Text,
    motion::Token,
    spinner,
    theme::{Colors, Metrics},
};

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
            Self::Neutral => return (c.hover, c.text_muted, c.icon_muted),
            Self::Accent => {
                return (
                    k.ext::<Colors>().accent_soft,
                    k.ext::<Colors>().selected,
                    c.bg_accent,
                );
            }
            Self::Success => c.success,
            Self::Warning => c.warning,
            Self::Danger => c.danger,
            Self::Info => c.info,
        };
        (role.bg, role.fg, role.icon)
    }

    pub fn count<S: 'static>(self, k: &Kit, cx: &Cx<S>, count: usize) -> El {
        if count == 0 {
            return el().a11y_hidden();
        }
        let m = k.ext::<Metrics>();
        let ink = match self {
            Self::Neutral => k.c.text_faint,
            Self::Success | Self::Accent => k.c.text_accent,
            _ => self.colors(k).1,
        };
        let dot = el()
            .size(m.space_7(), m.space_7())
            .radius(m.radius_full())
            .fill(ink);
        row()
            .gap(m.space_2())
            .center_y()
            .child(crossfade(cx, dot, ink).a11y_hidden())
            .child(Text::Caption.truncated(k, count.to_string()).color(ink))
    }

    pub fn badge<S: 'static>(self, k: &Kit, cx: &Cx<S>, value: impl Into<String>) -> El {
        let (bg, fg, _) = self.colors(k);
        let label = value.into();
        let m = k.ext::<Metrics>();
        let badge = row()
            .px(m.space_6())
            .py(m.space_2())
            .radius(k.radius.sm)
            .fill(bg)
            .child(Text::Caption.truncated(k, &label).color(fg).shrink())
            .label(label)
            .shrink();
        crossfade(cx, badge, bg)
    }

    pub fn dot<S: 'static>(self, k: &Kit, cx: &Cx<S>) -> El {
        self.dot_sized(k, cx, k.ext::<Metrics>().status_dot())
    }

    pub fn dot_sized<S: 'static>(self, k: &Kit, cx: &Cx<S>, side: f32) -> El {
        let (_, _, ink) = self.colors(k);
        let m = k.ext::<Metrics>();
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
    pub fn workspace(
        k: &Kit,
        title: impl Into<String>,
        message: impl Into<String>,
        actions: Option<El>,
    ) -> El {
        let m = k.ext::<Metrics>();
        col()
            .w_full()
            .h_full()
            .center()
            .role(if actions.is_some() { "status" } else { "alert" })
            .fill(k.c.bg_base)
            .gap(m.space_16())
            .child(Icon::AppWindow.glyph(m.icon_xxl(), k.c.icon_muted))
            .child(
                Text::Heading
                    .truncated(k, title)
                    .font(m.popover_text(m.heading())),
            )
            .child(
                rune::text(message.into())
                    .wrap()
                    .align(rune::Align::Center)
                    .max_w(m.server_width())
                    .color(k.c.text_muted)
                    .font(m.popover_text(k.ty.body)),
            )
            .children(actions)
    }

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
