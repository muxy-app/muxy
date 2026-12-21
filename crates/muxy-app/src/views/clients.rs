use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use muxy_app_core::qr::{QUIET_ZONE, QrCode};
use muxy_protocol::{
    DeviceKind, ListenerStatus, PairedDevice, PairingOffer, PushStatus, RemoteAccessState,
};
use muxy_ui::form::Form;
use muxy_ui::runtime::{AnyElement, Context, FluentBuilder, IntoElement, Role, SharedString};
use muxy_ui::{
    Align, BorderWidth, Direction, Justify, Length, LiveRegion, Paint, Sides, Space, Stack,
    TextStyle, accessibility, controls,
};

use super::servers_page::{card, style};
use crate::l10n::tr;
use crate::model::AppModel;

pub(crate) const CODE_SIZE: f32 = 196.0;

#[derive(Clone)]
pub(crate) struct Pairing {
    link: String,
    code: Option<Arc<QrCode>>,
}

impl Pairing {
    pub(crate) fn qr(&self) -> Option<Arc<QrCode>> {
        self.code.clone()
    }

    pub(crate) fn new(offer: &PairingOffer) -> Self {
        let link = offer.invite.to_link();
        Self {
            code: QrCode::encode(&link).map(Arc::new),
            link,
        }
    }

    pub(crate) fn link(&self) -> &str {
        &self.link
    }
}

pub(crate) fn render(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let access = model.client_access();
    let body = if !model.client_access_available() {
        note(
            &tr!("Connect to the local server to manage its clients."),
            false,
            model,
        )
    } else if let Some(state) = &access.state {
        card(model)
            .child(access_row(state.settings.enabled, model, cx))
            .when(state.settings.enabled, |card| {
                card.child(row(
                    "clients-port",
                    tr!("Port"),
                    Some(tr!("From 1024 to 65535. Press Return to save.")),
                    model
                        .servers_page
                        .port_input()
                        .map_or_else(muxy_ui::empty, |input| {
                            controls::TextField::new(&model.style(), "clients-port", input)
                                .width(model.servers_page.metrics.scaled(96.0))
                                .into_any_element()
                        }),
                    false,
                    model,
                ))
            })
            .when(state.settings.enabled, |card| {
                card.child(row(
                    "clients-status",
                    tr!("Status"),
                    None,
                    status(state, model),
                    false,
                    model,
                ))
            })
            .when(
                state.settings.enabled && model.push_notifications_available(),
                |card| card.child(push_row(state, model, cx)),
            )
            .when(state.settings.enabled, |card| {
                card.child(stacked(
                    "clients-pair",
                    tr!("Pair a client"),
                    tr!(
                        "Show a one-time code to scan with the Muxy phone app, or a link to paste on another computer."
                    ),
                    pairing(state, model, cx),
                    model,
                ))
            })
            .when(
                state.settings.enabled || !state.devices.is_empty(),
                |card| {
                    card.child(stacked(
                        "clients-paired",
                        tr!("Clients"),
                        tr!(
                            "Phones and other computers paired with this server. Revoking one disconnects it immediately."
                        ),
                        clients(state, model, cx),
                        model,
                    ))
                },
            )
            .into_any_element()
    } else {
        note(&tr!("Loading clients…"), false, model)
    };
    Stack::new(&style(model))
        .direction(Direction::Column)
        .id("clients-tab")
        .test_selector(|| "clients-tab".into())
        .width(Length::FULL)
        .min_width(Length::ZERO)
        .gap(Space::S4)
        .padding_on(Sides::TOP, Space::S4)
        .padding_on(Sides::BOTTOM, Space::S7)
        .text_paint(Paint::Fg)
        .text_style(TextStyle::BODY)
        .children(
            access
                .error
                .as_deref()
                .map(|error| note(error, true, model)),
        )
        .child(body)
        .into_any_element()
}

