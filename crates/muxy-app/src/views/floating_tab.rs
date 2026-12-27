use muxy_ui::{
    Align, Cursor, Direction, Length, Paint, PressInfo, Radius, Sides, Space, Stack, TextStyle,
};
use std::collections::HashMap;

use muxy_app_core::{FloatScope, Tab, TabWindowId};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::floating::{FloatingCard, minimized};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    AnyElement, Context, FluentBuilder, IntoElement, MouseButton, Pixels, SharedString, Window, px,
};
use muxy_ui::theme::Metrics;

use super::{splits, tab_window};
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::tab_windows::Surface;
use crate::model::tab_windows::floating::panel;

pub(crate) fn cards(
    model: &mut AppModel,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) -> HashMap<TabWindowId, AnyElement> {
    model
        .shown_floats()
        .into_iter()
        .filter_map(|id| {
            let card = model.drawing(Surface::Tab(id), |model| card(model, id, window, cx))?;
            Some((id, card))
        })
        .collect()
}

fn card(
    model: &mut AppModel,
    id: TabWindowId,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let tab = model
        .window_tab(id)
        .and_then(|tab| model.tab(tab))
        .cloned()?;
    model.place_float(id, window);
    take_focus(model, id, window, cx);
    let frame = model.float_frame(id, window)?;
    let bare = model.headers_on_top(&tab);
    let m = model.metrics;
    let theme = model.theme.clone();
    let resize_owner = cx.weak_entity();
    let press_owner = cx.weak_entity();
    let body = splits::tab_window_body(&tab, model, cx);
    Some(
        FloatingCard::new(
            SharedString::from(format!("floating-tab-{id}")),
            frame,
            theme.clone(),
            m,
        )
        .on_resize(move |edges, pointer, window, cx| {
            let _ = resize_owner.update(cx, |model, cx| {
                model.begin_floating_drag(&panel(id), edges, pointer, window, cx);
            });
        })
        .on_press(move |_, cx| {
            let _ = press_owner.update(cx, |model, cx| {
                model.enter_float(id, cx);
            });
        })
        .child(
            Stack::new(&model.style())
                .direction(Direction::Column)
                .test_selector(|| "floating-tab".into())
                .fill()
                .min_height(Length::ZERO)
                .radius(Radius::XL)
                .clip(true)
                .background(Paint::Bg)
                .capture_key_down(cx.listener(move |model, event, window, cx| {
                    model.enter_surface(Surface::Tab(id));
                    model.cancel_drag_on_escape(event, window, cx);
                }))
                .when(!bare, |card| {
                    card.child(bar(id, &tab, model, cx)).child(
                        Stack::block(&model.style())
                            .height(Length::px(1.0))
                            .fixed()
                            .background(Paint::Border),
                    )
                })
                .child(
                    Stack::new(&model.style())
                        .direction(Direction::Column)
                        .test_selector(|| "floating-tab-content".into())
                        .flexible()
                        .min_height(Length::ZERO)
                        .clip(true)
                        .padding_on(
                            if bare {
                                Sides::ALL
                            } else {
                                Sides::HORIZONTAL | Sides::BOTTOM
                            },
                            Space::px(f32::from(corner_inset(m))),
                        )
                        .child(body),
                ),
        )
        .child(model.webview_occlusion())
        .into_any_element(),
    )
}

