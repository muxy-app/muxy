use gpui::{
    AnyElement, Context, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, px,
};
use muxy_ui::accessibility;
use muxy_ui::components::ButtonInteraction;
use muxy_ui::controls::{self, Style};
use muxy_ui::l10n::translate;
use muxy_ui::popover;
use muxy_ui::tr;

use super::overlays::{Mark, OverlayView, Placement};
use crate::model::{AppModel, ServerStatus};

pub(crate) struct ServerPopover;

impl OverlayView for ServerPopover {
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
        Placement::above_while(model.appearance.status_bar_visible, model.server_anchor())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }
}

fn status_color(status: ServerStatus, model: &AppModel) -> Hsla {
    match status {
        ServerStatus::Connected => model.theme.accent,
        ServerStatus::Disconnected => model.theme.danger,
        ServerStatus::Connecting | ServerStatus::Restarting | ServerStatus::Stopping => {
            model.theme.warning
        }
    }
}

fn control_text(remote: Option<&str>, status: ServerStatus) -> SharedString {
    let status = translate(status.label());
    match remote {
        Some(server) => format!("{server} · {status}"),
        None => format!("{} · {status}", tr!("Server")),
    }
    .into()
}

pub(crate) fn control(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let m = model.metrics;
    let theme = &model.theme;
    let status = model.server_status();
    let anchor = model.server_anchor();
    let server = model.status_server();
    let remote = (!server.is_local()).then(|| model.server_label(server));
    let text = control_text(remote.as_deref(), status);
    div()
        .id("project-server-status")
        .role(Role::Button)
        .accessibility_id("project-connection-status")
        .aria_label(text.clone())
        .debug_selector(|| "project-connection-status".into())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .gap(m.scaled(6.0))
        .pl(m.scaled(8.0))
        .border_l_1()
        .border_color(theme.border)
        .text_color(theme.fg_muted)
        .cursor_pointer()
        .hover(|style| style.text_color(theme.fg))
        .focus(|style| style.bg(theme.hover))
        .button_interaction(
            cx.listener(|model, _, window, cx| model.toggle_server_popover(window, cx)),
        )
        .child(
            canvas(
                move |bounds, _, _| anchor.set(Some(bounds)),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .size(m.scaled(5.0))
                .flex_none()
                .rounded_full()
                .bg(status_color(status, model)),
        )
        .child(
            div()
                .text_size(m.font_footnote())
                .font_weight(FontWeight::MEDIUM)
                .child(text),
        )
}

fn render(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let status = model.server_status();
    let server = model.status_server();
    let label = model.server_label(server);
    let version = model.server_version(server);
    let remote = model
        .remote_servers()
        .into_iter()
        .find(|remote| remote.entry.id == server);
    let error = remote.as_ref().map_or_else(
        || model.server_error(server).map(str::to_owned),
        super::remote_servers::install_error,
    );
    let note = remote.as_ref().and_then(super::remote_servers::update_note);
    let width = m
        .scaled(360.0)
        .min((window.viewport_size().width - px(16.0)).max(px(0.0)));
    let content = popover::body(m)
        .child(
            div()
                .flex()
                .justify_between()
                .gap(m.spacing6())
                .child(
                    div()
                        .debug_selector(|| "server-popover-name".into())
                        .child(accessibility::label("server-popover-name", label.clone())),
                )
                .child(
                    div()
                        .text_color(status_color(status, model))
                        .child(accessibility::label(
                            "server-popover-status",
                            translate(status.label()),
                        )),
                ),
        )
        .children(version.map(|version| {
            div()
                .text_color(theme.fg_muted)
                .child(accessibility::label(
                    "server-popover-version",
                    tr!("Muxy %@", version),
                ))
        }))
        .children(error.map(|error| {
            div()
                .debug_selector(|| "server-popover-error".into())
                .text_color(theme.danger)
                .child(accessibility::label("server-popover-error", error))
        }))
        .children(note.map(|note| {
            div()
                .text_color(theme.warning)
                .child(accessibility::label("server-popover-update", note))
        }))
        .child(
            div()
                .text_color(theme.fg_muted)
                .child(accessibility::label("server-popover-warning", if server.is_local() {
                    tr!("Restarting or stopping this server ends all terminal sessions on this computer, including sessions in other projects and clients.")
                } else {
                    tr!("Restarting or stopping this server ends all terminal sessions on %@, including sessions in other projects and clients.", &label)
                })),
        );
    let panel = popover::surface(theme, m)
        .id("server-popover")
        .role(Role::Dialog)
        .accessibility_id("server-popover")
        .aria_label(tr!("Server"))
        .debug_selector(|| "server-popover".into())
        .key_context("Menu")
        .track_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &super::menu::DismissMenu, _, cx| model.dismiss_overlay(cx)),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w(width)
        .max_h((window.viewport_size().height - m.status_bar_height() - px(16.0)).max(px(0.0)))
        .overflow_y_scroll()
        .child(
            popover::header(theme, m)
                .justify_between()
                .child(tr!("Server"))
                .child(controls::button(
                    Style { theme, metrics: &m },
                    "close-server-status",
                    controls::Button::secondary(&tr!("Close")),
                    cx.listener(|model, _, _, cx| model.dismiss_overlay(cx)),
                )),
        )
        .child(content);
    panel.child(actions(model, cx)).into_any_element()
}