fn access_row(enabled: bool, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    row(
        "clients-access",
        tr!("Allow clients"),
        Some(tr!(
            "Let paired phones and other Muxy apps reach the local server over the local network or a VPN. A paired phone gets full terminal access; a paired computer can also run commands and change or stop this server."
        )),
        controls::Switch::new(
            &model.style(),
            "settings-toggle-clients-access",
            &tr!("Allow clients"),
            enabled,
        )
        .on_activate(cx.listener(move |model, _, _, cx| model.set_client_access(!enabled, cx)))
        .into_any_element(),
        true,
        model,
    )
}

fn push_row(state: &RemoteAccessState, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let on = state.push_notifications;
    row(
        "clients-push",
        tr!("Push notifications"),
        Some(push_description(state, now())),
        controls::Switch::new(
            &model.style(),
            "settings-toggle-clients-push",
            &tr!("Push notifications"),
            on,
        )
        .on_activate(cx.listener(move |model, _, window, cx| {
            model.set_push_notifications(!on, window.window_handle(), cx);
        }))
        .into_any_element(),
        false,
        model,
    )
}

pub(crate) fn push_description(state: &RemoteAccessState, now: u64) -> SharedString {
    if state.push_notifications {
        return tr!(
            "Paired phones that turn on notifications in the Muxy app hear when an agent needs attention or finishes. They go through the muxy.app relay, which sees only encrypted content."
        );
    }
    match state.push_kept_until {
        Some(until) => tr!(
            "Off. Nothing is sent to muxy.app. Paused phones resume when you turn this on, for %lld more days.",
            until.saturating_sub(now).div_ceil(86_400)
        ),
        None => tr!(
            "Off. Nothing is sent to muxy.app. Turn this on so paired phones can hear when an agent needs attention or finishes, through the Muxy relay, which sees only encrypted content."
        ),
    }
}

fn note(text: &str, error: bool, model: &AppModel) -> AnyElement {
    let note = Form::new(&style(model)).note(text, error);
    if error {
        note.id("clients-error")
            .label(text.to_owned())
            .live_region(LiveRegion::Assertive)
            .into_any_element()
    } else {
        note.id("clients-note")
            .role(Role::Label)
            .value_only(text.to_owned())
            .into_any_element()
    }
}

fn row(
    id: &'static str,
    label: SharedString,
    description: Option<SharedString>,
    control: AnyElement,
    first: bool,
    model: &AppModel,
) -> AnyElement {
    Stack::new(&style(model))
        .align(Align::Center)
        .test_selector(move || format!("{id}-row"))
        .min_width(Length::ZERO)
        .justify(Justify::SpaceBetween)
        .gap(Space::S6)
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .padding_on(Sides::VERTICAL, Space::S5)
        .when(!first, |row| {
            row.border_width(Sides::TOP, BorderWidth::Hairline)
                .border_paint(Paint::Border)
        })
        .child(
            Stack::new(&style(model))
                .direction(Direction::Column)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S1)
                .child(label)
                .children(description.map(|description| {
                    Stack::block(&style(model))
                        .text_style(TextStyle::FOOTNOTE)
                        .text_paint(Paint::FgMuted)
                        .child(description)
                })),
        )
        .child(Stack::block(&style(model)).fixed().child(control))
        .into_any_element()
}

fn stacked(
    id: &'static str,
    label: SharedString,
    description: SharedString,
    content: AnyElement,
    model: &AppModel,
) -> AnyElement {
    Stack::new(&style(model))
        .direction(Direction::Column)
        .test_selector(move || format!("{id}-row"))
        .min_width(Length::ZERO)
        .gap(Space::S4)
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .padding_on(Sides::VERTICAL, Space::S5)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .child(
            Stack::new(&style(model))
                .direction(Direction::Column)
                .gap(Space::S1)
                .child(label)
                .child(
                    Stack::block(&style(model))
                        .text_style(TextStyle::FOOTNOTE)
                        .text_paint(Paint::FgMuted)
                        .child(description),
                ),
        )
        .child(
            Stack::block(&style(model))
                .min_width(Length::ZERO)
                .child(content),
        )
        .into_any_element()
}

