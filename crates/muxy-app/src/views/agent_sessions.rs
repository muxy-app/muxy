mod filters;
mod rows;

pub(crate) use filters::ProvidersMenu;
pub(crate) use rows::age_label;

use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::floating::FloatingCard;
use muxy_ui::icon::Icon;
use muxy_ui::panel::{
    PanelAction, PanelChrome, PanelControl, PanelFrame, PanelId, PanelMode, PanelPlacement,
    PanelPosition, PanelSizeBounds, PanelSizing, PanelStyle,
};
use muxy_ui::picker::{Confirm, Dismiss, SelectNext, SelectPrevious, TabPressed};
use muxy_ui::runtime::{
    AnyElement, Color, Context, FluentBuilder, Focusable, IntoElement, MouseButton, Role,
    SharedString, Window, px,
};
use muxy_ui::{
    Align, BorderWidth, Direction, Identified, Justify, Length, Measure, Paint, PressInfo, Radius,
    Sides, Space, Stack, TextStyle, accessibility,
};

use super::tab_activity::provider_icon;
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::agent_sessions::PANEL;

pub(crate) fn button(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let toggle = model.agent_sessions.toggle.clone();
    muxy_ui::controls::IconButton::toolbar(
        &model.style(),
        "toggle-agent-sessions",
        model.tooltip(tr!("Agent Sessions"), ShortcutId::ToggleAgentSessions),
        Icon::History,
    )
    .label(tr!("Agent Sessions"))
    .test_selector(|| "toggle-agent-sessions".into())
    .child(Measure::new(&model.style(), move |bounds| {
        toggle.set(Some(bounds));
    }))
    .on_click(cx.listener(|model, _, window, cx| {
        cx.stop_propagation();
        model.toggle_agent_sessions(window, cx);
    }))
}

pub(crate) fn panel_content(
    content: AnyElement,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    if !model.appearance.agent_sessions_visible
        || model.panels.placement(&PanelId::new(PANEL)).is_none()
    {
        return content;
    }
    let m = model.metrics;
    let scale = m.multiplier();
    let placement = model.agent_sessions_placement();
    let right = placement.position == PanelPosition::Right;
    let pinned = placement.mode == PanelMode::Pinned;
    let sizing = sizing(&placement, model, window);
    let extent = px(sizing.layout().dimension() + 1.0);
    let cursor = placement.position.resize_cursor();
    let owner = cx.weak_entity();
    let frame = PanelFrame::new(
        placement,
        sizing,
        chrome(model, cx),
        body(model, cx),
        move |dimension, _, cx| {
            let _ = owner.update(cx, |model, cx| {
                let size = Some(dimension / scale);
                let saved = if right {
                    model.appearance.agent_sessions_width = size;
                    model.settings.appearance.agent_sessions_width
                } else {
                    model.appearance.agent_sessions_height = size;
                    model.settings.appearance.agent_sessions_height
                };
                if !model.agent_sessions.resize.is_active() && size != saved {
                    model.save_appearance(cx);
                }
                cx.notify();
            });
        },
        PanelStyle::new(model.theme.clone(), m),
    )
    .grip(model.webview_grip(None, cursor));
    let body = Stack::new(&model.style())
        .test_selector(|| "agent-sessions-panel".into())
        .relative()
        .fill()
        .min_width(Length::ZERO)
        .min_height(Length::ZERO)
        .when(!right, |row| row.direction(Direction::Column))
        .child(
            Stack::block(&model.style())
                .relative()
                .flexible()
                .min_width(Length::ZERO)
                .min_height(Length::ZERO)
                .clip(true)
                .child(content),
        );
    if pinned {
        return body.child(frame).into_any_element();
    }
    body.child(
        Stack::block(&model.style())
            .id("floating-agent-sessions")
            .absolute()
            .right(Length::ZERO)
            .bottom(Length::ZERO)
            .max_width(Length::FULL)
            .max_height(Length::FULL)
            .when(right, |view| view.top(Length::ZERO).width(extent))
            .when(!right, |view| view.left(Length::ZERO).height(extent))
            .on_press_outside(cx.listener(|model, event: &PressInfo, window, cx| {
                let on_toggle = model
                    .agent_sessions
                    .toggle
                    .get()
                    .is_some_and(|bounds| bounds.contains(&event.position));
                if model.overlay.is_none() && model.appearance.agent_sessions_visible && !on_toggle
                {
                    model.toggle_agent_sessions(window, cx);
                }
            }))
            .child(frame)
            .child(model.webview_occlusion()),
    )
    .into_any_element()
}

