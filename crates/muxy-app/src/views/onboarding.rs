pub(crate) mod art;
mod steps;

use std::time::Duration;

use muxy_ui::color::hsla;
use muxy_ui::motion::{Animate, Easing};
use muxy_ui::runtime::{
    self, AnyElement, Context, FluentBuilder, FontWeight, IntoElement, Pixels, Size, Window, px,
};
use muxy_ui::theme::Metrics;
use muxy_ui::{
    Align, Cursor, Direction, Identified, Justify, Length, Paint, PressInfo, Radius, Sides, Space,
    Stack, TextStyle, accessibility, controls,
};

use super::menu::{CloseSubmenu, ConfirmHighlighted, DismissMenu, OpenSubmenu};
use super::overlays::{Dismissal, Mark, OverlayView, Placement};
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::onboarding::{OfferState, Step};

const CARD_WIDTH: f32 = 900.0;
const CARD_HEIGHT: f32 = 580.0;
const CARD_RADIUS: f32 = 16.0;
const ART_RADIUS: f32 = 10.0;
const ART_MARGIN: f32 = 6.0;
const ART_SHARE: f32 = 0.56;
const ART_MIN_CARD_WIDTH: f32 = 760.0;
const WINDOW_MARGIN: f32 = 16.0;
pub(crate) const BACKDROP_ALPHA: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) card: Size<Pixels>,
    pub(crate) art: Option<Size<Pixels>>,
}

impl Layout {
    pub(crate) fn of(viewport: Size<Pixels>, metrics: Metrics) -> Self {
        let margin = px(WINDOW_MARGIN) * 2.0;
        let card = Size {
            width: metrics
                .scaled(CARD_WIDTH)
                .min((viewport.width - margin).max(px(0.0))),
            height: metrics
                .scaled(CARD_HEIGHT)
                .min((viewport.height - margin).max(px(0.0))),
        };
        let inset = metrics.scaled(ART_MARGIN) * 2.0;
        let art = (card.width >= metrics.scaled(ART_MIN_CARD_WIDTH)).then(|| Size {
            width: card.width * ART_SHARE - inset,
            height: card.height - inset,
        });
        Self { card, art }
    }
}

pub(crate) struct OnboardingModal;

impl OverlayView for OnboardingModal {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::OwnBackdrop
    }

    fn moves_window(&self) -> bool {
        true
    }

    fn on_dismiss(&self, _: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        Dismissal::Stay
    }

    fn on_close(&self, model: &mut AppModel, cx: &mut Context<AppModel>) {
        model.onboarding_hidden(cx);
    }
}

fn render(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let Some(tour) = &model.onboarding.tour else {
        return muxy_ui::empty();
    };
    let m = model.metrics;
    let viewport = window.viewport_size();
    let layout = Layout::of(viewport, m);
    let step = tour.step;
    let card = muxy_ui::popover::Popover::new(&model.style())
        .dialog(
            viewport,
            "onboarding",
            tr!("Welcome to Muxy"),
            layout.card.width,
        )
        .test_selector(|| "onboarding".into())
        .accessibility_id("onboarding")
        .key_context(super::form::menu_context());
    let card = card
        .contain_focus(&model.overlay_focus)
        .on_action(cx.listener(|model, _: &DismissMenu, _, cx| model.finish_onboarding(cx)))
        .on_action(cx.listener(|model, _: &CloseSubmenu, _, cx| model.step_onboarding(false, cx)))
        .on_action(cx.listener(|model, _: &OpenSubmenu, _, cx| {
            if model
                .onboarding
                .tour
                .as_ref()
                .is_some_and(|tour| tour.step.next().is_some())
            {
                model.step_onboarding(true, cx);
            }
        }))
        .on_action(
            cx.listener(|model, _: &ConfirmHighlighted, _, cx| model.step_onboarding(true, cx)),
        )
        .direction(Direction::Row)
        .padding(Space::ZERO)
        .gap(Space::ZERO)
        .height(layout.card.height)
        .max_height(layout.card.height)
        .clip(true)
        .radius(Radius::scaled(CARD_RADIUS))
        .when_some(layout.art, |card, art| {
            card.child(
                window_mover(model, "onboarding-art-drag", cx)
                    .fixed()
                    .relative()
                    .margin(Sides::ALL, Length::scaled(ART_MARGIN))
                    .width(art.width)
                    .height(art.height)
                    .child(tour.art.clone()),
            )
        })
        .child(column(step, layout.art.is_some(), model, cx));
    let card = if model.quick.reduce_motion() {
        card.into_any_element()
    } else {
        card.animate(
            "onboarding-card",
            Duration::from_millis(420),
            Easing::EaseOutQuint,
            |card, delta| {
                card.opacity(delta)
                    .margin(Sides::TOP, px((1.0 - delta) * 14.0))
            },
        )
    };
    window_mover(model, "onboarding-backdrop", cx)
        .flex_layout(Direction::Row)
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .align(Align::Center)
        .justify(Justify::Center)
        .background(hsla(0.0, 0.0, 0.0, BACKDROP_ALPHA))
        .occlude(true)
        .child(card)
        .into_any_element()
}

