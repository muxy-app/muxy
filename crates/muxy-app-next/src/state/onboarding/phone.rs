use super::{
    Action, Desktop, Effect, Effects, El, Kit, LOCAL, Metrics, Mobile, S, Secondary, Tx, Win,
    button, col, row, steps, text, theme, tr,
};
use crate::state::{Quitting, TimerKey};
use muxy_app_core::qr::{QUIET_ZONE, QrCode};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{DeviceId, ListenerStatus, PairingOffer};
use rune::Pixels;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use steps::{confirmation, note};

#[derive(Default)]
pub(in crate::state) struct Phone {
    stores: [std::cell::OnceCell<Option<(Pixels, f32)>>; 2],
    known: Option<Vec<DeviceId>>,
    pub(super) paired: Option<String>,
    wanted: bool,
    restore: bool,
    code: Option<Pixels>,
    error: Option<String>,
}

impl S {
    fn mobile(&self) -> bool {
        self.tour.as_ref().is_some_and(|t| t.step == Mobile)
            && self.windows[&Win::Main].overlay.is_some()
    }
    pub(in crate::state) fn read_phone(&mut self, out: &mut Effects) {
        if (self.mobile() || self.phone.restore || self.local_settings.shown)
            && self.servers[&LOCAL].ready()
        {
            self.preference("clients", String::new(), out);
        }
    }
    pub(super) fn pair(&mut self, out: &mut Effects) {
        if self.mobile() && self.local_settings.busy.is_none() && self.servers[&LOCAL].ready() {
            self.phone.wanted = true;
            self.phone.paired = None;
            self.phone.known = None;
            if self.local_settings.clients.is_none() {
                self.read_phone(out);
            } else {
                self.phone_updated(None, out);
            }
        }
    }
    pub(in crate::state) fn phone_updated(&mut self, error: Option<String>, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let shown = self.mobile();
        let p = &mut self.phone;
        p.error = error;
        if p.error.is_some() {
            p.wanted = false;
            return;
        }
        let Some(a) = &self.local_settings.clients else {
            return;
        };
        if a.pairing_expires_at.is_none() {
            p.code = None;
        }
        if let Some(known) = &p.known
            && let Some(d) = a.devices.iter().find(|d| !known.contains(&d.id))
        {
            p.restore = false;
            p.wanted = false;
            p.paired = Some(d.name.clone());
            p.known = None;
        }
        if self.local_settings.busy.is_some() {
            return;
        }
        if !shown && p.restore {
            if a.settings.enabled {
                self.preference("clients-access", "false".into(), out);
            } else {
                p.restore = false;
                p.known = None;
            }
        } else if shown && p.wanted {
            p.known
                .get_or_insert_with(|| a.devices.iter().map(|d| d.id).collect());
            if !a.settings.enabled {
                p.restore = true;
                self.preference("clients-access", "true".into(), out);
            } else if a.status == ListenerStatus::Listening {
                self.preference("clients-start", String::new(), out);
            } else if let ListenerStatus::Failed(e) = &a.status {
                p.wanted = false;
                p.error = Some(tr!("Not listening: %@", e).into());
            }
        }
    }
    pub(in crate::state) fn phone_code(&mut self, offer: &PairingOffer, out: &mut Effects) {
        if self.mobile() && std::mem::take(&mut self.phone.wanted) {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            self.phone.code = qr(&offer.invite.to_link()).map(|(code, _)| code);
            if self.phone.code.is_none() {
                self.phone.error = Some(tr!("The pairing code is too long to show.").into());
                self.preference("clients-cancel", String::new(), out);
            }
            out.push(Effect::Timer(
                TimerKey::Pairing,
                Some(Duration::from_secs(offer.expires_at.saturating_sub(now))),
            ));
        }
    }
    pub(in crate::state) fn cancel_phone(&mut self, out: &mut Effects) {
        let starting = self.local_settings.busy == Some("clients-start");
        let p = &mut self.phone;
        p.wanted = false;
        p.paired = None;
        if p.code.take().is_some() || starting {
            self.preference("clients-cancel", String::new(), out);
        } else if !self.mobile() && self.phone.restore && self.local_settings.busy.is_none() {
            self.phone_updated(None, out);
        }
        out.push(Effect::Timer(TimerKey::Pairing, None));
    }
    pub(in crate::state) fn phone_quit(&self, out: &mut Effects) -> bool {
        let server = &self.servers[&LOCAL];
        if server.ready()
            && !self.local_settings.copied
            && (self.local_settings.busy == Some("clients-show")
                || self.local_settings.link.is_some())
        {
            out.push(server.epoch(LOCAL).send(Work::CancelPairing));
        }
        if !server.ready() || !(self.mobile() || self.phone.restore) {
            return false;
        }
        let epoch = server.epoch(LOCAL);
        if self.phone.code.is_some() || self.local_settings.busy == Some("clients-start") {
            out.push(epoch.send(Work::CancelPairing));
        }
        if self.phone.restore
            && let Some(a) = &self.local_settings.clients
        {
            let mut settings = a.settings;
            settings.enabled = false;
            out.push(epoch.send(Work::WriteRemoteAccess(settings)));
        }
        self.local_settings
            .busy
            .is_some_and(|id| id.starts_with("clients"))
    }
    pub(in crate::state) fn expire_phone(&mut self, out: &mut Effects) {
        self.phone.code = None;
        self.phone.wanted = false;
        self.read_phone(out);
        out.push(Effect::RedrawShared);
    }
    fn store_links(&self, k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        let stores = [
            (
                tr!("App Store"),
                "https://apps.apple.com/app/muxy/id6762464046",
            ),
            (
                tr!("Google Play"),
                "https://play.google.com/store/apps/details?id=com.muxy.app",
            ),
        ];
        let mut links = row().gap(m.space_12());
        for ((label, url), cached) in stores.into_iter().zip(&self.phone.stores) {
            let mut link = col()
                .key(url)
                .role("link")
                .focusable(true)
                .label(label.clone())
                .items_center()
                .gap(m.space_6())
                .px(m.space_8())
                .py(m.space_8())
                .border(m.stroke(), k.c.border_base)
                .radius(k.radius.lg)
                .hover_fill(k.c.hover)
                .on_press(move |_: &mut Desktop, tx: &mut Tx| {
                    let _ = tx.open_url(url);
                });
            if let Some((code, count)) = cached.get_or_init(|| qr(url)) {
                let side = count * m.space_3();
                link.push_child(row().size(side, side).pixels(code));
            }
            links.push_child(link.child(note(k, label).font(m.caption())));
        }
        links
    }
    pub(super) fn phone_body(&self, k: &Kit, body: El, wide: bool) -> El {
        let m = k.ext::<Metrics>();
        let numbered = |n: &str, label: std::borrow::Cow<'static, str>| {
            row()
                .gap(m.space_8())
                .center_y()
                .child(
                    row()
                        .size(m.icon_lg(), m.icon_lg())
                        .center()
                        .radius(m.icon_lg())
                        .fill(k.ext::<theme::Colors>().accent_soft)
                        .child(text(n).font(m.caption()).color(k.c.text_accent)),
                )
                .child(
                    text(label)
                        .font(Metrics::semibold(k.ty.body))
                        .color(k.c.text_base),
                )
        };
        let p = &self.phone;
        let mut body = body
            .gap(m.space_16())
            .child(numbered("1", tr!("Get the app")))
            .child(self.store_links(k))
            .child(numbered("2", tr!("Pair your phone")));
        if p.code.is_some() {
            body.push_child(note(
                k,
                tr!("Scan the code with the Muxy app. It works once and expires in 5 minutes."),
            ));
            body.push_child(row().child(button(
                k,
                "cancel-pairing",
                tr!("Cancel"),
                Secondary,
                Action::Cancel,
                true,
            )));
            if !wide {
                body = body.children(p.code(*m));
            }
        } else {
            let connected = self.servers[&LOCAL].ready();
            let ready = connected && !p.wanted && self.local_settings.busy.is_none();
            let label = if p.paired.is_some() {
                tr!("Pair Another Phone")
            } else {
                tr!("Pair a Phone")
            };
            let pair = button(k, "pair", label, Secondary, Action::Pair, ready);
            let mut line = row().gap(m.space_12()).center_y().child(pair);
            if let Some(name) = &p.paired {
                line.push_child(confirmation(k, tr!("Paired with %@", name)));
            }
            let help = if connected {
                tr!(
                    "This turns on Allow clients. A paired phone gets full terminal access; revoke it anytime in Settings → Clients."
                )
            } else {
                tr!("Connect to this computer's server to manage its clients.")
            };
            body = body
                .child(line)
                .child(note(k, help).font(m.caption().lh(m.space_14())));
        }
        if let Some(e) = &p.error {
            body.push_child(note(k, e).role("alert").color(k.c.danger.fg));
        }
        body
    }
}

impl Phone {
    pub(in crate::state) fn disconnected(&mut self) {
        self.code = None;
        self.wanted = false;
    }
    pub(super) fn code(&self, m: Metrics) -> Option<El> {
        let side = m.qr_size();
        Some(
            row()
                .role("img")
                .label(tr!("Pairing code"))
                .size(side, side)
                .pixels(self.code.as_ref()?),
        )
    }
}
pub(in crate::state) fn qr(link: &str) -> Option<(Pixels, f32)> {
    let code = QrCode::encode(link)?;
    let modules = code.size() + 2 * QUIET_ZONE;
    let n = modules * 4;
    let mut bytes = vec![255; n * n * 4];
    for (i, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if code.dark(
            (i % n / 4).wrapping_sub(QUIET_ZONE),
            (i / n / 4).wrapping_sub(QUIET_ZONE),
        ) {
            pixel[..3].fill(0);
        }
    }
    let side = u32::try_from(n).ok()?;
    Some((
        Pixels::from_rgba(side, side, bytes),
        f32::from(u16::try_from(modules).ok()?),
    ))
}