fn sizing(placement: &PanelPlacement, model: &AppModel, window: &Window) -> PanelSizing {
    let m = model.metrics;
    let viewport = window.viewport_size();
    let (dimension, bounds) = if placement.position == PanelPosition::Right {
        (
            model.appearance.agent_sessions_width.unwrap_or(320.0),
            PanelSizeBounds::new(
                f32::from(m.scaled(240.0)),
                (f32::from(viewport.width) - model.sidebar_width() - 100.0)
                    .min(f32::from(m.scaled(800.0))),
            ),
        )
    } else {
        (
            model.appearance.agent_sessions_height.unwrap_or(220.0),
            PanelSizeBounds::new(
                f32::from(m.scaled(120.0)),
                (f32::from(viewport.height) - 160.0).min(f32::from(m.scaled(600.0))),
            ),
        )
    };
    PanelSizing::new(
        placement,
        f32::from(m.scaled(dimension)),
        bounds,
        model.agent_sessions.resize.clone(),
    )
}

fn focus_search(model: &AppModel, window: &mut Window, cx: &mut Context<AppModel>) {
    if let Some(input) = &model.agent_sessions.input {
        input.focus_handle(cx).focus(window, cx);
    }
}

fn icon_button(
    id: &'static str,
    icon: Icon,
    tooltip: SharedString,
    color: Color,
    model: &AppModel,
) -> Stack<Identified> {
    let m = model.metrics;
    muxy_ui::controls::IconButton::compact(&model.style(), id, tooltip, icon, m.icon_xs(), color)
}

fn chrome(model: &AppModel, cx: &mut Context<AppModel>) -> PanelChrome {
    let m = model.metrics;
    let placement = model.agent_sessions_placement();
    let [header, refresh, position, mode, close, detach] = model.agent_sessions.controls.clone();
    let detached = model.appearance.agent_sessions_detached;
    let refresh = if model.agent_sessions.task.is_some() {
        PanelAction::element(
            "refresh-agent-sessions",
            tr!("Loading session history…"),
            super::tab_activity::spinner_in(
                "agent-session-loading",
                m.icon_sm(),
                cx.entity_id(),
                model,
            ),
            refresh,
            |_, _| {},
        )
    } else {
        let owner = cx.weak_entity();
        PanelAction::icon(
            "refresh-agent-sessions",
            tr!("Refresh sessions"),
            Icon::Refresh,
            refresh,
            move |_, cx| {
                let _ = owner.update(cx, AppModel::refresh_agent_sessions);
            },
        )
    };
    let owner = cx.weak_entity();
    let close_key = model.shortcut_label(ShortcutId::ToggleAgentSessions);
    let control = |id: &'static str, control: PanelControl, focus| {
        let owner = owner.clone();
        let key = matches!(control, PanelControl::Close)
            .then(|| close_key.clone())
            .flatten();
        PanelAction::control(id, control, focus, move |window, cx| {
            let _ = owner.update(cx, |model, cx| match control {
                PanelControl::Close => model.toggle_agent_sessions(window, cx),
                PanelControl::Move(_) => model.move_agent_sessions(false, cx),
                PanelControl::Mode(_) => model.move_agent_sessions(true, cx),
                PanelControl::Detach(detached) => {
                    model.set_agent_sessions_detached(!detached, window, cx);
                }
            });
        })
        .shortcut(key)
    };
    let chrome = PanelChrome::new(
        tr!("Agent Sessions"),
        Some(
            IconGlyph::new(Icon::History, m.font_footnote(), model.theme.fg_muted)
                .into_any_element(),
        ),
        header,
        control(
            "agent-sessions-position",
            PanelControl::Move(placement.position),
            position,
        ),
        control(
            "agent-sessions-pin",
            PanelControl::Mode(placement.mode),
            mode,
        ),
        control("close-agent-sessions", PanelControl::Close, close),
        PanelStyle::new(model.theme.clone(), m),
    )
    .with_trailing_action(refresh)
    .with_detach_action(control(
        "agent-sessions-detach",
        PanelControl::Detach(detached),
        detach,
    ));
    if detached {
        chrome.without_move_action().without_mode_action()
    } else {
        chrome
    }
}

