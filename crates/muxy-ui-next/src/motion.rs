use rune::{Anim, Curve, Cx, Easing, El, Spring, Transition, tok::motion::REDUCED_FADE};

pub(crate) const DIALOG_SCALE: f32 = 0.97;
pub(crate) const TOOLTIP_FADE: (f64, f64, f32) = (0.0, 0.0, 1.0);
pub const STAGGER: f32 = 0.045;
pub const SCROLL_TIME: f32 = 0.120;
pub const SCROLL_REVEAL: std::time::Duration = std::time::Duration::from_millis(1_250);
pub const NOTICE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
pub(crate) const SUBMENU_GRACE: std::time::Duration = std::time::Duration::from_millis(250);
pub(crate) const QUICK: Curve = Curve::tween(SCROLL_TIME, Easing::EASE_OUT);
const STANDARD: Spring = Spring::new(0.084, 0.0);
const EMPHASIZED: Spring = Spring::new(0.129, 0.1);
const INTERACTION: (Anim, Anim) = (Anim::new(QUICK), Anim::new(QUICK));

pub(crate) const KIT: rune_kit::Motion = rune_kit::Motion {
    control: Spring::NONE,
    overlay: STANDARD,
    disclosure: Spring::NONE,
    hover: Some(INTERACTION),
    press: Some(INTERACTION),
};

fn exit(spring: Spring) -> Spring {
    spring.with_duration(spring.duration * 0.8)
}

pub fn rows(list: El, rows: impl IntoIterator<Item = El>) -> El {
    let rows = rows.into_iter();
    if rows.size_hint().1.is_none_or(|n| n > 12) {
        return list.children(rows);
    }
    list.mount_whole().children(rows.map(|row| {
        row.animated_changes()
            .frame_motion(STANDARD)
            .transition(Transition::opacity())
            .transition_motion(STANDARD, exit(STANDARD))
    }))
}

pub fn root<S: 'static>(el: El, cx: &mut Cx<S>, reduce_motion: bool) -> El {
    cx.reduced_motion(reduce_motion || cx.system_reduced_motion());
    let quick = Token::Quick.resolve(cx);
    el.instant_changes()
        .motion(Spring::NONE)
        .hover_motion_within(quick, quick)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Instant,
    Quick,
    Standard,
    Emphasized,
}

impl Token {
    pub fn resolve<S: 'static>(self, cx: &Cx<S>) -> Curve {
        match self {
            Self::Instant => Curve::Instant,
            _ if cx.is_reduced_motion() => REDUCED_FADE,
            Self::Quick => QUICK,
            Self::Standard => Curve::Spring(STANDARD),
            Self::Emphasized => Curve::Spring(EMPHASIZED),
        }
    }

    pub fn apply<S: 'static>(self, el: El, cx: &Cx<S>) -> El {
        let enter = self.resolve(cx);
        if self == Self::Instant {
            return el
                .instant_changes()
                .motion(Spring::NONE)
                .transition(Transition::none());
        }
        let el = el.animated_changes();
        if let Curve::Spring(spring) = enter {
            return el
                .token_motion(spring)
                .transition_motion(enter, exit(spring));
        }
        let mut el = el.opacity_motion(enter).transition_motion(enter, enter);
        if self == Self::Quick {
            el = el.hover_motion(enter, enter).press_motion(enter, enter);
        }
        if cx.is_reduced_motion() {
            el = el.transition(Transition::opacity());
        }
        el.token_motion(Spring::NONE)
    }
}

#[cfg(test)]
#[test]
fn either_preference_replaces_motion_and_switching_back_restores_it() {
    use std::cell::Cell;

    use rune::{Env, Runtime, el};

    let state = (false, Cell::new([Curve::Instant; 4]));
    let (w, h) = crate::DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(
        state,
        |(reduce, resolved), cx| {
            let view = root(el(), cx, *reduce);
            let tokens = [
                Token::Instant,
                Token::Quick,
                Token::Standard,
                Token::Emphasized,
            ];
            resolved.set(tokens.map(|token| token.resolve(cx)));
            view
        },
        (w.into(), h.into()),
        Env::default(),
    );
    rt.set_system_reduced_motion(false);
    rt.frame(0.0);
    let normal = rt.state.1.get();
    assert!(matches!(
        normal,
        [
            Curve::Instant,
            Curve::Tween { .. },
            Curve::Spring(_),
            Curve::Spring(_)
        ]
    ));
    let reduced = [Curve::Instant, REDUCED_FADE, REDUCED_FADE, REDUCED_FADE];
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert_eq!(rt.state.1.get(), reduced);
    rt.update(|state, _| state.0 = true);
    rt.set_system_reduced_motion(false);
    rt.frame(0.0);
    assert_eq!(rt.state.1.get(), reduced);
    rt.update(|state, _| state.0 = false);
    rt.frame(0.0);
    assert_eq!(rt.state.1.get(), normal);
}
