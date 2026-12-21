use muxy_ui::controls::Button;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, SharedString, Window, px,
};
use muxy_ui::{Identified, Justify, Length, Paint, Space, Stack, Style, Text, TextStyle};

use super::overlays::{Mark, OverlayView, Placement};
use crate::l10n::{tr, tr_key, translate};
use crate::model::{AppModel, UpdateAction};

pub(crate) struct UpdatesPopover;

impl OverlayView for UpdatesPopover {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(model, window, cx)
    }

    fn placement(&self, model: &AppModel) -> Placement {
        Placement::above_while(model.appearance.status_bar_visible, model.update_anchor())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }
}

fn render(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let style = &model.style();
    let popover = Popover::new(style);
    let details = model.update_details();
    let separate_server_action = model.server_update_pending()
        && details
            .as_ref()
            .and_then(|details| details.action)
            .is_none_or(|(action, _)| {
                !matches!(
                    action,
                    UpdateAction::RestartServer | UpdateAction::RetryServer | UpdateAction::Connect
                )
            });
    let (app, server) = model.update_versions();
    let width = style
        .metrics
        .scaled(360.0)
        .min((window.viewport_size().width - px(16.0)).max(px(0.0)));
    let mut panel = popover
        .scroll("update-popover")
        .test_selector(|| "update-popover".into())
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .track_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &super::menu::DismissMenu, _, cx| model.dismiss_overlay(cx)),
        )
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .width(width)
        .max_height(
            (window.viewport_size().height - style.metrics.status_bar_height() - px(16.0))
                .max(px(0.0)),
        )
        .child(
            popover
                .header()
                .justify(Justify::SpaceBetween)
                .child(tr!("Muxy updates"))
                .child(
                    Button::new(style, "settings-button-close-updates", &tr!("Close"))
                        .size(muxy_ui::controls::ControlSize::Small)
                        .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx))),
                ),
        );
    let mut content = popover
        .body()
        .child(version_row(style, tr!("App"), app))
        .child(version_row(style, tr!("Server"), server));
    let mut actions = Vec::new();
    if let Some(details) = details {
        content = if details.failed {
            content.child(muxy_ui::toast::callout(
                style,
                muxy_ui::toast::ToastKind::Warning,
                details.label,
                details.description,
            ))
        } else {
            content
                .child(
                    Text::new(style, details.label)
                        .text_style(TextStyle::default().weight(FontWeight::MEDIUM)),
                )
                .child(Text::new(style, details.description).text_paint(Paint::FgMuted))
        };
        if let Some((action, label)) = details.action {
            actions.push(action_button(action, label, model, cx));
        }
    } else {
        content =
            content.child(Text::new(style, tr!("No pending updates.")).text_paint(Paint::FgMuted));
    }
    if separate_server_action {
        content = content
            .child(popover.divider())
            .child(
                Text::new(style, tr!("The installed app includes a server update. Restarting the server ends all terminal sessions."))
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::FgMuted),
            );
        let (action, label) = model.server_update_action();
        actions.push(action_button(action, label, model, cx));
    }
    if model.update_scheduled() {
        actions.push(action_button(
            UpdateAction::CancelSchedule,
            tr_key!("Cancel scheduled update"),
            model,
            cx,
        ));
    }
    panel = panel.child(content);
    if !actions.is_empty() {
        panel = panel.child(popover.footer().wrap(true).children(actions));
    }
    panel.into_any_element()
}

fn action_button(
    action: UpdateAction,
    label: &'static str,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let id = match action {
        UpdateAction::RestartServer | UpdateAction::RetryServer => "server-update-action",
        UpdateAction::Connect => "connect-update-action",
        UpdateAction::CancelSchedule => "cancel-scheduled-update",
        _ => "update-action",
    };
    Button::new(
        &model.style(),
        format!("settings-button-{id}"),
        &translate(label),
    )
    .size(muxy_ui::controls::ControlSize::Small)
    .enabled(model.update_action_enabled(action))
    .test_selector(move || id.into())
    .on_activate(cx.listener(move |model, _, _, cx| model.perform_update_action(action, cx)))
}

fn version_row(style: &Style, label: SharedString, version: String) -> Stack {
    Stack::new(style)
        .gap(Space::S6)
        .child(
            Text::new(style, label)
                .width(Length::scaled(44.0))
                .into_element()
                .shrink(0.0),
        )
        .child(
            Text::new(style, version)
                .min_width(Length::ZERO)
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted),
        )
}
