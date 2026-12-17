use super::{
    Category, Desktop, Effect, Effects, El, HashSet, Key, Kit, Metrics, Msg, S, Tx, Win, action,
    bindings,
    bindings::{Control, Kind},
    catalog, col, dispatch, editors,
    editors::{button, group, line, note},
    fields, row, text, tr, tr_key, translate,
};
use crate::state::{messages::ServerCmd, projects::Prompt};
use muxy_app_core::ServerId;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{ListenerStatus, RemoteAccessState, ServerSettingsDoc};
use muxy_ui_next::{Icon, State, card, toggle};
const LOCAL: ServerId = ServerId::local();
const MIB: u64 = 1024 * 1024;

#[derive(Default)]
pub(in crate::state) struct Local {
    pub doc: Option<ServerSettingsDoc>,
    pub clients: Option<RemoteAccessState>,
    pub busy: Option<Key>,
    pending: std::collections::VecDeque<(Key, String)>,
}

impl Local {
    pub(super) fn work(&self, id: Key, v: &str) -> Result<Work, String> {
        match id {
            "server" => return Ok(Work::ReadServerSettings),
            "clients-start" => return Ok(Work::StartPairing),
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
        let l = &mut self.local_settings;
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
        self.advance_local(out);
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
    pub(super) fn server_actions(&self, k: &Kit) -> El {
        let s = &self.servers[&LOCAL];
        let mut controls = group(k).key("server");
        let enabled = !s.stopping && self.local_settings.busy.is_none();
        if !s.ready() {
            let connect = button(
                k,
                "server-connect",
                tr!("Connect"),
                enabled && s.disconnected(),
            );
            return controls.child(connect.on_press(|d: &mut Desktop, tx: &mut Tx| {
                dispatch(d, Msg::Server(ServerCmd::Connect(LOCAL)), tx);
            }));
        }
        let actions = [(true, tr!("Restart Server…")), (false, tr!("Stop Server…"))];
        for (restart, label) in actions {
            let b = button(k, label.clone(), label, enabled);
            controls.push_child(b.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                d.model
                    .ask(Win::key(tx.window_key()), Prompt::Server(LOCAL, restart));
                dispatch(d, Msg::PresentDialogs, tx);
            }));
        }
        controls
    }
    fn clients(&self, layout: &Kit, k: &Kit) -> El {
        let Some(a) = &self.local_settings.clients else {
            return note(
                k,
                if self.servers[&LOCAL].ready() {
                    tr!("Loading clients…")
                } else {
                    tr!("Connect to the local server to manage its clients.")
                },
            );
        };
        let row = line(layout, self.preferences.compact);
        let on = a.settings.enabled;
        let label = tr!("Allow clients");
        let help = tr!(
            "Let paired phones and other Muxy apps reach the local server over the local network or a VPN. A paired phone gets full terminal access; a paired computer can also run commands and change or stop this server."
        );
        let toggle = toggle(k, label.clone(), on, State::Rest)
            .key("clients-access")
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                fields::save(d, "clients-access", (!on).to_string(), tx);
            });
        let m = layout.ext::<Metrics>();
        let info = col()
            .shrink()
            .grow(1.)
            .child(
                text(label.clone())
                    .font(m.form_text(m.headline()))
                    .color(layout.c.text_base),
            )
            .child(text(help).font(m.help()).wrap().color(layout.c.text_muted));
        let access = rune::row()
            .gap(m.space_12())
            .center_y()
            .child(info)
            .child(toggle);
        let mut body = col().pt(m.space_12()).child(card(layout, &label, access));
        if on {
            let label = tr!("Port");
            let input = fields::edit(self, k, "clients-port", &label, a.settings.port.to_string());
            body.push_child(row(
                &label,
                Some(&tr!("From 1024 to 65535. Press Return to save.")),
                input,
            ));
            let status = match &a.status {
                ListenerStatus::Listening => tr!("Listening on port %lld", a.settings.port),
                ListenerStatus::Failed(e) => tr!("Not listening: %@", e),
                _ => tr!("Starting"),
            };
            body.push_child(row(&tr!("Status"), None, note(k, status)));
            body.push_child(route(k, "clients-pair", tr!("Pair a client")));
        }
        for device in &a.devices {
            body.push_child(row(
                &device.name,
                None,
                route(k, &device.name, tr!("Revoke…")),
            ));
        }
        body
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
                            fields::save(d, "clients", String::new(), tx);
                        }
                    })
                    .child(self.clients(layout, k)),
            );
        }
        Some(self.remotes(layout, k))
    }
    fn remotes(&self, layout: &Kit, k: &Kit) -> El {
        let m = layout.ext::<Metrics>();
        let add = |id: &str| action(k, id, tr!("Add Server…"), super::super::remotes::add);
        let header = row()
            .center_y()
            .gap(m.space_8())
            .child(col().grow(1.).min_w(0.).child(self.filter(
                layout,
                "server-filter",
                tr_key!("Search servers…"),
            )))
            .child(route(k, "pair-link", tr!("Pair with Link…")))
            .child(add("add-server"));
        let mut list = col().gap(m.space_14()).py(m.space_12()).child(header);
        let q = self.preferences.filter.text.trim().to_lowercase();
        for e in &self.settings.servers {
            if !format!("{} {}", e.name, e.destination())
                .to_lowercase()
                .contains(&q)
            {
                continue;
            }
            let id = e.id;
            let connected = self
                .servers
                .get(&id)
                .is_some_and(super::super::servers::Server::ready);
            let (label, cmd) = if connected {
                (tr!("Disconnect"), ServerCmd::Disconnect(id))
            } else {
                (tr!("Connect"), ServerCmd::Connect(id))
            };
            let b = action(k, format!("connect-{id}"), label, move |d, tx| {
                dispatch(d, Msg::Server(cmd), tx);
            });
            list.push_child(line(layout, false)(&e.name, Some(e.destination()), b));
        }
        if self.settings.servers.is_empty() {
            let heading = tr!("No remote servers yet");
            let body=col().items_center().py(m.space_16()).gap(m.space_12())
                .child(Icon::Globe.sized(m.icon_xxl(),k.c.text_muted))
                .child(text(heading.clone()).font(m.form_text(m.headline())).color(k.c.text_base))
                .child(text(tr!("Pair with another Muxy server using its link, or add one you reach over SSH, to work with its projects here.")).wrap().font(m.help()).color(k.c.text_muted))
                .child(add("add-first-server"));
            list.push_child(card(layout, &heading, body));
        }
        list
    }
}
