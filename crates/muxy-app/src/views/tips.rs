use muxy_ui::controls::{Button, ButtonKind};
use muxy_ui::runtime::{AnyElement, Context, IntoElement, MouseButton, Window, px};
use muxy_ui::{Justify, Length, LiveRegion, Space, Stack, Style, Text};

use crate::l10n::tr;
use crate::model::AppModel;

pub(super) fn toast(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let toast = model.tips.toast.as_ref()?;
    let style = &model.style();
    let progress = toast.motion.sample(window);
    let status_bar = if model.appearance.status_bar_visible {
        style.metrics.status_bar_height()
    } else {
        px(0.0)
    };
    let text = model.tips.current();
    let title = tr!("MUXY TIP");
    let card = muxy_ui::toast::tip(
        style,
        title.clone(),
        Text::new(style, text.clone()).test_selector(|| "tip-text".into()),
    )
    .id("tip-toast")
    .accessibility_id("tip-toast")
    .live_region(LiveRegion::Polite)
    .label(format!("{title}\n{text}"))
    .test_selector(|| "tip-toast".into())
    .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .on_hover(cx.listener(|model, hovered: &bool, _, cx| model.hover_tip(*hovered, cx)))
    .width(Length::scaled(300.0))
    .max_width((window.viewport_size().width - style.space(Space::S7)).max(px(0.0)))
    .child(actions(style, cx))
    .child(model.webview_occlusion());
    Some(
        Stack::block(style)
            .absolute()
            .right(Space::S6)
            .bottom(status_bar + style.space(Space::S6) - style.space(Space::S4) * (1.0 - progress))
            .opacity(progress)
            .child(card)
            .into_any_element(),
    )
}

fn actions(style: &Style, cx: &mut Context<AppModel>) -> Stack {
    let turn_off = Button::new(
        style,
        "settings-button-tip-turn-off",
        &tr!("Don't Show Tips"),
    )
    .size(muxy_ui::controls::ControlSize::Small)
    .preserve_focus()
    .test_selector(|| "tip-turn-off".into())
    .on_activate(cx.listener(|model, _, _, cx| model.turn_off_tips(cx)));
    let got_it = Button::new(style, "settings-button-tip-got-it", &tr!("Got It"))
        .size(muxy_ui::controls::ControlSize::Small)
        .kind(ButtonKind::Primary)
        .preserve_focus()
        .test_selector(|| "tip-got-it".into())
        .on_activate(cx.listener(|model, _, _, cx| model.hide_tip(cx)));
    Stack::new(style)
        .wrap(true)
        .justify(Justify::End)
        .gap(Space::S3)
        .children([turn_off, got_it].map(|button| Stack::block(style).child(button)))
}
