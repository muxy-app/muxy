use muxy_app_core::ServerId;
use muxy_ui::bars::StatusItem;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    AnyElement, Color, Context, IntoElement, MouseButton, Role, SharedString, Window, px,
};
use muxy_ui::{
    Align, Direction, FontWeight, Justify, Paint, Space, Stack, TextStyle, accessibility, controls,
};

use super::overlays::{Mark, Overlay, OverlayView, Placement};
use crate::l10n::{tr, translate};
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

fn status_color(status: ServerStatus, model: &AppModel) -> Color {
    super::remote_servers::status_tone(
        status,
        model.server_error(model.status_server()).is_some(),
        model,
    )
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
    let status = model.server_status();
    let server = model.status_server();
    let remote = (!server.is_local()).then(|| model.server_label(server));
    let text = control_text(remote.as_deref(), status);
    StatusItem::new(&model.style(), "project-server-status", text.clone())
        .accessibility_id("project-connection-status")
        .test_selector("project-connection-status")
        .anchor(model.server_anchor())
        .mark(super::remote_servers::dot(
            status_color(status, model),
            model,
        ))
        .label(text)
        .gap(Space::S3)
        .open(matches!(model.overlay, Some(Overlay::Server)))
        .on_activate(cx.listener(|model, _, window, cx| model.toggle_server_popover(window, cx)))
}

fn render(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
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
    let note = remote
        .as_ref()
        .and_then(|remote| super::remote_servers::install_note(remote, model));
    let width = m
        .scaled(360.0)
        .min((window.viewport_size().width - px(16.0)).max(px(0.0)));
    let content = Popover::new(&model.style())
        .body()
        .child(
            Stack::new(&model.style())
                .justify(Justify::SpaceBetween)
                .gap(Space::S6)
                .child(
                    Stack::block(&model.style())
                        .test_selector(|| "server-popover-name".into())
                        .child(accessibility::label("server-popover-name", label.clone())),
                )
                .child(
                    Stack::block(&model.style())
                        .text_paint(status_color(status, model))
                        .child(accessibility::label(
                            "server-popover-status",
                            translate(status.label()),
                        )),
                ),
        )
        .children(version.map(|version| {
            Stack::block(&model.style())
                .text_paint(Paint::FgMuted)
                .child(accessibility::label(
                    "server-popover-version",
                    tr!("Muxy %@", version),
                ))
        }))
        .children(error.map(|error| {
            Stack::block(&model.style())
                .test_selector(|| "server-popover-error".into())
                .text_paint(Paint::Danger)
                .child(accessibility::label("server-popover-error", error))
        }))
        .children(note.map(|(note, color)| {
            Stack::block(&model.style())
                .text_paint(color)
                .child(accessibility::label("server-popover-update", note))
        }))
        .children(forwards(model, server, cx));
    let panel = Popover::new(&model.style())
        .surface()
        .id("server-popover")
        .clip(true)
        .role(Role::Dialog)
        .accessibility_id("server-popover")
        .label(tr!("Server"))
        .test_selector(|| "server-popover".into())
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .contain_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &super::menu::DismissMenu, _, cx| model.dismiss_overlay(cx)),
        )
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .width(width)
        .max_height((window.viewport_size().height - m.status_bar_height() - px(16.0)).max(px(0.0)))
        .child(
            Popover::new(&model.style())
                .title()
                .child(tr!("Server"))
                .child(super::overlays::close_button(
                    &model.style(),
                    "close-server-status",
                    cx,
                )),
        )
        .child(
            Popover::new(&model.style())
                .scroll_body("server-popover-body")
                .child(content),
        );
    panel.child(actions(model, cx)).into_any_element()
}