fn window_mover(
    model: &AppModel,
    id: &'static str,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    controls::WindowDragArea::new(&model.style(), id).on_drag(
        cx.listener(|model, _: &PressInfo, window, cx| {
            model.overlay_focus.focus(window, cx);
            super::titlebar::begin_window_move(
                model,
                &super::titlebar::BeginWindowMove,
                window,
                cx,
            );
        }),
        super::workspace::Zoom,
    )
}

fn column(step: Step, art_shown: bool, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let body = steps::body(step, art_shown, model, cx);
    let body = if model.quick.reduce_motion() {
        body.into_any_element()
    } else {
        body.animate(
            ("onboarding-step", step.index()),
            Duration::from_millis(360),
            Easing::EaseOutQuint,
            |body, delta| {
                body.opacity(delta)
                    .margin(Sides::LEFT, px((1.0 - delta) * 16.0))
            },
        )
    };
    Stack::new(&model.style())
        .direction(Direction::Column)
        .flexible()
        .min_width(Length::ZERO)
        .height(Length::FULL)
        .child(header(step, model, cx))
        .child(
            muxy_ui::Scroll::new(&model.style(), "onboarding-body")
                .block()
                .flexible()
                .min_height(Length::ZERO)
                .padding_on(Sides::HORIZONTAL, Space::S9)
                .padding_on(Sides::BOTTOM, Space::S6)
                .child(body),
        )
        .child(footer(step, model, cx))
}

fn header(step: Step, model: &AppModel, cx: &mut Context<AppModel>) -> Stack<Identified> {
    window_mover(model, "onboarding-header", cx)
        .flex_layout(Direction::Row)
        .fixed()
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .height(Length::scaled(48.0))
        .padding_on(Sides::LEFT, Space::S9)
        .padding_on(Sides::RIGHT, Space::S7)
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::Accent)
                .child(accessibility::label(
                    "onboarding-progress",
                    tr!("%lld of %lld", step.index() + 1, Step::ALL.len()),
                )),
        )
        .when(step.next().is_some(), |header| {
            header.child(
                Stack::block(&model.style())
                    .id("onboarding-skip")
                    .test_selector(|| "onboarding-skip".into())
                    .accessibility_id("onboarding-skip")
                    .role(runtime::Role::Button)
                    .label(tr!("Skip Tour"))
                    .padding_on(Sides::HORIZONTAL, Space::S4)
                    .padding_on(Sides::VERTICAL, Space::S2)
                    .radius(Radius::SM)
                    .cursor(Cursor::PointingHand)
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::FgMuted)
                    .hover(|style| style.background(Paint::Hover).text_paint(Paint::Fg))
                    .focused(|style| style.background(Paint::Hover).text_paint(Paint::Fg))
                    .on_press(runtime::MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .child(tr!("Skip Tour"))
                    .on_activate(cx.listener(|model, _, _, cx| model.finish_onboarding(cx))),
            )
        })
}

