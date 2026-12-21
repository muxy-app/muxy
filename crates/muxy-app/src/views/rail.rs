use muxy_ui::controls::{Glyph, IconButton};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, IntoElement, MouseButton, px};
use muxy_ui::{Align, BorderWidth, Justify, Length, Paint, Sides, Space, Stack};

use crate::l10n::tr;
use crate::model::AppModel;

pub(super) fn toggle(model: &AppModel, cx: &mut Context<AppModel>) -> Option<AnyElement> {
    if model.rail_items().is_empty() {
        return None;
    }
    let m = model.metrics;
    Some(
        Stack::new(&model.style())
            .align(Align::Center)
            .test_selector(|| "toggle-rail".into())
            .fixed()
            .justify(Justify::Center)
            .size(m.control_medium())
            .margin(Sides::RIGHT, Space::S2)
            .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                IconButton::glyph(
                    &model.style(),
                    "toggle-rail",
                    tr!("Toggle Rail"),
                    Glyph::new(Icon::PanelRight, Length::ICON_LG),
                    Length::scaled(22.0),
                    None,
                )
                .expanded(model.appearance.rail_expanded)
                .on_accessible_click(cx.listener(|model, _, _, cx| {
                    cx.stop_propagation();
                    model.toggle_rail(cx);
                })),
            )
            .into_any_element(),
    )
}

pub(super) fn content(
    content: AnyElement,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    if !model.rail_shown() {
        return content;
    }

    Stack::new(&model.style())
        .fill()
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .height(Length::FULL)
                .child(content),
        )
        .child(
            muxy_ui::Scroll::new(&model.style(), "rail")
                .test_selector(|| "rail".into())
                .fixed()
                .align(Align::Center)
                .gap(Space::S2)
                .width(px(width(model)))
                .height(Length::FULL)
                .padding_on(Sides::VERTICAL, Space::S2)
                .background(Paint::Bg)
                .border_width(Sides::LEFT, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .children(model.rail_buttons(cx)),
        )
        .into_any_element()
}

pub(crate) fn width(model: &AppModel) -> f32 {
    if !model.rail_shown() {
        return 0.0;
    }
    let m = model.metrics;
    f32::from(m.control_medium() + m.spacing2() * 2.0)
}
