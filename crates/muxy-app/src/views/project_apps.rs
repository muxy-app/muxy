use muxy_core::shortcuts::ShortcutId;
use muxy_ui::bars::{split_action, split_button, split_chevron};
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, IntoElement, MouseButton, px};
use muxy_ui::{Identified, Sides, Space, Stack};

use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::project_apps::Listed;
use crate::views::menu::Item;
use crate::views::overlays::Overlay;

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

pub(super) fn width_shown(model: &AppModel) -> f32 {
    shown(model).map_or(0.0, |_| width(model))
}

pub(super) fn control(model: &AppModel, cx: &mut Context<AppModel>) -> Option<AnyElement> {
    Some(render(shown(model)?, model, cx))
}

pub(super) fn chooser(model: &AppModel) -> Option<Item> {
    shown(model)?;
    Some(Item::submenu(
        tr!("Choose App to Open Project"),
        model.project_app_items(),
    ))
}

fn render(shown: &Listed, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    split_button(
        &model.style(),
        model.project_apps.anchor.clone(),
        primary_button(shown, model, cx),
        menu_button(model, cx),
    )
    .test_selector(|| "open-in-ide".into())
    .margin(Sides::RIGHT, Space::S2)
    .into_any_element()
}

fn menu_open(model: &AppModel) -> bool {
    let anchor = model.project_apps.anchor.get();
    anchor.is_some()
        && matches!(&model.overlay, Some(Overlay::Menu(menu)) if menu.popup.drops_from == anchor)
}

fn primary_button(
    shown: &Listed,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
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
    split_action(&model.style(), "open-in-ide-primary", name.clone(), false)
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|model, _, _, cx| {
            cx.stop_propagation();
            model.open_project_in_default(cx);
        }))
        .child(icon)
        .tooltip(model.tooltip(name, ShortcutId::OpenProjectInDefaultApp))
}

fn menu_button(model: &AppModel, cx: &mut Context<AppModel>) -> Stack<Identified> {
    let style = &model.style();
    let name = tr!("Choose App to Open Project");
    let open = menu_open(model);
    split_action(style, "open-in-ide-menu", name.clone(), open)
        .expanded(open)
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|model, _, window, cx| {
            cx.stop_propagation();
            model.open_project_apps_menu(window, cx);
        }))
        .child(split_chevron(style, "open-in-ide-menu", open))
        .tooltip(name)
}