fn status(state: &RemoteAccessState, model: &AppModel) -> AnyElement {
    let (text, failed) = match (&state.status, state.settings.enabled) {
        (ListenerStatus::Listening, _) => {
            (tr!("Listening on port %lld", state.settings.port), false)
        }
        (ListenerStatus::Failed(message), _) => (tr!("Not listening: %@", message), true),
        (ListenerStatus::Disabled, true) => (tr!("Starting"), false),
        (ListenerStatus::Disabled, false) => (tr!("Off"), false),
        (ListenerStatus::Unrecognized(_), _) => (tr!("Update Muxy to see this status"), false),
    };
    Stack::block(&style(model))
        .id("clients-status")
        .accessibility_id("clients-status")
        .test_selector(|| "clients-status".into())
        .text_paint(if failed {
            model.theme.danger
        } else {
            model.theme.fg_muted
        })
        .label(text.clone())
        .live_region(if failed {
            LiveRegion::Assertive
        } else {
            LiveRegion::Polite
        })
        .child(text)
        .into_any_element()
}

fn pairing(state: &RemoteAccessState, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let access = model.client_access();
    let Some(pairing) = &access.pairing else {
        return Stack::new(&style(model))
            .child(
                controls::Button::new(
                    &model.style(),
                    "settings-button-clients-show-code",
                    &tr!("Show Pairing Code"),
                )
                .enabled(state.status == ListenerStatus::Listening && !access.busy)
                .on_activate(cx.listener(|model, _, _, cx| model.show_pairing_code(cx))),
            )
            .into_any_element();
    };
    Stack::new(&style(model))
        .direction(Direction::Column)
        .min_width(Length::ZERO)
        .gap(Space::S5)
        .child(code(pairing.code.clone(), &style(model)))
        .child(
            Stack::block(&style(model))
                .min_width(Length::ZERO)
                .text_paint(Paint::FgMuted)
                .child(accessibility::label("clients-code-hint", tr!(
                    "Scan it with the Muxy phone app, or on another computer choose Pair with Link… in Settings → Remote Servers and paste the link. The code works once and expires in 5 minutes."
                ))),
        )
        .child(
            Stack::new(&style(model))
                .gap(Space::S4)
                .child(
                    controls::Button::new(
                        &model.style(),
                        "settings-button-clients-copy-link",
                        &tr!("Copy Link"),
                    )
                    .on_activate(cx.listener(|model, _, _, cx| model.copy_pairing_link(cx))),
                )
                .child(
                    controls::Button::new(
                        &model.style(),
                        "settings-button-clients-cancel-code",
                        &tr!("Cancel"),
                    )
                    .on_activate(cx.listener(|model, _, _, cx| model.cancel_pairing(cx))),
                ),
        )
        .into_any_element()
}

pub(crate) fn code(code: Option<Arc<QrCode>>, style: &muxy_ui::Style) -> AnyElement {
    let Some(code) = code else {
        return Stack::block(style)
            .child(accessibility::label(
                "clients-code-too-long",
                tr!("The pairing code is too long to show."),
            ))
            .into_any_element();
    };
    let painted = qr(style, code).size(Length::scaled(CODE_SIZE));
    Stack::block(style)
        .id("clients-code")
        .role(Role::Image)
        .accessibility_id("clients-code")
        .label(tr!("Pairing code"))
        .test_selector(|| "clients-code".into())
        .child(painted)
        .into_any_element()
}

pub(crate) fn qr(style: &muxy_ui::Style, code: Arc<QrCode>) -> muxy_ui::Drawing {
    muxy_ui::Drawing::matrix(style, code.size(), QUIET_ZONE, move |x, y| code.dark(x, y))
}