fn corner_inset(metrics: Metrics) -> Pixels {
    (metrics.radius_xl() * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil()
}

fn take_focus(
    model: &mut AppModel,
    id: TabWindowId,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) {
    let requested = model.tab_windows.key_window() == Some(id)
        && model.overlay.is_none()
        && model.focus_owner.wants_active_pane();
    if requested {
        model.focus_owner.settle();
    }
    if (model.tab_windows.take_focus(id) || requested) && model.overlay.is_none() {
        model.focus_active(window, cx);
    }
}

fn bar(id: TabWindowId, tab: &Tab, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let owner = cx.weak_entity();
    let everywhere = model.float_scope(id) == Some(FloatScope::AllProjects);
    let elsewhere = model.tab_windows.key_window() != Some(id);
    let project = model
        .tab_project(tab.id)
        .map_or_default(|project| project.name.as_str());
    let scope_label = if everywhere {
        tr!("Show Only in %@", project)
    } else {
        tr!("Show in All Projects")
    };
    Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(|| "floating-tab-bar".into())
        .fixed()
        .height(Length::scaled(32.0))
        .padding_on(Sides::LEFT, Space::S5)
        .padding_on(Sides::RIGHT, Space::S2)
        .gap(Space::S2)
        .cursor(Cursor::OpenHand)
        .on_press(MouseButton::Left, move |event: &PressInfo, window, cx| {
            let _ = owner.update(cx, |model, cx| {
                model.enter_surface(Surface::Tab(id));
                model.begin_floating_drag(&panel(id), None, event.position, window, cx);
            });
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(
            Stack::new(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .child(tab_window::title(tab, elsewhere, model, cx)),
        )
        .child(tab_window::button(
            "floating-tab-scope",
            if everywhere {
                Icon::Globe
            } else {
                Icon::Folder
            },
            &scope_label,
            Some(if everywhere {
                ShortcutId::ShowFloatingTerminalInItsProject
            } else {
                ShortcutId::ShowFloatingTerminalInAllProjects
            }),
            model,
            cx.listener(move |model, _, _, cx| model.toggle_float_scope(id, cx)),
        ))
        .child(tab_window::button(
            "floating-tab-minimize",
            Icon::Minus,
            &tr!("Minimize"),
            None,
            model,
            cx.listener(move |model, _, _, cx| model.minimize_float(id, cx)),
        ))
        .child(tab_window::button(
            "floating-tab-dock",
            Icon::Window,
            &tr!("Dock as Tab"),
            Some(ShortcutId::DockFloatingTerminal),
            model,
            cx.listener(move |model, _, _, cx| model.return_tab_window(id, None, cx)),
        ))
        .child(tab_window::button(
            "floating-tab-close",
            Icon::X,
            &tr!("Close"),
            None,
            model,
            cx.listener(move |model, _, _, cx| model.close_tab_window(id, cx)),
        ))
        .into_any_element()
}

pub(crate) fn minimized_row(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let floats = model.minimized_floats();
    if floats.is_empty() {
        return None;
    }
    let m = model.metrics;
    let bottom = if model.appearance.status_bar_visible {
        m.status_bar_height()
    } else {
        px(0.0)
    };
    Some(
        muxy_ui::Scroll::new(&model.style(), "minimized-floats")
            .axis(muxy_ui::ScrollAxis::Horizontal)
            .test_selector(|| "minimized-floats".into())
            .absolute()
            .right(Space::S6)
            .bottom(bottom + m.spacing6())
            .max_width((window.viewport_size().width - m.spacing6() * 2.0).max(px(0.0)))
            .gap(Space::S4)
            .occlude(true)
            .children(
                floats
                    .into_iter()
                    .filter_map(|id| minimized_pill(id, model, cx)),
            )
            .into_any_element(),
    )
}

fn minimized_pill(
    id: TabWindowId,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let tab = model.window_tab(id).and_then(|tab| model.tab(tab))?;
    let m = model.metrics;
    let mut title = model.webview_title(tab, cx).to_owned();
    if title.is_empty() {
        title = tr!("Terminal").to_string();
    }
    let label = SharedString::from(format!("{}: {title}", tr!("Restore Pane")));
    let title = SharedString::from(title);
    let truncation = model.truncations.of(format!("pill-{id}"));
    let tooltip =
        (!model.hides_name_tooltips(cx)).then(|| truncation.tooltip(title.clone(), &model.style()));
    let icon = super::tab_activity::icon(
        tab,
        model,
        m.icon_md(),
        muxy_ui::components::IconGlyph::new(Icon::Terminal, m.icon_md(), model.theme.fg)
            .into_any_element(),
    );
    Some(
        minimized(&model.style(), format!("minimized-float-{id}"))
            .when_some(tooltip, Stack::tooltip_view)
            .test_selector(move || format!("minimized-float-{id}"))
            .label(label)
            .relative()
            .fixed()
            .gap(Space::S4)
            .width(Length::scaled(176.0))
            .height(Length::scaled(32.0))
            .padding_on(Sides::HORIZONTAL, Space::S5)
            .text_paint(Paint::Fg)
            .text_style(TextStyle::BODY)
            .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_activate(cx.listener(move |model, _, _, cx| {
                cx.stop_propagation();
                model.reveal_float(id, cx);
            }))
            .child(icon)
            .child(
                Stack::block(&model.style())
                    .relative()
                    .min_width(Length::ZERO)
                    .truncate()
                    .child(title.clone())
                    .child(truncation.watch(&model.style(), title)),
            )
            .child(model.webview_occlusion())
            .into_any_element(),
    )
}
