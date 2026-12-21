use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, IntoElement, MouseButton, Role, px};
use muxy_ui::{
    Align, BorderWidth, Cursor, Justify, Length, Measure, Paint, Radius, Sides, Space, Stack,
    TextStyle,
};

use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::project_apps::Listed;

fn shown(model: &AppModel) -> Option<&Listed> {
    if !model.appearance.open_in_app_button || !model.appearance.top_bar_buttons_visible {
        return None;
    }
    model.project_apps_directory()?;
    model.default_project_app()
}

fn width(model: &AppModel) -> f32 {
    let m = model.metrics;
    f32::from(
        m.icon_md() + m.spacing4() * 2.0 + px(1.0) + m.control_medium() + px(2.0) + m.spacing2(),
    )
}

pub(super) fn control(model: &AppModel, cx: &mut Context<AppModel>) -> Option<(AnyElement, f32)> {
    let shown = shown(model)?;
    Some((render(shown, model, cx), width(model)))
}

fn render(shown: &Listed, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let anchor = model.project_apps.anchor.clone();
    Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(|| "open-in-ide".into())
        .relative()
        .fixed()
        .height(m.control_medium())
        .margin(Sides::RIGHT, Space::S2)
        .radius(Radius::MD)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .background(Paint::Surface)
        .clip(true)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::Fg)
        .child(Measure::new(&model.style(), move |bounds| {
            anchor.set(Some(bounds));
        }))
        .child(primary_button(shown, model, cx))
        .child(
            Stack::block(&model.style())
                .fixed()
                .width(Length::px(1.0))
                .height(Length::scaled(14.0))
                .background(Paint::Border),
        )
        .child(menu_button(model, cx))
        .into_any_element()
}

fn primary_button(
    shown: &Listed,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> impl IntoElement {
    let m = model.metrics;
    let theme = &model.theme;
    let icon = shown.icon.clone().map_or_else(
        || {
            IconGlyph::new(
                if shown.app.is_file_manager() {
                    Icon::Folder
                } else {
                    Icon::Code
                },
                m.icon_md(),
                theme.fg,
            )
            .into_any_element()
        },
        |image| {
            muxy_ui::Image::bitmap(&model.style(), image)
                .size(m.icon_md())
                .into_any_element()
        },
    );
    let name = tr!("Open Project in %@", shown.app.name.clone());
    Stack::new(&model.style())
        .align(Align::Center)
        .id("open-in-ide-primary")
        .role(Role::Button)
        .accessibility_id("open-in-ide-primary")
        .label(name.clone())
        .test_selector(|| "open-in-ide-primary".into())
        .height(Length::FULL)
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.background(Paint::Hover))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|model, _, _, cx| {
            cx.stop_propagation();
            model.open_project_in_default(cx);
        }))
        .child(icon)
        .tooltip(model.tooltip(name, ShortcutId::OpenProjectInDefaultApp))
}

fn menu_button(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let m = model.metrics;
    let theme = &model.theme;
    let name = tr!("Choose App to Open Project");
    Stack::new(&model.style())
        .align(Align::Center)
        .id("open-in-ide-menu")
        .role(Role::Button)
        .accessibility_id("open-in-ide-menu")
        .label(name.clone())
        .test_selector(|| "open-in-ide-menu".into())
        .justify(Justify::Center)
        .width(m.control_medium())
        .height(Length::FULL)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.background(Paint::Hover))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|model, _, window, cx| {
            cx.stop_propagation();
            model.open_project_apps_menu(window, cx);
        }))
        .child(IconGlyph::new(
            Icon::ChevronDown,
            m.icon_xs(),
            theme.fg_muted,
        ))
        .tooltip(name)
}
