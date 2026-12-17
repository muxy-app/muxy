use super::{
    Action::{OfferTest, Trust},
    Cancel, Changed, Desktop, Failed, InstallFailed, Installing, NotInstalled, Probe, Save,
    ServerEntry, ServerFields, ServerId, Succeeded, Test, Testing, TextEdit, Tx, UntrustedHost,
    Win, WindowUi, send, ssh, tr,
};
use muxy_ui_next::{
    Button,
    ButtonKind::{Primary, Secondary},
    Kit, OverlayStack, Popover, State, TextInput,
    theme::Metrics,
    toggle,
};
use rune::{El, col, row, text};
#[derive(PartialEq, Eq)]
pub(super) enum Mode {
    Ssh,
    Custom,
    Pair,
}
pub(in crate::state) struct Form {
    pub id: Option<ServerId>,
    pub fields: [TextEdit; 8],
    pub(super) mode: Mode,
    pub automatic: bool,
    password: bool,
    pub result: Option<Test>,
    pub ticket: ServerId,
}
fn current(d: &mut Desktop) -> &mut Form {
    d.model
        .windows
        .entry(Win::Main)
        .or_default()
        .server_form
        .get_or_insert_with(|| Box::new(Form::new(None)))
}
impl Form {
    pub(super) fn focus_key(&self) -> &'static str {
        if self.mode == Mode::Pair {
            "pair-link"
        } else if self.mode == Mode::Custom {
            "server-command"
        } else {
            "server-host"
        }
    }
    pub(super) fn new(e: Option<&ServerEntry>) -> Self {
        let id = e.map(|e| e.id);
        let blank = || ServerEntry::new(String::new(), String::new());
        let e = e.cloned().unwrap_or_else(blank);
        let (host, user, port) = ssh::split_destination(&e.ssh);
        let automatic = e.identity_file.is_none();
        let custom = e.ssh_command.is_some();
        let group = e.group.unwrap_or_default();
        let command = e.ssh_command.unwrap_or_default();
        let key = e.identity_file.unwrap_or_default();
        let mut fields =
            [e.name, group, host, command, user, port, key, String::new()].map(TextEdit::new);
        fields[7].set_secure(true);
        Self {
            id,
            fields,
            mode: if custom { Mode::Custom } else { Mode::Ssh },
            automatic,
            password: e.password_login,
            result: None,
            ticket: ServerId::new(),
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.ticket = ServerId::new();
        self.result = None;
    }
    pub(super) fn entry(&self) -> Result<ServerEntry, String> {
        let value = |i: usize| self.fields[i].text.clone();
        ServerFields {
            name: value(0),
            group: value(1),
            host: value(2),
            user: value(4),
            port: value(5),
            ssh_command: (self.mode == Mode::Custom).then(|| value(3)),
            identity_file: if self.automatic {
                String::new()
            } else {
                value(6)
            },
            password_login: self.password,
            ..ServerFields::default()
        }
        .entry(self.id)
    }
    pub(super) fn installable(&self) -> bool {
        matches!(self.result, Some(NotInstalled(_) | InstallFailed(_)))
    }
    fn status(&self, k: &Kit) -> El {
        let note =
            |message: std::borrow::Cow<str>| text(message.into_owned()).color(k.c.text_muted);
        let status = match &self.result {
            None if self.mode == Mode::Custom => note(tr!(
                "Runs a local program with Muxy's remote command appended. It must connect without prompts or a TTY. Use an absolute program path if it isn't on Muxy's PATH."
            )),
            None => note(tr!(
                "Muxy uses your SSH config, keys, and agent. A password is never saved."
            )),
            Some(Testing) => note(tr!("Testing connection…")),
            Some(Installing) => note(tr!("Installing muxy-server, then testing connection…")),
            Some(UntrustedHost(p)) => {
                let question = "\nAre you sure you want to continue connecting";
                let details = p.split_once(question).map_or(p.as_str(), |v| v.0);
                let message = tr!(
                    "%@\n\nVerify this fingerprint with your server administrator before trusting it.",
                    details
                );
                text(message).color(k.c.warning.icon)
            }
            Some(Failed(e)) => text(e).color(k.c.danger.icon),
            Some(InstallFailed(e)) => text(tr!("Install failed: %@", e)).color(k.c.danger.icon),
            Some(NotInstalled(_)) => note(tr!(
                "SSH connected. Install muxy-server to finish setting up this server."
            )),
            Some(Succeeded(v)) => {
                text(tr!("Connection succeeded · Muxy %@", v)).color(k.c.text_accent)
            }
        };
        status.role("status").font(k.caption()).wrap_anywhere()
    }
    fn field(&self, k: &Kit, i: usize, key: &'static str, label: &str, hint: &str) -> El {
        let m = k.ext::<Metrics>();
        let mut input = TextInput::new(key, &self.fields[i], move |d| &mut current(d).fields[i])
            .label(label)
            .placeholder(hint)
            .on_submit(send(Save))
            .on_cancel(send(Cancel))
            .on_change(send(Changed(i)))
            .build(k);
        if i == 6 {
            let ticket = self.ticket;
            let browse = Button::new(Secondary, tr!("Browse…")).build(k);
            let open = move |_: &mut Desktop, tx: &mut Tx| {
                let options = rune::FileDialogOptions::default();
                tx.open_file(options, move |d: &mut Desktop, r, tx| {
                    if let Ok(Some(path)) = r
                        && let Some(f) = d.model.editor().filter(|f| f.ticket == ticket)
                    {
                        f.fields[6] = TextEdit::new(path.display().to_string());
                        send(Changed(6))(d, tx);
                    }
                });
            };
            let field = input.grow(1.).min_w(0.).flex_basis(0.);
            input = row()
                .gap(m.space_6())
                .children([field, browse.on_press(open)]);
        }
        Popover::field(k, label, input)
    }
    fn pair_status(&self, k: &Kit, running: bool) -> El {
        if let Some(Failed(error)) = &self.result {
            return text(error).color(k.c.danger.icon);
        }
        let help = if running {
            tr!("Pairing… It is saved when it finishes, even if you close this form.")
        } else if self.id.is_some() {
            tr!(
                "If it was revoked, moved, or reset, copy a new pairing link from its Settings → Clients to pair again."
            )
        } else {
            tr!(
                "On the other computer, open Settings → Clients, turn on Allow clients, and copy its pairing link. Both computers must reach each other on the network or through a VPN."
            )
        };
        text(help).color(k.c.text_muted)
    }
    fn switch(k: &Kit, key: &str, label: &str, on: bool, custom: bool) -> El {
        let m = k.ext::<Metrics>();
        let control = toggle(k, label, on, State::Rest).key(key);
        let switch = move |d: &mut Desktop, tx: &mut Tx| {
            let f = current(d);
            if custom {
                f.mode = if on { Mode::Ssh } else { Mode::Custom };
                tx.focus(f.focus_key(), false);
            } else {
                f.password = !on;
                if !on {
                    tx.focus("server-password", false);
                }
            }
            send(Changed(3))(d, tx);
        };
        let label = text(label).font(k.caption()).color(k.c.text_base);
        row()
            .center_y()
            .gap(m.space_6())
            .children([control.on_press(switch), label])
    }
    fn body(&self, k: &Kit, title: &str, running: bool) -> El {
        let m = k.ext::<Metrics>();

        let field =
            |i, key, label: std::borrow::Cow<str>, hint: &str| self.field(k, i, key, &label, hint);
        let optional = tr!("optional");
        let name_hint = tr!("Shown in the sidebar");
        let title = text(title)
            .font(Metrics::semibold(m.headline()))
            .color(k.c.text_base);
        let mut body = col().gap(m.space_14()).key_context("Form").child(title);
        if self.mode == Mode::Pair {
            let edit = self.id.is_some();
            let hint = if edit {
                tr!("Paste a new link to pair again")
            } else {
                "muxy://pair?…".into()
            };
            let enabled = !running && (edit || !self.fields[2].text.trim().is_empty());
            let status = self.pair_status(k, running);
            let save = Button::new(Primary, if edit { tr!("Save") } else { tr!("Pair") }).state(
                if enabled {
                    State::Rest
                } else {
                    State::Disabled
                },
            );
            return body.children([
                field(2, "pair-link", tr!("Pairing Link"), &hint),
                field(0, "pair-name", tr!("Name"), &name_hint),
                field(1, "pair-group", tr!("Group"), &optional),
                status.role("status").font(k.caption()).wrap_anywhere(),
                row().gap(m.space_8()).children([
                    col().grow(1.),
                    Button::new(Secondary, tr!("Cancel"))
                        .build(k)
                        .on_press(send(Cancel)),
                    save.build(k).key("pair-save").on_press(send(Save)),
                ]),
            ]);
        }
        body.push_child(field(0, "server-name", tr!("Name"), &name_hint));
        body.push_child(field(1, "server-group", tr!("Group"), &optional));
        let custom = tr!("Custom command");
        body.push_child(Self::switch(
            k,
            "server-custom-command",
            &custom,
            self.mode == Mode::Custom,
            true,
        ));
        if self.mode == Mode::Custom {
            let example = "swiftvm ssh my-vm";
            body.push_child(field(3, "server-command", tr!("SSH command"), example));
        } else {
            let hint = tr!("host, address, or ~/.ssh/config alias");
            body.push_child(field(2, "server-host", tr!("SSH host"), &hint));
            let user = field(4, "server-user", tr!("User"), &optional);
            let port = field(5, "server-port", tr!("Port"), "22");
            body.push_child(
                row()
                    .gap(m.space_8())
                    .child(user.grow(1.).flex_basis(0.))
                    .child(port.w(m.port_width())),
            );
            let auto = self.automatic && !self.fields[6].text.is_empty();
            let label = if auto {
                tr!("Identity file (automatic)")
            } else {
                tr!("Identity file")
            };
            let hint = tr!("Use SSH config or agent");
            body.push_child(field(6, "server-identity", label, &hint));
            if auto {
                let hint =
                    tr!("SSH can also try your other keys. Edit or browse to use a specific key.");
                body.push_child(text(hint).font(k.caption()).wrap().color(k.c.text_muted));
            }
            let login = tr!("Log in with a password");
            let password = Self::switch(k, "server-password-login", &login, self.password, false);
            body.push_child(password);
            if self.password {
                let hint = tr!("Asked when connecting if empty");
                body.push_child(field(7, "server-password", tr!("Password"), &hint));
            }
        }
        body.push_child(self.status(k));
        self.actions(k, body)
    }
    fn actions(&self, k: &Kit, mut body: El) -> El {
        let m = k.ext::<Metrics>();
        let target = &self.fields[if self.mode == Mode::Custom { 3 } else { 2 }].text;
        let enabled = !target.trim().is_empty() && self.result != Some(Installing);
        let button = |key: &str, label, action, on| {
            let kind = match action {
                Save => Primary,
                _ => Secondary,
            };
            let state = if on { State::Rest } else { State::Disabled };
            let b = Button::new(kind, label).state(state).build(k);
            b.key(key).on_press(send(action))
        };
        if matches!(self.result, Some(UntrustedHost(_))) {
            body.push_child(button("server-trust", tr!("Trust & Test"), Trust, true));
        }
        if self.installable() && ssh::released_version().is_some() {
            let label = tr!("Install muxy-server & Test Connection");
            body.push_child(button("server-install", label, OfferTest, true));
        }
        let test = enabled && self.result != Some(Testing);
        let actions = row().gap(m.space_6()).pt(m.space_6());
        body.child(actions.children([
            button("server-test", tr!("Test Connection"), Probe, test),
            col().grow(1.),
            button("server-cancel", tr!("Cancel"), Cancel, true),
            button("server-save", tr!("Save"), Save, enabled),
        ]))
    }
}
impl WindowUi {
    pub(crate) fn server_editor(&self, s: &super::S, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        if let Some(f) = &self.server_form {
            let title = match f.id {
                None if f.mode == Mode::Pair => tr!("Pair with Another Computer"),
                Some(_) if f.mode == Mode::Pair => tr!("Edit Paired Server"),
                None => tr!("Add Remote Server"),
                Some(_) => tr!("Edit Remote Server"),
            };
            stack.form_card(
                "server-form",
                &title,
                f.body(k, &title, s.pairing.running),
                send(Cancel),
            );
        }
    }
}