pub(crate) fn floating(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    if !model.agent_sessions_detached_shown() {
        return None;
    }
    let id = PanelId::new(PANEL);
    let owner = cx.weak_entity();
    let drag_owner = owner.clone();
    let drag_id = id.clone();
    let header = Stack::block(&model.style())
        .fixed()
        .on_press(MouseButton::Left, move |event: &PressInfo, window, cx| {
            let _ = drag_owner.update(cx, |model, cx| {
                model.begin_floating_drag(&drag_id, None, event.position, window, cx);
            });
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(chrome(model, cx));
    let press_owner = owner.clone();
    let press_id = id.clone();
    Some(
        FloatingCard::new(
            "floating-agent-sessions",
            model.agent_sessions_frame(window),
            model.theme.clone(),
            model.metrics,
        )
        .on_resize(move |edges, pointer, window, cx| {
            let _ = owner.update(cx, |model, cx| {
                model.begin_floating_drag(&id, edges, pointer, window, cx);
            });
        })
        .on_press(move |_, cx| {
            let _ = press_owner.update(cx, |model, cx| model.raise_floating(&press_id, cx));
        })
        .child(
            Stack::new(&model.style())
                .direction(Direction::Column)
                .test_selector(|| "agent-sessions-panel".into())
                .fill()
                .min_height(Length::ZERO)
                .radius(Radius::XL)
                .clip(true)
                .child(header)
                .child(body(model, cx)),
        )
        .child(model.webview_occlusion())
        .into_any_element(),
    )
}

fn search(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let m = model.metrics;
    let theme = &model.theme;
    let has_query = model
        .agent_sessions
        .input
        .as_ref()
        .is_some_and(|input| !input.read(cx).text().is_empty());
    Stack::new(&model.style())
        .align(Align::Center)
        .fixed()
        .height(m.control_large())
        .padding_on(Sides::LEFT, Space::S4)
        .padding_on(Sides::RIGHT, Space::S2)
        .gap(Space::S3)
        .border_width(Sides::BOTTOM, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .child(IconGlyph::new(Icon::Search, m.icon_md(), theme.fg_muted))
        .child(
            Stack::new(&model.style())
                .test_selector(|| "agent-session-search-input".into())
                .flexible()
                .min_width(Length::ZERO)
                .children(model.agent_sessions.input.clone()),
        )
        .when(has_query, |bar| {
            bar.child(
                Stack::block(&model.style())
                    .test_selector(|| "clear-session-search".into())
                    .child(
                        icon_button(
                            "clear-session-search",
                            Icon::X,
                            tr!("Clear search"),
                            theme.fg_muted,
                            model,
                        )
                        .on_accessible_click(cx.listener(
                            |model, _, window, cx| {
                                model.clear_session_search(cx);
                                focus_search(model, window, cx);
                            },
                        )),
                    ),
            )
        })
        .child(filters::button(model, cx))
}

fn body(model: &AppModel, cx: &mut Context<AppModel>) -> Stack<Identified> {
    Stack::new(&model.style())
        .direction(Direction::Column)
        .id("agent-sessions")
        .role(Role::Group)
        .accessibility_id("agent-sessions")
        .label(tr!("Agent Sessions"))
        .key_context(muxy_ui::picker::KEY_CONTEXT)
        .on_action(cx.listener(|model, _: &SelectNext, _, cx| model.move_agent_session(false, cx)))
        .on_action(
            cx.listener(|model, _: &SelectPrevious, _, cx| model.move_agent_session(true, cx)),
        )
        .on_action(cx.listener(|model, _: &Confirm, _, cx| model.resume_selected_agent_session(cx)))
        .on_action(cx.listener(|model, _: &TabPressed, window, cx| {
            model.toggle_session_providers(window, cx);
        }))
        .on_action(cx.listener(|model, _: &Dismiss, _, cx| {
            let has_query = model
                .agent_sessions
                .input
                .as_ref()
                .is_some_and(|input| !input.read(cx).text().is_empty());
            if has_query {
                model.clear_session_search(cx);
            } else {
                model.focus_owner.request_active_pane();
                cx.notify();
            }
        }))
        .flexible()
        .min_height(Length::ZERO)
        .min_width(Length::ZERO)
        .clip(true)
        .child(search(model, cx))
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_height(Length::ZERO)
                .clip(true)
                .map(|body| {
                    if model.agent_sessions.filtered.is_empty() {
                        body.child(empty(model, cx))
                    } else {
                        body.child(rows::list(model, cx))
                    }
                }),
        )
        .children(notices(model))
}

fn notices(model: &AppModel) -> Option<Stack> {
    let listing = &model.agent_sessions.listing;
    let messages: Vec<SharedString> = listing
        .limited
        .then(|| tr!("Some history exceeds the scan limit."))
        .into_iter()
        .chain(
            listing
                .warnings
                .iter()
                .map(|(provider, _)| tr!("Could not read some %@ sessions.", provider.name())),
        )
        .collect();
    (!messages.is_empty()).then(|| {
        Stack::new(&model.style())
            .direction(Direction::Column)
            .fixed()
            .gap(Space::S1)
            .padding_on(Sides::HORIZONTAL, Space::S4)
            .padding_on(Sides::VERTICAL, Space::S3)
            .border_width(Sides::TOP, BorderWidth::Hairline)
            .border_paint(Paint::Border)
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(Paint::FgMuted)
            .children(messages.into_iter().enumerate().map(|(index, message)| {
                accessibility::label(("agent-session-notice", index), message)
            }))
    })
}

fn empty(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let (message, reset) = if model
        .state
        .current_project()
        .is_none_or(|project| !project.server_id.is_local())
    {
        (
            tr!("Select a local project to browse its saved agent sessions."),
            false,
        )
    } else if model.agent_sessions.scope.is_none() || model.agent_sessions.roots.is_none() {
        (
            tr!("The project or home directory could not be found."),
            false,
        )
    } else if model.agent_sessions.task.is_some() {
        (tr!("Loading session history…"), false)
    } else if model.agent_sessions.listing.sessions.is_empty() {
        (tr!("No agent sessions in this project"), false)
    } else if model.appearance.agent_sessions_providers.is_empty() {
        (tr!("No providers selected"), true)
    } else {
        (tr!("No matching sessions"), true)
    };
    Stack::new(&model.style())
        .direction(Direction::Column)
        .fill()
        .align(Align::Center)
        .justify(Justify::Center)
        .padding(Space::S6)
        .gap(Space::S4)
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::default().align(muxy_ui::TextAlign::Center))
                .text_style(TextStyle::BODY)
                .text_paint(Paint::FgMuted)
                .child(accessibility::label("agent-sessions-empty", message)),
        )
        .when(reset, |body| {
            body.child(
                muxy_ui::controls::Button::new(
                    &model.style(),
                    "settings-button-reset-session-filters",
                    &tr!("Reset filters"),
                )
                .on_activate(cx.listener(|model, _, window, cx| {
                    model.clear_session_search(cx);
                    model.all_session_providers(cx);
                    focus_search(model, window, cx);
                }))
                .test_selector(|| "reset-session-filters".into()),
            )
        })
}