fn clients(state: &RemoteAccessState, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    if state.devices.is_empty() {
        return Stack::block(&style(model))
            .text_paint(Paint::FgMuted)
            .child(accessibility::label(
                "clients-none",
                tr!("No clients paired yet."),
            ))
            .into_any_element();
    }
    let now = now();
    let busy = model.client_access().busy;
    Stack::new(&style(model))
        .direction(Direction::Column)
        .min_width(Length::ZERO)
        .gap(Space::S4)
        .children(state.devices.iter().map(|device| {
            let id = device.id;
            Stack::new(&style(model))
                .align(Align::Center)
                .min_width(Length::ZERO)
                .justify(Justify::SpaceBetween)
                .gap(Space::S6)
                .test_selector(move || format!("clients-paired-{id}"))
                .child(
                    Stack::new(&style(model))
                        .direction(Direction::Column)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(
                            Stack::block(&style(model))
                                .truncate()
                                .child(accessibility::label(
                                    SharedString::from(format!("clients-paired-name-{id}")),
                                    device.name.clone(),
                                )),
                        )
                        .child(
                            Stack::block(&style(model))
                                .truncate()
                                .text_paint(Paint::FgMuted)
                                .child(accessibility::label(
                                    SharedString::from(format!("clients-paired-state-{id}")),
                                    notifications(device).map_or_else(
                                        || {
                                            format!(
                                                "{} · {}",
                                                kind(device.kind),
                                                presence(device, now)
                                            )
                                        },
                                        |notifications| {
                                            format!(
                                                "{} · {} · {notifications}",
                                                kind(device.kind),
                                                presence(device, now)
                                            )
                                        },
                                    ),
                                )),
                        ),
                )
                .child(
                    Stack::new(&style(model))
                        .fixed()
                        .gap(Space::S4)
                        .when(
                            device.push.is_some() && model.push_notifications_available(),
                            |buttons| {
                                buttons.child(
                                    controls::Button::new(
                                        &model.style(),
                                        format!("settings-button-clients-reset-push-{id}"),
                                        &tr!("Reset Notifications"),
                                    )
                                    .named(&tr!("Reset notifications for %@", device.name.as_str()))
                                    .enabled(!busy)
                                    .on_activate(cx.listener(move |model, _, window, cx| {
                                        model.confirm_reset_push(id, window.window_handle(), cx);
                                    })),
                                )
                            },
                        )
                        .child(
                            controls::Button::new(
                                &model.style(),
                                format!("settings-button-clients-revoke-{id}"),
                                &tr!("Revoke"),
                            )
                            .named(&tr!("Revoke %@", device.name.as_str()))
                            .enabled(!busy)
                            .on_activate(cx.listener(
                                move |model, _, window, cx| {
                                    model.confirm_revoke(id, window.window_handle(), cx);
                                },
                            )),
                        ),
                )
        }))
        .into_any_element()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn kind(kind: DeviceKind) -> SharedString {
    match kind {
        DeviceKind::Computer => tr!("Desktop"),
        DeviceKind::Phone | DeviceKind::Unrecognized(_) => tr!("Phone"),
    }
}

fn notifications(device: &PairedDevice) -> Option<SharedString> {
    Some(match device.push? {
        PushStatus::Active => tr!("Notifications on"),
        PushStatus::Pending => tr!("Notifications pending"),
        PushStatus::Refused => tr!("Notifications refused"),
        PushStatus::Disabled => tr!("Notifications paused"),
        PushStatus::Unrecognized(_) => return None,
    })
}

fn presence(device: &PairedDevice, now: u64) -> SharedString {
    if device.connected {
        return tr!("Connected");
    }
    let Some(seen) = device.last_seen else {
        return tr!("Never connected");
    };
    match now.saturating_sub(seen) {
        0..60 => tr!("Last seen just now"),
        seconds @ 60..3_600 => tr!("Last seen %lld min ago", seconds / 60),
        seconds @ 3_600..86_400 => tr!("Last seen %lld h ago", seconds / 3_600),
        seconds => tr!("Last seen %lld d ago", seconds / 86_400),
    }
}
