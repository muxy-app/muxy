use super::{
    Category, Desktop, Effect, Effects, El, HashSet, Key, Kit, Metrics, Msg, S, Tx, Win, action,
    bindings,
    bindings::{Control, Kind},
    catalog, col, dispatch, editors,
    editors::{button, group, line, note},
    fields, text, tr, tr_key, translate,
};
use crate::state::{messages::ServerCmd, projects::Prompt};
use muxy_app_core::ServerId;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{RemoteAccessState, ServerSettingsDoc};
use muxy_ui_next::{Icon, card};
pub(super) const LOCAL: ServerId = ServerId::local();
type Link = (String, u64, Option<(rune::Pixels, f32)>);
const MIB: u64 = 1024 * 1024;

#[derive(Default)]
pub(in crate::state) struct Local {
    pub doc: Option<ServerSettingsDoc>,
    pub clients: Option<RemoteAccessState>,
    pub shown: bool,
    pub copying: bool,
    pub copied: bool,
    pub link: Option<Link>,
    pub busy: Option<Key>,
    pending: std::collections::VecDeque<(Key, String)>,
}

impl Local {
    pub(super) fn work(&self, id: Key, v: &str) -> Result<Work, String> {
        match id {
            "server" => return Ok(Work::ReadServerSettings),
            "clients-push" => return Ok(Work::SetPushNotifications(v == "true")),
            "clients-revoke" | "clients-reset" => {
                let device = v.parse().map_err(|_| tr!("Unknown server setting"))?;
                return Ok(if id == "clients-reset" {
                    Work::ResetPush(device)
                } else {
                    Work::RevokeDevice(device)
                });
            }
            "clients-start" | "clients-show" => return Ok(Work::StartPairing),
            "clients-cancel" => return Ok(Work::CancelPairing),
            "clients" => return Ok(Work::ReadRemoteAccess),

            "clients-access" | "clients-port" => {
                let mut a = self.clients.as_ref().ok_or("Loading clients…")?.settings;
                if id == "clients-port" {
                    a.port = v.parse().unwrap_or_default();
                } else {
                    a.enabled = v == "true";
                }
                a.validate()
                    .map_err(|_| tr!("From 1024 to 65535. Press Return to save."))?;
                return Ok(Work::WriteRemoteAccess(a));
            }
            _ => {}
        }
        let mut d = self.doc.clone().ok_or("Load server settings first")?;
        match id {
            "default-shell" => d.default_shell = (!v.is_empty()).then(|| v.into()),
            "history-budget" => {
                d.history_budget_bytes = v.parse::<u64>().unwrap_or(u64::MAX).saturating_mul(MIB);
            }
            "shell-integration" => d.shell_integration = v == "true",
            "resume-programs" if d.resume_programs.is_some() => {
                d.resume_programs = Some(v == "true");
            }
            "resume-allowlist" if d.resume_allowlist.is_some() => {
                let mut seen = HashSet::new();
                d.resume_allowlist = Some(
                    v.split([',', ' ', '\n'])
                        .map(str::trim)
                        .filter(|x| !x.is_empty() && seen.insert(*x))
                        .map(String::from)
                        .collect(),
                );
            }
            _ => return Err(tr!("Unknown server setting").into()),
        }
        d.validate().map_err(|_| {
            if id == "resume-allowlist" {
                tr!("List program names, such as claude or nvim, separated by commas")
            } else {
                tr!("Use an absolute shell path and a history budget between 0 and 65536 MiB")
            }
        })?;
        Ok(Work::WriteServerSettings(d))
    }
}
impl S {
    pub(in crate::state) fn preference(&mut self, id: Key, v: String, out: &mut Effects) {
        if id == "background-activity" {
            return out.push(Effect::OpenLoginItems);
        }
        if !id.starts_with("clients")
            && !catalog::setting(id).is_some_and(|s| s.category == Category::LocalServer)
        {
            return out.push(Effect::Preference(id, v));
        }
        let server = &self.servers[&LOCAL];
        if !server.ready() || server.stopping {
            return self.fail(
                tr!("Connect to the server before editing its settings"),
                out,
            );
        }
        if self.client_action(id, out) {
            return;
        }
        let l = &mut self.local_settings;
        if id == "clients-show" {
            l.copied = false;
        }
        l.pending.retain(|p| p.0 != id);
        l.pending.push_back((id, v));
        self.advance_local(out);
    }
    pub(in crate::state) fn advance_local(&mut self, out: &mut Effects) {
        let l = &mut self.local_settings;
        while l.busy.is_none()
            && let Some((id, v)) = l.pending.pop_front()
        {
            match l.work(id, &v) {
                Ok(work) => {
                    l.busy = Some(id);
                    out.push(self.servers[&LOCAL].epoch(LOCAL).send(work));
                }
                Err(e) => {
                    self.preferences.errors.insert(id, e);
                }
            }
        }
    }
    pub(in crate::state) fn local_result(&mut self, update: Update, out: &mut Effects) {
        let s = &mut self.local_settings;
        let mut code = None;
        let result = match update {
            Update::Pairing(r) => r.map(|v| code = Some(v)),
            Update::ServerSettings(r) => r.map(|v| s.doc = Some(v)),
            Update::RemoteAccess(r) => r.map(|v| s.clients = Some(v)),
            _ => return,
        };
        let Some(id) = s.busy.take() else { return };
        let error = result.as_ref().err().map(ToString::to_string);
        let f = &mut self.preferences;
        f.errors.remove(id);
        if let Err(e) = result {
            f.errors.insert(id, e.to_string());
            self.fail(e.to_string(), out);
        } else if !f.dirty.contains(id) {
            f.edits.remove(id);
        }
        if id.starts_with("clients")
            && !self.preferences.dirty.contains("clients-port")
            && error.is_none()
        {
            self.preferences.edits.remove("clients-port");
        }
        self.advance_local(out);
        if id.starts_with("clients") && id != "clients-start" {
            self.link_result(code.take(), error.is_some(), out);
        }
        if let Some(offer) = code {
            self.phone_code(&offer, out);
        } else if id.starts_with("clients") {
            self.phone_updated(error, out);
        }
    }
    pub(super) fn server_control(&self, id: Key) -> Option<Control> {
        let d = self.local_settings.doc.as_ref()?;
        let (kind, v) = match id {
            "default-shell" => (
                Kind::Text,
                d.default_shell
                    .as_ref()
                    .map(|p| p.as_ref().display().to_string())
                    .unwrap_or_default(),
            ),
            "history-budget" => (
                bindings::scale(0., 65536., 1., ""),
                (d.history_budget_bytes / MIB).to_string(),
            ),
            "shell-integration" => (Kind::Toggle, d.shell_integration.to_string()),
            "resume-programs" => (Kind::Toggle, d.resume_programs?.to_string()),
            "resume-allowlist" => (Kind::Text, d.resume_allowlist.as_ref()?.join(", ")),
            _ => return None,
        };
        Some(Control(kind, v, ""))
    }
    pub(crate) fn server_actions(&self, k: &Kit, popup: Option<ServerId>) -> El {
        use crate::state::{
            remotes::Action::Offer,
            window::ServerStatus::{Connected, Connecting, Disconnected},
        };
        let id = popup.unwrap_or(LOCAL);
        let status = self.server_status(id);
        let (active, update) = self.server_controls(id);
        let local = self.local_settings.busy.is_none();
        let (mut bar, available, key) = match popup {
            Some(_) => (muxy_ui_next::Popover::footer(k), active, "connect-server"),
            None => (group(k).key("server"), local, "server-connect"),
        };
        let enabled = available && matches!(status, Connected | Disconnected);
        let control = |key: &str, label: &str, cmd: ServerCmd| {
            let b = button(k, key, label, enabled);
            b.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                let win = Win::key(tx.window_key());
                d.model.windows.entry(win).or_default().server_popup = None;
                let msg = match cmd {
                    ServerCmd::Restart(_) | ServerCmd::Stop(_) => {
                        let restart = matches!(cmd, ServerCmd::Restart(_));
                        d.model.ask(win, Prompt::Server(id, restart));
                        Msg::PresentDialogs
                    }
                    _ => Msg::Server(cmd),
                };
                dispatch(d, msg, tx);
            })
        };
        if matches!(status, Disconnected | Connecting) {
            return bar.child(control(key, &tr!("Connect"), ServerCmd::Connect(id)));
        }
        let [restart, stop] = match popup {
            Some(_) => [tr!("Restart server…"), tr!("Stop server…")],
            None => [tr!("Restart Server…"), tr!("Stop Server…")],
        };
        if self.settings.server(id).is_none_or(|e| e.paired.is_none()) {
            if update {
                let b = button(k, "update-project-server", tr!("Update Muxy…"), enabled);
                bar.push_child(b.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    d.model.windows.entry(Win::Main).or_default().server_popup = None;
                    dispatch(d, Msg::Remote(Offer(id)), tx);
                }));
            }
            let key = popup.map_or(&*restart, |_| "restart-project-server");
            bar.push_child(control(key, &restart, ServerCmd::Restart(id)));
        }
        let key = popup.map_or(&*stop, |_| "stop-project-server");
        bar.child(control(key, &stop, ServerCmd::Stop(id)))
    }
}