fn footer(step: Step, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let next_label = match step {
        Step::Welcome => tr!("Start Tour"),
        Step::Shortcuts => tr!("Get Started"),
        _ => tr!("Continue"),
    };
    let next = if install_is_the_next_move(step, model) {
        controls::ButtonKind::Secondary
    } else {
        controls::ButtonKind::Primary
    };
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .justify(Justify::SpaceBetween)
        .gap(Space::S4)
        .padding_on(Sides::HORIZONTAL, Space::S9)
        .padding_on(Sides::VERTICAL, Space::S7)
        .child(dots(step, model, cx))
        .child(
            Stack::new(style)
                .align(Align::Center)
                .fixed()
                .gap(Space::S3)
                .when_some(step.previous(), |row, _| {
                    row.child(
                        Stack::block(style)
                            .test_selector(|| "onboarding-back".into())
                            .child(
                                controls::Button::new(
                                    style,
                                    "settings-button-onboarding-back",
                                    &tr!("Back"),
                                )
                                .on_activate(
                                    cx.listener(|model, _, _, cx| model.step_onboarding(false, cx)),
                                ),
                            ),
                    )
                })
                .child(
                    Stack::block(style)
                        .test_selector(|| "onboarding-next".into())
                        .child(
                            controls::Button::new(
                                style,
                                "settings-button-onboarding-next",
                                &next_label,
                            )
                            .kind(next)
                            .on_activate(
                                cx.listener(|model, _, _, cx| model.step_onboarding(true, cx)),
                            ),
                        ),
                ),
        )
}

fn install_is_the_next_move(step: Step, model: &AppModel) -> bool {
    step == Step::Extensions
        && model.offers_to_install() > 0
        && !model
            .onboarding
            .offers
            .iter()
            .any(|offer| matches!(offer.state, OfferState::Failed(_)))
}

fn dots(step: Step, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let theme = &model.theme;
    Stack::new(&model.style())
        .align(Align::Center)
        .fixed()
        .gap(Space::S1)
        .children(Step::ALL.into_iter().map(|target| {
            let current = target == step;
            Stack::new(&model.style())
                .align(Align::Center)
                .id(("onboarding-dot", target.index()))
                .test_selector(move || format!("onboarding-dot-{}", target.index()))
                .accessibility_id(format!("onboarding-dot-{}", target.index()))
                .role(runtime::Role::Button)
                .label(tr!(
                    "Go to step %lld of %lld",
                    target.index() + 1,
                    Step::ALL.len()
                ))
                .justify(Justify::Center)
                .size(Length::scaled(14.0))
                .radius(Radius::FULL)
                .cursor(Cursor::PointingHand)
                .focused(|style| style.background(Paint::Hover))
                .on_activate(cx.listener(move |model, _, _, cx| {
                    model.show_onboarding_step(target, cx);
                }))
                .child(
                    Stack::block(&model.style())
                        .size(Length::scaled(if current { 8.0 } else { 6.0 }))
                        .radius(Radius::FULL)
                        .background(if current { theme.accent } else { theme.fg_dim }),
                )
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxy_ui::runtime::size;

    #[test]
    fn a_roomy_window_shows_the_card_at_full_size_with_art() {
        let layout = Layout::of(size(px(1400.0), px(900.0)), Metrics::new(1.0));
        assert_eq!(layout.card, size(px(CARD_WIDTH), px(CARD_HEIGHT)));
        assert!(layout.art.is_some());
    }

    #[test]
    fn a_small_window_shrinks_the_card_and_drops_the_art() {
        let layout = Layout::of(size(px(640.0), px(400.0)), Metrics::new(1.0));
        assert_eq!(layout.card, size(px(608.0), px(368.0)));
        assert_eq!(layout.art, None);
    }

    #[test]
    fn a_larger_interface_size_scales_the_card_until_the_window_stops_it() {
        let layout = Layout::of(size(px(1000.0), px(1000.0)), Metrics::new(1.5));
        assert_eq!(layout.card, size(px(968.0), px(CARD_HEIGHT * 1.5)));
        assert_eq!(layout.art, None);
    }
}
