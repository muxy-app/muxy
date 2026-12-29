use muxy_protocol::AgentProvider;
use muxy_ui::components::IconGlyph;
use muxy_ui::grouped_list::{self, ActionState};
use muxy_ui::icon::Icon;
use muxy_ui::menu::{HighlightFirst, HighlightLast, Typed, find_typed};
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, App, Context, FluentBuilder, FocusHandle, IntoElement, KeyDownEvent,
    MouseButton, Role, SharedString, Toggled, Window, px,
};
use muxy_ui::{Identified, Length, Paint, Scroll, Stack, TextStyle, controls};

use super::{AppModel, provider_icon};
use crate::l10n::tr;
use muxy_app_core::agent_sessions::{PROVIDERS, supported};

use crate::views::overlays::{Mark, Overlay, OverlayView, Placement};

fn all_selected(model: &AppModel) -> bool {
    PROVIDERS
        .into_iter()
        .filter(|provider| supported(*provider))
        .all(|provider| {
            model
                .appearance
                .agent_sessions_providers
                .contains(&provider)
        })
}

pub(super) fn button(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let anchor = model.agent_sessions.anchor.clone();
    let state = ActionState {
        active: !all_selected(model),
        open: matches!(model.overlay, Some(Overlay::SessionProviders)),
    };
    Stack::block(&model.style())
        .fixed()
        .test_selector(|| "session-provider-filter".into())
        .child(
            grouped_list::action(
                &model.style(),
                "session-provider-filter",
                tr!("Filter providers"),
                Icon::ListFilter,
                state,
            )
            .expanded(state.open)
            .on_accessible_click(
                cx.listener(|model, _, window, cx| model.toggle_session_providers(window, cx)),
            ),
        )
        .measure_children(move |bounds| anchor.set(bounds.first().copied()))
}

fn supported_providers() -> Vec<AgentProvider> {
    PROVIDERS
        .into_iter()
        .filter(|provider| supported(*provider))
        .collect()
}

pub(crate) struct ProvidersMenu;