pub(super) fn route(k: &Kit, key: &str, label: std::borrow::Cow<'static, str>) -> El {
    button(k, key, label.clone(), true).on_press(move |d: &mut Desktop, tx: &mut Tx| {
        dispatch(d, Msg::Route(label.to_string()), tx);
    })
}
impl S {
    pub(super) fn page_hits(&self, cat: Category, q: &str) -> impl Iterator<Item = (Key, Key)> {
        use muxy_core::capability::Feature;
        let items: &[(Key, Key)] = match cat {
            Category::About => &[
                ("about-name", tr_key!("App name")),
                ("about-version", tr_key!("Version")),
                ("about-channel", tr_key!("Channel")),
                ("about-update", tr_key!("Check for Updates…")),
            ],
            Category::Extensions => &[(
                "extensions",
                "Manage extensions marketplace installed unpacked",
            )],
            Category::Clients => &[(
                "clients",
                "Clients allow pairing paired mobile phones computers port qr code push notifications revoke",
            )],
            Category::RemoteServers => &[(
                "remotes",
                "Manage remote servers ssh pair link groups connect",
            )],
            _ => &[],
        };
        items.iter().copied().filter(move |(id, title)| {
            editors::matches(q, cat, title)
                && (*id != "about-update" || self.capabilities.has_backend(Feature::Updates))
        })
    }
    pub(super) fn page(&self, cat: Category, layout: &Kit, k: &Kit, q: &str) -> Option<El> {
        use muxy_core::release::Channel;
        if cat == Category::LocalServer && q.is_empty() {
            return self
                .server_version(LOCAL)
                .map(|v| note(k, tr!("Server %@", v)));
        }
        let mut hits = self.page_hits(cat, q).peekable();
        let &(key, _) = hits.peek()?;
        if cat == Category::About {
            let channel = Channel::current();
            let version = env!("CARGO_PKG_VERSION");
            let line = line(layout, self.preferences.compact);
            let name = if channel == Channel::Beta {
                tr!("Beta")
            } else {
                tr!("Stable")
            };
            return Some(col().children(hits.map(|(id, label)| {
                let value = match id {
                    "about-name" => channel.app_name(),
                    "about-version" => version,
                    "about-channel" => &name,
                    _ => {
                        let check = action(k, id, translate(label), |d, tx| {
                            dispatch(d, Msg::CheckUpdates(Win::key(tx.window_key())), tx);
                        });
                        return col().py(layout.ext::<Metrics>().space_16()).child(check);
                    }
                };
                let value = text(value.to_owned())
                    .key(id)
                    .font(layout.ty.body)
                    .color(layout.c.text_base);
                line(&translate(label), None, value)
            })));
        }
        let label = match cat {
            Category::Clients => tr!("Manage Clients"),
            Category::Extensions => tr!("Manage Extensions"),
            _ => tr!("Manage Remote Servers"),
        };
        if !q.is_empty() {
            return Some(button(k, key, label, true).on_press(
                move |d: &mut Desktop, tx: &mut Tx| d.model.preferences.select(cat, None, tx),
            ));
        }
        if cat == Category::Clients {
            let s = &self.servers[&LOCAL];
            return Some(
                col()
                    .key(format!("clients-{}-{}", s.ready(), s.generation))
                    .on_mount(|d: &mut Desktop, tx| {
                        if d.model.servers[&LOCAL].ready() {
                            d.model.local_settings.shown = true;
                            fields::save(d, "clients", String::new(), tx);
                        }
                    })
                    .on_unmount(|d: &mut Desktop, tx| {
                        if std::mem::take(&mut d.model.local_settings.shown) {
                            fields::save(d, "clients-leave", String::new(), tx);
                        }
                    })
                    .child(self.clients(layout, k)),
            );
        }
        Some(self.remotes(k))
    }
    fn remotes(&self, k: &Kit) -> El {
        use super::super::remotes::{Action::Edit, send};
        let m = k.ext::<Metrics>();
        let add = |id: &str| action(k, id, tr!("Add Server…"), send(Edit(None)));
        let search = self.filter(k, "server-filter", tr_key!("Search servers…"));
        let pair = action(
            k,
            "server-pair",
            tr!("Pair with Link…"),
            send(crate::state::remotes::Action::Pair(String::new())),
        );
        let buttons = group(k).children([pair, add("add-server")]);
        let header = group(k)
            .gap(m.space_8())
            .children([search.grow(1.).min_w(0.), buttons]);
        let mut list = col()
            .gap(m.space_12())
            .pt(m.space_8())
            .pb(m.space_16())
            .child(header);
        let none = self.settings.servers.is_empty();
        if self.listed(false).is_empty() {
            let heading = if none {
                tr!("No remote servers yet")
            } else {
                tr!("No matching servers")
            };
            let detail = if none {
                tr!(
                    "Pair with another Muxy server using its link, or add one you reach over SSH, to work with its projects here."
                )
            } else {
                tr!("Try a different name or clear your search.")
            };
            let font = m.form_text(k.ty.body);
            let body = col()
                .items_center()
                .padding(m.space_12())
                .gap(m.space_12())
                .child(Icon::Network.glyph(m.icon_xxl(), k.c.text_muted))
                .child(
                    text(heading.clone())
                        .font(Metrics::semibold(font))
                        .color(k.c.text_base),
                )
                .child(
                    text(detail)
                        .wrap()
                        .align(rune::Align::Center)
                        .font(font)
                        .color(k.c.text_muted),
                )
                .children(none.then(|| add("add-first-server")));
            list.push_child(card(k, &heading, body));
        } else {
            list.push_child(self.server_rows(k, false));
        }
        list
    }
}
