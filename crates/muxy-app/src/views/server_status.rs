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
    let error = model.server_error(server);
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
                .child(accessibility::label(
                    "server-popover-error",
                    error.to_owned(),
                ))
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
    let content = content.children(forwards(model, server, cx));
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

fn forwards(
    model: &AppModel,
    server: muxy_app_core::ServerId,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    if server.is_local() {
        return None;
    }
    let m = model.metrics;
    let theme = &model.theme;
    let forwards = model.server_forwards(server);
    let unsupported = model.forwards_unsupported(server);
    let heading = div()
        .flex()
        .justify_between()
        .items_center()
        .gap(m.spacing6())
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child(accessibility::label(
                    "server-popover-forwards",
                    tr!("Forwarded Ports"),
                )),
        )
        .child(
            controls::button(
                Style { theme, metrics: &m },
                "forward-port",
                controls::Button::secondary(&tr!("Forward a Port…")).enabled(!unsupported),
                cx.listener(move |model, _, window, cx| {
                    let position = model.editor_position(window);
                    model.dismiss_overlay(cx);
                    model.open_forward_editor(server, position, window, cx);
                }),
            )
            .debug_selector(|| "forward-port".into()),
        );
    let rows = forwards.into_iter().map(|forward| {
        let port = forward.port;
        let label = super::server_menu::forward_label(&forward);
        let detail = forward.error.clone();
        div()
            .flex()
            .flex_col()
            .gap(m.scaled(2.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap(m.spacing6())
                    .child(div().child(accessibility::label(
                        ("server-popover-forward", u32::from(port)),
                        label,
                    )))
                    .child(
                        div()
                            .flex()
                            .gap(m.spacing6())
                            .child(controls::button(
                                Style { theme, metrics: &m },
                                &format!("open-forward-{port}"),
                                controls::Button::secondary(&tr!("Open"))
                                    .enabled(forward.local_port.is_some()),
                                cx.listener(move |model, _, _, cx| {
                                    model.dismiss_overlay(cx);
                                    model.open_server_forward(server, port, cx);
                                }),
                            ))
                            .child(controls::button(
                                Style { theme, metrics: &m },
                                &format!("remove-forward-{port}"),
                                controls::Button::secondary(&tr!("Remove")),
                                cx.listener(move |model, _, _, cx| {
                                    model.remove_server_forward(server, port, cx);
                                }),
                            )),
                    ),
            )
            .children(detail.map(|detail| {
                div()
                    .text_size(m.font_footnote())
                    .text_color(theme.danger)
                    .child(detail)
            }))
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap(m.spacing6())
            .child(heading)
            .children(unsupported.then(|| {
                div().text_color(theme.danger).child(tr!(
                    "Muxy on this server is too old to forward ports. Update it there."
                ))
            }))
            .children(rows)
            .into_any_element(),
    )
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
