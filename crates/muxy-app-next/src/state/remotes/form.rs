use super::{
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
pub(in crate::state) struct Form {
    pub id: Option<ServerId>,
    pub fields: [TextEdit; 8],
    pub automatic: bool,
    pub custom: bool,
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
fn cancel(d: &mut Desktop, tx: &mut Tx) {
    send(Cancel, d, tx);
}
fn save(d: &mut Desktop, tx: &mut Tx) {
    send(Save, d, tx);
}
impl Form {
    pub(super) fn new(e: Option<&ServerEntry>) -> Self {
        let (host, user, port) = e
            .map(|e| ssh::split_destination(&e.ssh))
            .unwrap_or_default();
        let identity = e.and_then(|e| e.identity_file.clone());
        let command = e.and_then(|e| e.ssh_command.clone());
        let automatic = identity.is_none();
        let custom = command.is_some();
        let mut fields = [
            e.map(|e| e.name.clone()).unwrap_or_default(),
            e.and_then(|e| e.group.clone()).unwrap_or_default(),
            host,
            command.unwrap_or_default(),
            user,
            port,
            identity.unwrap_or_default(),
            String::new(),
        ]
        .map(TextEdit::new);
        fields[7].set_secure(true);
        Self {
            id: e.map(|e| e.id),
            fields,
            automatic,
            custom,
            password: e.is_some_and(|e| e.password_login),
            result: None,
            ticket: ServerId::new(),
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.ticket = ServerId::new();
        self.result = None;
    }
    pub(super) fn entry(&self) -> Result<ServerEntry, String> {
        let [name, group, host, command, user, port, identity, _] =
            self.fields.each_ref().map(|f| f.text.clone());
        ServerFields {
            name,
            group,
            host,
            user,
            port,
            ssh_command: self.custom.then_some(command),
            identity_file: if self.automatic {
                String::new()
            } else {
                identity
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
        let (message, color) = match &self.result {
            None if self.custom => (
                tr!(
                    "Runs a local program with Muxy's remote command appended. It must connect without prompts or a TTY. Use an absolute program path if it isn't on Muxy's PATH."
                ),
                k.c.text_muted,
            ),
            None => (
                tr!("Muxy uses your SSH config, keys, and agent. A password is never saved."),
                k.c.text_muted,
            ),
            Some(Testing) => (tr!("Testing connection…"), k.c.text_muted),
            Some(Installing) => (
                tr!("Installing muxy-server, then testing connection…"),
                k.c.text_muted,
            ),
            Some(UntrustedHost(p)) => {
                let details = p
                    .split("\nAre you sure you want to continue connecting")
                    .next()
                    .unwrap_or(p);
                (
                    tr!(
                        "%@\n\nVerify this fingerprint with your server administrator before trusting it.",
                        details
                    ),
                    k.c.warning.icon,
                )
            }
            Some(Failed(e)) => (e.clone().into(), k.c.danger.icon),
            Some(InstallFailed(e)) => (tr!("Install failed: %@", e), k.c.danger.icon),
            Some(NotInstalled(_)) => (
                tr!("SSH connected. Install muxy-server to finish setting up this server."),
                k.c.text_muted,
            ),
            Some(Succeeded(v)) => (tr!("Connection succeeded · Muxy %@", v), k.c.text_accent),
        };
        text(message)
            .role("status")
            .font(k.caption())
            .wrap_anywhere()
            .color(color)
    }
    fn field(&self, k: &Kit, i: usize, key: &'static str, label: &str, hint: &str) -> El {
        let m = k.ext::<Metrics>();
        let mut input = TextInput::new(key, &self.fields[i], move |d| &mut current(d).fields[i])
            .label(label)
            .placeholder(hint)
            .on_submit(save)
            .on_cancel(cancel)
            .on_change(move |d, tx| send(Changed(i), d, tx))
            .build(k);
        if i == 6 {
            let ticket = self.ticket;
            let browse = Button::new(Secondary, tr!("Browse…")).build(k).on_press(
                move |_: &mut Desktop, tx: &mut Tx| {
                    tx.open_file(
                        rune::FileDialogOptions::default(),
                        move |d: &mut Desktop, r, tx| {
                            if let Ok(Some(path)) = r
                                && let Some(f) = d.model.editor().filter(|f| f.ticket == ticket)
                            {
                                f.fields[6] = TextEdit::new(path.display().to_string());
                                send(Changed(6), d, tx);
                            }
                        },
                    );
                },
            );
            input = row()
                .gap(m.space_6())
                .child(input.grow(1.).min_w(0.).flex_basis(0.))
                .child(browse);
        }
        Popover::field(k, label, input)
    }
    fn body(&self, k: &Kit, title: &str) -> El {
        let m = k.ext::<Metrics>();

        let switch = |key: &str, label: &str, on: bool, custom: bool| {
            let control = toggle(k, label, on, State::Rest).key(key).on_press(
                move |d: &mut Desktop, tx: &mut Tx| {
                    let f = current(d);
                    if custom {
                        f.custom = !on;
                        tx.focus(if on { "server-host" } else { "server-command" }, false);
                    } else {
                        f.password = !on;
                        if !on {
                            tx.focus("server-password", false);
                        }
                    }
                    send(Changed(3), d, tx);
                },
            );
            row()
                .center_y()
                .gap(m.space_6())
                .child(control)
                .child(text(label).font(k.caption()).color(k.c.text_base))
        };
        let field =
            |i, key, label: std::borrow::Cow<str>, hint: &str| self.field(k, i, key, &label, hint);
        let optional = tr!("optional");
        let title = text(title)
            .font(Metrics::semibold(m.headline()))
            .color(k.c.text_base);
        let mut body = col().gap(m.space_14()).key_context("Form").child(title);
        body.push_child(field(
            0,
            "server-name",
            tr!("Name"),
            &tr!("Shown in the sidebar"),
        ));
        body.push_child(field(1, "server-group", tr!("Group"), &optional));
        let custom = tr!("Custom command");
        body.push_child(switch("server-custom-command", &custom, self.custom, true));
        if self.custom {
            body.push_child(field(
                3,
                "server-command",
                tr!("SSH command"),
                "swiftvm ssh my-vm",
            ));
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
            body.push_child(switch(
                "server-password-login",
                &login,
                self.password,
                false,
            ));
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
        let target = &self.fields[if self.custom { 3 } else { 2 }].text;
        let enabled = !target.trim().is_empty() && self.result != Some(Installing);
        let button = |key: &str, label, kind, on| {
            let state = if on { State::Rest } else { State::Disabled };
            Button::new(kind, label).state(state).build(k).key(key)
        };
        if matches!(self.result, Some(UntrustedHost(_))) {
            let trust = button("server-trust", tr!("Trust & Test"), Secondary, true);
            body.push_child(
                trust.on_press(|d: &mut Desktop, tx: &mut Tx| send(super::Action::Trust, d, tx)),
            );
        }
        if self.installable() && ssh::released_version().is_some() {
            let label = tr!("Install muxy-server & Test Connection");
            let offer = button("server-install", label, Secondary, true);
            body.push_child(
                offer
                    .on_press(|d: &mut Desktop, tx: &mut Tx| send(super::Action::OfferTest, d, tx)),
            );
        }
        let test = button(
            "server-test",
            tr!("Test Connection"),
            Secondary,
            enabled && self.result != Some(Testing),
        );
        body.child(
            row()
                .gap(m.space_6())
                .pt(m.space_6())
                .child(test.on_press(|d: &mut Desktop, tx: &mut Tx| send(Probe, d, tx)))
                .child(col().grow(1.))
                .child(button("server-cancel", tr!("Cancel"), Secondary, true).on_press(cancel))
                .child(button("server-save", tr!("Save"), Primary, enabled).on_press(save)),
        )
    }
}
impl WindowUi {
    pub(crate) fn server_editor(&self, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        if let Some(f) = &self.server_form {
            let title = if f.id.is_none() {
                tr!("Add Remote Server")
            } else {
                tr!("Edit Remote Server")
            };
            stack.form_card("server-form", &title, f.body(k, &title), cancel);
        }
    }
}
