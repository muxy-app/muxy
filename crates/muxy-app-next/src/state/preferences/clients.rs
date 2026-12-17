use super::{
    Desktop, Effect, Effects, El, Key, Kit, Metrics, Msg, S, Tx, Win, col, dispatch,
    editors::{button, group, note},
    fields,
    local::LOCAL,
    row, text, tr,
};
use crate::state::{TimerKey, onboarding::phone::qr};
use muxy_protocol::{
    DeviceKind, Feature, ListenerStatus, PairedDevice, PairingOffer, PushStatus, RemoteAccessState,
};
use muxy_ui_next::{Dialog, Divider, State, card, toggle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

impl S {
    pub(super) fn client_action(&mut self, key: Key, out: &mut Effects) -> bool {
        let l = &mut self.local_settings;
        match key {
            "clients-show"
                if l.busy.is_some()
                    || !l
                        .clients
                        .as_ref()
                        .is_some_and(|a| a.status == ListenerStatus::Listening) => {}
            "clients-copy" => {
                l.copying = true;
                if !l.shown {
                    self.preference("clients", String::new(), out);
                }
                self.copy_link(out);
            }
            "clients-leave"
                if l.copying
                    || l.copied
                    || (l.link.is_none() && l.busy != Some("clients-show")) => {}
            "clients-leave" => self.preference("clients-cancel", String::new(), out),
            "clients-cancel" => {
                l.copying = false;
                l.link = None;
                return false;
            }
            _ => return false,
        }
        true
    }
    fn copy_link(&mut self, out: &mut Effects) {
        let l = &mut self.local_settings;
        if l.busy.is_some() || !std::mem::take(&mut l.copying) {
            return;
        }
        if let Some((link, _, _)) = &l.link {
            out.push(Effect::Copy(link.clone()));
            l.copied = true;
            self.problems.notice = Some((tr!("Pairing link copied").into(), None));
        } else if l
            .clients
            .as_ref()
            .is_some_and(|a| a.status == ListenerStatus::Listening)
        {
            l.copying = true;
            self.preference("clients-show", String::new(), out);
        } else {
            self.fail(
                tr!("Turn on Allow clients in Settings → Clients to copy a pairing link."),
                out,
            );
        }
    }
    pub(super) fn link_result(
        &mut self,
        offer: Option<PairingOffer>,
        failed: bool,
        out: &mut Effects,
    ) {
        let l = &mut self.local_settings;
        if failed {
            l.copying = false;
            return;
        }
        if let Some(o) = offer {
            if l.busy == Some("clients-cancel") || !(l.shown || l.copying) {
                return;
            }
            let link = o.invite.to_link();
            l.link = Some((link.clone(), o.expires_at, qr(&link)));
            out.push(Effect::Timer(
                TimerKey::ClientLink,
                Some(Duration::from_secs(o.expires_at.saturating_sub(now()))),
            ));
        } else if l
            .link
            .as_ref()
            .is_some_and(|p| Some(p.1) != l.clients.as_ref().and_then(|a| a.pairing_expires_at))
        {
            l.link = None;
        }
        self.copy_link(out);
    }
    pub(in crate::state) fn expire_link(&mut self, out: &mut Effects) {
        if self.local_settings.link.take().is_some() && self.local_settings.shown {
            self.read_phone(out);
        }
    }
    pub(super) fn clients(&self, layout: &Kit, k: &Kit) -> El {
        let local = &self.local_settings;
        let server = &self.servers[&LOCAL];
        let Some(a) = &local.clients else {
            return note(
                k,
                if server.ready() {
                    tr!("Loading clients…")
                } else {
                    tr!("Connect to the local server to manage its clients.")
                },
            );
        };
        let m = layout.ext::<Metrics>();
        let push = server.features.contains(&Feature::PUSH_NOTIFICATIONS);
        let ready = local.busy.is_none() && !server.stopping;
        let font = m.popover_text(m.help());
        let title = m.form_text(m.headline());
        let muted = |label: &str| text(label).font(font).color(layout.c.text_muted).wrap();
        let info = |name: &str, desc: &str| {
            let title = text(name).font(title).color(layout.c.text_base).wrap();
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(m.space_2())
                .children([title, muted(desc)])
        };
        let line = |name: &str, desc: &str, control: El| {
            row()
                .gap(m.space_12())
                .center_y()
                .children([info(name, desc), control])
        };
        let on = a.settings.enabled;
        let label = tr!("Allow clients");
        let help = tr!(
            "Let paired phones and other Muxy apps reach the local server over the local network or a VPN. A paired phone gets full terminal access; a paired computer can also run commands and change or stop this server."
        );
        let access = switch(k, ready, "clients-access", &label, on);
        let mut body = col().gap(m.space_10()).child(line(&label, &help, access));
        let mut add = |el: El| {
            body.push_child(Divider::horizontal().build(k));
            body.push_child(el);
        };
        if on {
            let label = tr!("Port");
            let input = fields::edit(self, k, "clients-port", &label, a.settings.port.to_string())
                .w(m.port_width());
            add(line(
                &label,
                &tr!("From 1024 to 65535. Press Return to save."),
                input,
            ));
            let status = match &a.status {
                ListenerStatus::Listening => tr!("Listening on port %lld", a.settings.port),
                ListenerStatus::Failed(e) => tr!("Not listening: %@", e),
                ListenerStatus::Disabled => tr!("Starting"),
                ListenerStatus::Unrecognized(_) => tr!("Update Muxy to see this status"),
            };
            let title = text(tr!("Status"))
                .grow(1.)
                .font(k.ty.body)
                .color(k.c.text_base);
            add(group(k).children([title, muted(&status)]));
            if push {
                let label = tr!("Push notifications");
                add(line(
                    &label,
                    &push_description(a, now()),
                    switch(k, ready, "clients-push", &label, a.push_notifications),
                ));
            }
            let help = tr!(
                "Show a one-time code to scan with the Muxy phone app, or a link to paste on another computer."
            );
            let code = self.pair_code(k, ready && a.status == ListenerStatus::Listening);
            add(info(&tr!("Pair a client"), &help).child(code));
        }
        if on || !a.devices.is_empty() {
            let mut list = info(
                &tr!("Clients"),
                &tr!(
                    "Phones and other computers paired with this server. Revoking one disconnects it immediately."
                ),
            );
            if a.devices.is_empty() {
                list.push_child(muted(&tr!("No clients paired yet.")));
            }
            for d in &a.devices {
                let detail = description(d);
                let actions = device_actions(k, d, push, ready);
                list.push_child(line(&d.name, &detail, actions));
            }
            add(list);
        }
        self.client_card(k, &label, body, on)
    }
    fn client_card(&self, k: &Kit, label: &str, body: El, on: bool) -> El {
        let m = k.ext::<Metrics>();
        let error = self
            .preferences
            .errors
            .get("clients-port")
            .filter(|_| on && !self.preferences.dirty.contains("clients-port"))
            .map(|e| {
                text(e.as_str())
                    .wrap()
                    .font(m.popover_text(k.ty.body))
                    .key("clients-port-error")
                    .role("alert")
                    .color(k.c.danger.fg)
            });
        col()
            .pt(m.space_8())
            .gap(m.space_8())
            .children(error)
            .child(card(k, label, body).key("clients-access-card"))
    }
    fn pair_code(&self, k: &Kit, ready: bool) -> El {
        let m = k.ext::<Metrics>();
        let action = |key: Key, label, enabled| {
            button(k, key, label, enabled).on_press(move |d: &mut Desktop, tx: &mut Tx| {
                fields::save(d, key, String::new(), tx);
            })
        };
        let Some((_, _, pixels)) = &self.local_settings.link else {
            return group(k).child(action("clients-show", tr!("Show Pairing Code"), ready));
        };
        let side = m.qr_size();
        let code = pixels.as_ref().map_or_else(
            || text(tr!("The pairing code is too long to show.")).color(k.c.danger.fg),
            |(pixels, n)| {
                let width = n * (side / n).floor();
                let image = row().size(width, width).pixels(pixels);
                row()
                    .role("img")
                    .label(tr!("Pairing code"))
                    .size(side, side)
                    .center()
                    .fill(muxy_ui_next::theme::art::WHITE)
                    .child(image)
            },
        );
        let hint = tr!(
            "Scan it with the Muxy phone app, or on another computer choose Pair with Link… in Settings → Remote Servers and paste the link. The code works once and expires in 5 minutes."
        );
        let buttons = group(k).children([
            action("clients-copy", tr!("Copy Link"), true),
            action("clients-cancel", tr!("Cancel"), true),
        ]);
        col()
            .key("clients-code")
            .on_mount(|_: &mut Desktop, tx| tx.scroll_into_view("clients-code"))
            .gap(m.space_10())
            .children([
                code,
                text(hint)
                    .wrap()
                    .font(m.popover_text(k.ty.body))
                    .color(k.c.text_muted),
                buttons,
            ])
    }
}
fn device_actions(k: &Kit, d: &PairedDevice, push: bool, ready: bool) -> El {
    let action = |key: Key, label, name: String| {
        let id = d.id;
        button(k, format!("{key}-{id}"), label, ready)
            .label(name)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                confirm(d, key, id.to_string(), tx);
            })
    };
    let mut actions = group(k);
    if push && d.push.is_some() {
        actions.push_child(action(
            "clients-reset",
            tr!("Reset Notifications"),
            tr!("Reset notifications for %@", &d.name).into(),
        ));
    }
    actions.push_child(action(
        "clients-revoke",
        tr!("Revoke"),
        tr!("Revoke %@", &d.name).into(),
    ));
    actions
}
fn confirm(d: &mut Desktop, key: Key, value: String, tx: &mut Tx) {
    let s = &mut d.model;
    let Some(a) = &s.local_settings.clients else {
        return;
    };
    let device = || a.devices.iter().find(|p| p.id.to_string() == value);
    let dialog = match key {
        "clients-push" if value == "true" => Dialog::confirm(
            tr!("Turn On Push Notifications?"),
            tr!(
                "Paired phones that turn on notifications in the Muxy app hear when an agent needs attention or finishes. This computer encrypts each notification with a key only it and the phone have, then sends it through the Muxy relay at muxy.app to Apple or Google. The relay can't read it: it sees only that a notification was sent, and stores each phone's push token encrypted. Terminal output, prompts, and code are never sent."
            ),
            tr!("Turn On"),
            tr!("Cancel"),
        ),
        "clients-push" if !a.devices.iter().any(|d| d.push.is_some()) => {
            return fields::save(d, key, value, tx);
        }
        "clients-push" => Dialog::confirm(
            tr!("Pause Push Notifications?"),
            tr!(
                "Paired phones stop getting notifications, and muxy.app forgets them. This computer keeps their registrations for 90 days, so turning this back on resumes them without reconnecting."
            ),
            tr!("Pause"),
            tr!("Cancel"),
        ),
        _ => {
            let Some(p) = device() else {
                return;
            };
            if key == "clients-reset" {
                Dialog::confirm(
                    tr!("Reset Notifications for %@", &p.name),
                    tr!(
                        "This computer forgets the phone's notification key and stops notifying it. The phone stays paired, and gets a new key the next time it connects."
                    ),
                    tr!("Reset"),
                    tr!("Cancel"),
                )
            } else {
                Dialog::confirm(
                    tr!("Revoke %@?", &p.name),
                    tr!("The client disconnects now and must be paired again to reconnect."),
                    tr!("Revoke"),
                    tr!("Cancel"),
                )
            }
        }
    };
    let msg = Msg::ClientChange(s.servers[&LOCAL].epoch(LOCAL), key, value);
    s.confirm(Win::key(tx.window_key()), dialog, msg.dispatch());
    dispatch(d, Msg::PresentDialogs, tx);
}
fn push_description(state: &RemoteAccessState, now: u64) -> std::borrow::Cow<'static, str> {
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

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn description(d: &PairedDevice) -> String {
    let kind = if d.kind == DeviceKind::Computer {
        tr!("Desktop")
    } else {
        tr!("Phone")
    };
    let status = match d.push {
        Some(PushStatus::Active) => Some(tr!("Notifications on")),
        Some(PushStatus::Pending) => Some(tr!("Notifications pending")),
        Some(PushStatus::Refused) => Some(tr!("Notifications refused")),
        Some(PushStatus::Disabled) => Some(tr!("Notifications paused")),
        _ => None,
    };
    [Some(kind), Some(presence(d, now())), status]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}
fn presence(device: &PairedDevice, now: u64) -> std::borrow::Cow<'static, str> {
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

fn switch(k: &Kit, ready: bool, id: Key, label: &str, on: bool) -> El {
    let state = if ready { State::Rest } else { State::Disabled };
    toggle(k, label, on, state)
        .key(id)
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            if id == "clients-push" {
                confirm(d, id, (!on).to_string(), tx);
            } else {
                fields::save(d, id, (!on).to_string(), tx);
            }
        })
}