fn actions(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let m = model.metrics;
    let theme = &model.theme;
    let status = model.server_status();
    let mut actions = popover::footer(theme, m);
    if matches!(
        status,
        ServerStatus::Disconnected | ServerStatus::Connecting
    ) {
        actions = actions.child(
            controls::button(
                Style { theme, metrics: &m },
                "connect-server",
                controls::Button::secondary(&tr!("Connect"))
                    .enabled(model.server_connect_enabled()),
                cx.listener(|model, _, _, cx| {
                    if model.server_connect_enabled() {
                        model.connect_server(model.status_server(), cx);
                        cx.notify();
                    }
                }),
            )
            .debug_selector(|| "connect-server".into()),
        );
    } else {
        let updatable = model
            .remote_servers()
            .iter()
            .find(|remote| remote.entry.id == model.status_server())
            .is_some_and(super::remote_servers::can_update);
        if updatable {
            actions = actions.child(
                controls::button(
                    Style { theme, metrics: &m },
                    "update-project-server",
                    controls::Button::secondary(&tr!("Update Muxy…")),
                    cx.listener(|model, _, window, cx| {
                        model.confirm_update_server(
                            model.status_server(),
                            window.window_handle(),
                            cx,
                        );
                    }),
                )
                .debug_selector(|| "update-project-server".into()),
            );
        }
        let restartable = model.restartable(model.status_server());
        for (restart, id, label) in [
            (true, "restart-project-server", tr!("Restart server…")),
            (false, "stop-project-server", tr!("Stop server…")),
        ]
        .into_iter()
        .filter(|(restart, ..)| restartable || !restart)
        {
            actions = actions.child(
                controls::button(
                    Style { theme, metrics: &m },
                    id,
                    controls::Button::secondary(&label).enabled(model.server_control_enabled()),
                    cx.listener(move |model, _, window, cx| {
                        model.confirm_server_control(
                            model.status_server(),
                            restart,
                            window.window_handle(),
                            cx,
                        );
                    }),
                )
                .debug_selector(move || id.into()),
            );
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_item_names_a_remote_server_and_says_how_it_is() {
        assert_eq!(
            control_text(None, ServerStatus::Connected).as_ref(),
            "Server · Connected",
        );
        assert_eq!(
            control_text(Some("nas"), ServerStatus::Disconnected).as_ref(),
            "nas · Disconnected",
        );
    }
}