impl OverlayView for ProvidersMenu {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        providers(model, window, cx)
    }

    fn placement(&self, model: &AppModel) -> Placement {
        Placement::Below(model.agent_sessions.anchor.clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn returns_focus_to(&self, model: &AppModel, cx: &App) -> Option<FocusHandle> {
        if !model.appearance.agent_sessions_visible {
            return None;
        }
        let input = model.agent_sessions.input.as_ref()?;
        Some(runtime::Focusable::focus_handle(input, cx))
    }
}

fn providers(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let style = &model.style();
    let popover = Popover::new(style)
        .scroll("session-providers")
        .role(Role::Menu)
        .accessibility_id("session-providers")
        .label(tr!("Include providers"))
        .test_selector(|| "session-providers".into())
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .track_focus(&model.overlay_focus)
        .width(Length::scaled(240.0))
        .max_height((window.viewport_size().height - m.scaled(40.0)).max(px(0.0)))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let mut menu = with_menu_keys(popover, cx)
        .child(Popover::new(style).header().child(tr!("Include providers")));
    for (index, provider) in supported_providers().into_iter().enumerate() {
        menu = menu.child(provider_row(index, provider, model, cx));
    }
    menu.child(Popover::new(style).divider())
        .child(
            Popover::new(style)
                .menu_row(
                    "session-unsupported",
                    true,
                    model.agent_sessions.highlighted_provider == supported_providers().len(),
                )
                .on_pointer_move(cx.listener(|model, _, _, cx| {
                    model.highlight_provider_row(supported_providers().len(), cx);
                }))
                .role(Role::MenuItem)
                .accessibility_id("session-unsupported")
                .test_selector(|| "session-unsupported".into())
                .label(tr!("Unavailable providers"))
                .expanded(model.agent_sessions.show_unsupported)
                .text_paint(Paint::FgMuted)
                .child(IconGlyph::new(
                    if model.agent_sessions.show_unsupported {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    m.icon_sm(),
                    theme.fg_muted,
                ))
                .child(tr!("Unavailable providers"))
                .on_click(cx.listener(|model, _, _, cx| model.toggle_unsupported_providers(cx))),
        )
        .when(model.agent_sessions.show_unsupported, |menu| {
            menu.child(unsupported(model))
        })
        .child(provider_actions(model, cx))
        .into_any_element()
}

fn with_menu_keys(menu: Scroll, cx: &mut Context<AppModel>) -> Scroll {
    menu.on_action(
        cx.listener(|model, _: &super::super::menu::DismissMenu, _, cx| {
            model.dismiss_overlay(cx);
        }),
    )
    .on_key_down(cx.listener(|model, event: &KeyDownEvent, _, cx| {
        let now = cx.background_executor().now();
        match model.agent_sessions.typing.press(&event.keystroke, now) {
            Some(Typed::Confirm) => press_provider_row(model, cx),
            Some(Typed::Find(typed)) => {
                let labels = provider_labels();
                let current = Some(model.agent_sessions.highlighted_provider);
                let labels = labels.iter().map(|label| Some(label.as_ref()));
                if let Some(row) = find_typed(labels, current, &typed) {
                    model.highlight_provider_row(row, cx);
                }
            }
            None => return,
        }
        cx.stop_propagation();
    }))
    .on_action(cx.listener(|model, _: &HighlightFirst, _, cx| {
        model.agent_sessions.typing.clear();
        model.highlight_provider_row(0, cx);
    }))
    .on_action(cx.listener(|model, _: &HighlightLast, _, cx| {
        model.agent_sessions.typing.clear();
        model.highlight_provider_row(provider_rows() - 1, cx);
    }))
    .on_action(
        cx.listener(|model, _: &super::super::menu::HighlightNext, _, cx| {
            model.agent_sessions.typing.clear();
            let next = (model.agent_sessions.highlighted_provider + 1) % provider_rows();
            model.highlight_provider_row(next, cx);
        }),
    )
    .on_action(
        cx.listener(|model, _: &super::super::menu::HighlightPrevious, _, cx| {
            model.agent_sessions.typing.clear();
            let count = provider_rows();
            let previous = (model.agent_sessions.highlighted_provider + count - 1) % count;
            model.highlight_provider_row(previous, cx);
        }),
    )
    .on_action(
        cx.listener(|model, _: &super::super::menu::ConfirmHighlighted, _, cx| {
            press_provider_row(model, cx);
        }),
    )
}

fn provider_rows() -> usize {
    supported_providers().len() + 1
}

fn provider_labels() -> Vec<SharedString> {
    supported_providers()
        .into_iter()
        .map(|provider| provider.name().into())
        .chain([tr!("Unavailable providers")])
        .collect()
}

fn press_provider_row(model: &mut AppModel, cx: &mut Context<AppModel>) {
    match supported_providers().get(model.agent_sessions.highlighted_provider) {
        Some(provider) => model.toggle_session_provider(*provider, cx),
        None => model.toggle_unsupported_providers(cx),
    }
}

fn provider_actions(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    Popover::new(style)
        .footer()
        .child(
            controls::Button::new(style, "settings-button-session-select-none", &tr!("Clear"))
                .size(controls::ControlSize::Small)
                .enabled(!model.appearance.agent_sessions_providers.is_empty())
                .on_activate(
                    cx.listener(|model, _, _, cx| model.set_session_providers(Vec::new(), cx)),
                )
                .test_selector(|| "session-select-none".into()),
        )
        .child(
            controls::Button::new(
                style,
                "settings-button-session-select-all",
                &tr!("Select all"),
            )
            .size(controls::ControlSize::Small)
            .enabled(!all_selected(model))
            .on_activate(cx.listener(|model, _, _, cx| model.all_session_providers(cx)))
            .test_selector(|| "session-select-all".into()),
        )
}

fn provider_row(
    index: usize,
    provider: AgentProvider,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let m = model.metrics;
    let selected = model
        .appearance
        .agent_sessions_providers
        .contains(&provider);
    let count = PROVIDERS
        .iter()
        .position(|candidate| *candidate == provider)
        .map_or(0, |index| model.agent_sessions.list.counts[index]);
    Popover::new(&model.style())
        .menu_row(
            ("session-provider", index),
            true,
            model.agent_sessions.highlighted_provider == index,
        )
        .on_pointer_move(
            cx.listener(move |model, _, _, cx| model.highlight_provider_row(index, cx)),
        )
        .role(Role::MenuItemCheckBox)
        .accessibility_id(format!("session-provider-{index}"))
        .label(provider.name())
        .toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .description(count.to_string())
        .test_selector(move || format!("session-provider-{index}"))
        .child(provider_icon(provider, m.icon_sm(), model))
        .child(
            Stack::block(&model.style())
                .flexible()
                .child(provider.name()),
        )
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(count.to_string()),
        )
        .child(
            Popover::new(&model.style())
                .current_mark(selected, model.agent_sessions.highlighted_provider == index),
        )
        .on_click(cx.listener(move |model, _, _, cx| model.toggle_session_provider(provider, cx)))
}

fn unsupported(model: &AppModel) -> Stack {
    let m = model.metrics;
    Stack::block(&model.style()).children(
        PROVIDERS
            .into_iter()
            .enumerate()
            .filter(|(_, provider)| !supported(*provider))
            .map(|(index, provider)| {
                Popover::new(&model.style())
                    .row(("unsupported-session-provider", index), false, false)
                    .role(Role::MenuItem)
                    .label(provider.name())
                    .description(tr!("Not supported"))
                    .disabled(true)
                    .child(provider_icon(provider, m.icon_sm(), model))
                    .child(
                        Stack::block(&model.style())
                            .flexible()
                            .child(provider.name()),
                    )
                    .child(
                        Stack::block(&model.style())
                            .text_style(TextStyle::FOOTNOTE)
                            .child(tr!("Not supported")),
                    )
                    .child(Popover::new(&model.style()).current_mark(false, false))
            }),
    )
}
