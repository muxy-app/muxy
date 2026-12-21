use muxy_ui::components::IconGlyph;
use muxy_ui::controls::{Button, ButtonKind};
use muxy_ui::icon::Icon;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{AnyElement, Context, FontWeight, IntoElement, MouseButton, Window, px};
use muxy_ui::{
    Align, Justify, Length, LiveRegion, Paint, Radius, Space, Stack, Style, Text, TextStyle,
};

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
    let card = Popover::new(style)
        .surface()
        .id("tip-toast")
        .accessibility_id("tip-toast")
        .live_region(LiveRegion::Polite)
        .label(format!("{}\n{text}", tr!("MUXY TIP")))
        .test_selector(|| "tip-toast".into())
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_hover(cx.listener(|model, hovered: &bool, _, cx| model.hover_tip(*hovered, cx)))
        .gap(Space::S5)
        .width(Length::scaled(300.0))
        .max_width((window.viewport_size().width - style.space(Space::S7)).max(px(0.0)))
        .padding(Space::S7)
        .child(heading(style))
        .child(
            Text::new(style, text)
                .test_selector(|| "tip-text".into())
                .text_style(TextStyle::BODY)
                .text_paint(Paint::Fg),
        )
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

fn heading(style: &Style) -> Stack {
    let size = style.metrics.control_small();
    Stack::new(style)
        .align(Align::Center)
        .gap(Space::S3)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .shrink(0.0)
                .justify(Justify::Center)
                .width(size)
                .height(size)
                .radius(Radius::MD)
                .background(Paint::AccentSoft)
                .child(IconGlyph::new(
                    Icon::Lightbulb,
                    style.metrics.icon_xs(),
                    style.paint(Paint::Accent),
                )),
        )
        .child(
            Text::new(style, tr!("MUXY TIP"))
                .text_style(TextStyle::CAPTION.weight(FontWeight::BOLD))
                .text_paint(Paint::Accent)
                .into_element()
                .grow(1.0)
                .basis(Length::relative(0.0)),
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
