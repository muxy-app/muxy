use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    AnyElement, Color, Context, FontWeight, IntoElement, MouseButton, Role, SharedString, Window,
    px,
};
use muxy_ui::{
    Align, BorderWidth, Cursor, Justify, Length, Measure, Paint, Sides, Space, Stack, TextStyle,
    accessibility, controls,
};

use super::overlays::{Mark, OverlayView, Placement};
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
    let anchor = model.server_anchor();
    let server = model.status_server();
    let remote = (!server.is_local()).then(|| model.server_label(server));
    let text = control_text(remote.as_deref(), status);
    Stack::new(&model.style())
        .align(Align::Center)
        .id("project-server-status")
        .role(Role::Button)
        .accessibility_id("project-connection-status")
        .label(text.clone())
        .test_selector(|| "project-connection-status".into())
        .relative()
        .fixed()
        .height(Length::FULL)
        .gap(Space::S3)
        .padding_on(Sides::LEFT, Space::S4)
        .border_width(Sides::LEFT, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .text_paint(Paint::FgMuted)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.text_paint(Paint::Fg))
        .focused(|style| style.background(Paint::Hover))
        .on_activate(cx.listener(|model, _, window, cx| model.toggle_server_popover(window, cx)))
        .child(
            Measure::new(&model.style(), move |bounds| {
                anchor.set(Some(bounds));
            })
            .into_element()
            .inset(Sides::ALL, Length::auto())
            .fill(),
        )
        .child(super::remote_servers::dot(
            status_color(status, model),
            model,
        ))
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                .child(text),
        )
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
    let content = Popover::new(&model.style()).body()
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
        .child(
            Stack::block(&model.style())
                .text_paint(Paint::FgMuted)
                .child(accessibility::label("server-popover-warning", if server.is_local() {
                    tr!("Restarting or stopping this server ends all terminal sessions on this computer, including sessions in other projects and clients.")
                } else {
                    tr!("Restarting or stopping this server ends all terminal sessions on %@, including sessions in other projects and clients.", &label)
                })),
        );
    let panel = Popover::new(&model.style())
        .scroll("server-popover")
        .role(Role::Dialog)
        .accessibility_id("server-popover")
        .label(tr!("Server"))
        .test_selector(|| "server-popover".into())
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .track_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &super::menu::DismissMenu, _, cx| model.dismiss_overlay(cx)),
        )
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .width(width)
        .max_height((window.viewport_size().height - m.status_bar_height() - px(16.0)).max(px(0.0)))
        .child(
            Popover::new(&model.style())
                .header()
                .justify(Justify::SpaceBetween)
                .child(tr!("Server"))
                .child(
                    controls::Button::new(
                        &model.style(),
                        "settings-button-close-server-status",
                        &tr!("Close"),
                    )
                    .size(controls::ControlSize::Small)
                    .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx))),
                ),
        )
        .child(content);
    panel.child(actions(model, cx)).into_any_element()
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