fn forwards(model: &AppModel, server: ServerId, cx: &mut Context<AppModel>) -> Option<AnyElement> {
    if server.is_local() {
        return None;
    }
    let style = &model.style();
    let unsupported = model.forwards_unsupported(server);
    let heading = Stack::new(style)
        .justify(Justify::SpaceBetween)
        .align(Align::Center)
        .gap(Space::S6)
        .child(
            Stack::block(style)
                .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                .child(accessibility::label(
                    "server-popover-forwards",
                    tr!("Forwarded Ports"),
                )),
        )
        .child(
            controls::Button::new(
                style,
                "settings-button-forward-port",
                &tr!("Forward a Port…"),
            )
            .size(controls::ControlSize::Small)
            .enabled(!unsupported)
            .on_activate(cx.listener(move |model, _, window, cx| {
                let position = model.editor_position(window);
                model.dismiss_overlay(cx);
                model.open_forward_editor(server, position, window, cx);
            }))
            .test_selector(|| "forward-port".into()),
        );
    let rows = model.server_forwards(server).into_iter().map(|forward| {
        let port = forward.port;
        let buttons = Stack::new(style)
            .gap(Space::S6)
            .child(
                controls::Button::new(
                    style,
                    format!("settings-button-open-forward-{port}"),
                    &tr!("Open"),
                )
                .size(controls::ControlSize::Small)
                .enabled(forward.local_port.is_some())
                .on_activate(cx.listener(move |model, _, _, cx| {
                    model.dismiss_overlay(cx);
                    model.open_server_forward(server, port, cx);
                })),
            )
            .child(
                controls::Button::new(
                    style,
                    format!("settings-button-remove-forward-{port}"),
                    &tr!("Remove"),
                )
                .size(controls::ControlSize::Small)
                .on_activate(cx.listener(move |model, _, _, cx| {
                    model.remove_server_forward(server, port, cx);
                })),
            );
        Stack::new(style)
            .direction(Direction::Column)
            .gap(Space::scaled(2.0))
            .child(
                Stack::new(style)
                    .justify(Justify::SpaceBetween)
                    .align(Align::Center)
                    .gap(Space::S6)
                    .child(Stack::block(style).child(accessibility::label(
                        ("server-popover-forward", u32::from(port)),
                        super::server_menu::forward_label(&forward),
                    )))
                    .child(buttons),
            )
            .children(forward.error.map(|detail| {
                Stack::block(style)
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::Danger)
                    .child(detail)
            }))
    });
    Some(
        Stack::new(style)
            .direction(Direction::Column)
            .gap(Space::S6)
            .child(heading)
            .children(unsupported.then(|| {
                Stack::block(style).text_paint(Paint::Danger).child(tr!(
                    "Muxy on this server is too old to forward ports. Update it there."
                ))
            }))
            .children(rows)
            .into_any_element(),
    )
}

fn actions(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let style = &model.style();
    let status = model.server_status();
    let mut actions = Popover::new(style).footer();
    if matches!(
        status,
        ServerStatus::Disconnected | ServerStatus::Connecting
    ) {
        actions = actions.child(
            controls::Button::new(style, "settings-button-connect-server", &tr!("Connect"))
                .size(controls::ControlSize::Small)
                .enabled(model.server_connect_enabled())
                .on_activate(cx.listener(|model, _, _, cx| {
                    if model.server_connect_enabled() {
                        model.connect_server(model.status_server(), cx);
                        cx.notify();
                    }
                }))
                .test_selector(|| "connect-server".into()),
        );
    } else {
        let updatable = model
            .remote_servers()
            .iter()
            .find(|remote| remote.entry.id == model.status_server())
            .is_some_and(super::remote_servers::can_update);
        if updatable {
            actions = actions.child(
                controls::Button::new(
                    style,
                    "settings-button-update-project-server",
                    &tr!("Update Muxy…"),
                )
                .size(controls::ControlSize::Small)
                .on_activate(cx.listener(|model, _, window, cx| {
                    model.confirm_update_server(model.status_server(), window.window_handle(), cx);
                }))
                .test_selector(|| "update-project-server".into()),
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
                controls::Button::new(style, format!("settings-button-{id}"), &label)
                    .size(controls::ControlSize::Small)
                    .kind(if restart {
                        controls::ButtonKind::Secondary
                    } else {
                        controls::ButtonKind::Danger
                    })
                    .enabled(model.server_control_enabled())
                    .on_activate(cx.listener(move |model, _, window, cx| {
                        model.confirm_server_control(
                            model.status_server(),
                            restart,
                            window.window_handle(),
                            cx,
                        );
                    }))
                    .test_selector(move || id.into()),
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
