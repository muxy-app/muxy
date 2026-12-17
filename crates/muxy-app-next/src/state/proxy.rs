use muxy_app_core::settings::{DEFAULT_PROXY_BYPASS, ProxyKind, ProxySettings};
use muxy_core::tr;
use muxy_protocol::Feature;
use muxy_ui_next::{
    Button, ButtonKind, Kit, OverlayStack, Placement, Popover, State, TextInput, segmented_row,
    theme::Metrics, toggle,
};
use rune::{El, TextEdit, Tx, row, text};

use super::{S, ServerId, Win};
use crate::desktop::Desktop;

pub(crate) struct Form {
    fields: [TextEdit; 5],
    kind: ProxyKind,
    global: bool,
    error: Option<String>,
}

fn current(d: &mut Desktop) -> &mut Form {
    let saved = &d.model.proxy;
    d.model.proxy_form.get_or_insert_with(|| {
        let p = saved.clone().unwrap_or_else(|| ProxySettings {
            bypass: DEFAULT_PROXY_BYPASS.into(),
            ..Default::default()
        });
        let port = if p.port == 0 {
            String::new()
        } else {
            p.port.to_string()
        };
        let mut fields = [p.host, port, p.username, p.password, p.bypass].map(TextEdit::new);
        fields[3].set_secure(true);
        Box::new(Form {
            fields,
            kind: p.kind,
            global: p.global,
            error: d.model.proxy_error.clone(),
        })
    })
}

pub(crate) fn open(d: &mut Desktop, tx: &mut Tx) {
    Win::Main.activate(tx);
    current(d);
    tx.focus("proxy-host", false);
}

pub(crate) fn close(d: &mut Desktop, _: &mut Tx) {
    d.model.proxy_form = None;
}

fn save(d: &mut Desktop, remove: bool, tx: &mut Tx) {
    let Some(form) = &mut d.model.proxy_form else {
        return;
    };
    let previous = d.runner.proxy.clone();
    let settings = (!remove).then(|| form.submitted()).transpose();
    match settings.and_then(|settings| {
        d.runner.save_proxy(settings.as_ref())?;
        d.model.proxy = settings;
        Ok(())
    }) {
        Ok(()) => {
            d.model.proxy_error = None;
            let notice = if remove {
                tr!("Proxy removed")
            } else {
                tr!("Proxy saved")
            };
            d.model.problems.notice = Some((notice.into_owned(), None));
            close(d, tx);
            if previous != d.runner.proxy {
                crate::desktop::dispatch(d, super::Msg::ProxyChanged, tx);
            }
        }
        Err(error) => form.error = Some(error),
    }
}

fn submit(d: &mut Desktop, tx: &mut Tx) {
    save(d, false, tx);
}

impl Form {
    fn submitted(&self) -> Result<ProxySettings, String> {
        let [host, port, user, password, bypass] = &self.fields;
        let invalid_port = || tr!("Enter a port from 1 to 65535").into_owned();
        let settings = ProxySettings {
            kind: self.kind,
            host: host.text.trim().into(),
            port: port.text.trim().parse().map_err(|_| invalid_port())?,
            username: user.text.trim().into(),
            password: password.text.clone(),
            bypass: bypass.text.trim().into(),
            global: self.global,
        };
        settings.validate().map_err(|_| {
            if settings.host.is_empty() || settings.host.contains(['/', '@', ' ']) {
                tr!("Enter the proxy's host name or address, without http://").into_owned()
            } else if settings.port == 0 {
                invalid_port()
            } else if settings.username.is_empty() {
                tr!("Enter the user name for this password").into_owned()
            } else {
                tr!("The proxy settings contain characters that can't be used").into_owned()
            }
        })?;
        Ok(settings)
    }

    fn fields(&self, k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        let kind = tr!("Type");
        let choices = segmented_row(
            k,
            &*kind,
            &["HTTP", "SOCKS5"],
            usize::from(self.kind == ProxyKind::Socks5),
            |d: &mut Desktop, i, _| {
                let f = current(d);
                f.kind = if i == 0 {
                    ProxyKind::Http
                } else {
                    ProxyKind::Socks5
                };
                f.error = None;
            },
        );
        let input = |index: usize, key: &'static str, label: &str, hint: &str| {
            let field = TextInput::new(key, &self.fields[index], move |d| {
                &mut current(d).fields[index]
            })
            .label(label)
            .placeholder(hint)
            .on_submit(submit)
            .on_cancel(close)
            .on_change(|d, _| current(d).error = None)
            .build(k);
            Popover::field(k, label, field)
        };
        let flex = |field: El| field.flex_basis(0.0).grow(1.0).min_w(0.0);
        let pair = || row().w_full().gap(m.space_8());
        let optional = tr!("optional");
        let global = tr!("Use for the whole app");
        let switch = toggle(k, &*global, self.global, State::Rest)
            .key("proxy-global")
            .on_press(|d: &mut Desktop| {
                let f = current(d);
                f.global = !f.global;
                f.error = None;
            });
        Popover::body(k)
            .gap(m.space_12())
            .child(Popover::field(k, &kind, choices))
            .child(
                pair()
                    .child(flex(input(0, "proxy-host", &tr!("Host"), "127.0.0.1")))
                    .child(input(1, "proxy-port", &tr!("Port"), "8080").w(m.port_width())),
            )
            .child(
                pair()
                    .child(flex(input(2, "proxy-username", &tr!("User"), &optional)))
                    .child(flex(input(
                        3,
                        "proxy-password",
                        &tr!("Password"),
                        &optional,
                    ))),
            )
            .child(input(
                4,
                "proxy-bypass",
                &tr!("No proxy for"),
                DEFAULT_PROXY_BYPASS,
            ))
            .child(
                row().center_y().gap(m.space_6()).child(switch).child(
                    text(global)
                        .font(m.popover_text(k.caption()))
                        .color(k.c.text_base),
                ),
            )
    }

    fn body(&self, s: &S, k: &Kit, height: f32) -> El {
        let m = k.ext::<Metrics>();
        let close = Button::new(ButtonKind::Secondary, tr!("Close"))
            .build(k)
            .key("close-proxy")
            .on_press(close);
        let note = |message: &str, color| {
            text(message)
                .font(m.popover_text(k.caption()))
                .wrap_anywhere()
                .color(color)
        };
        let scope = if self.global {
            tr!(
                "New terminals on this computer, Muxy's own downloads, and SSH to remote servers use the proxy. Terminals already running keep their settings."
            )
        } else {
            tr!(
                "Right-click a terminal and choose Apply Proxy to use it there. The terminal restarts in the same folder."
            )
        };
        let mut fields = self.fields(k).child(note(&scope, k.c.text_muted));
        if s.servers.get(&ServerId::local()).is_some_and(|server| {
            server.ready() && !server.features.contains(&Feature::SESSION_ENVIRONMENT)
        }) {
            fields.push_child(note(&tr!("This computer's server is from an older Muxy and starts terminals without the proxy. Restart the server to update it."), k.c.warning.icon).role("status"));
        }
        if let Some(error) = &self.error {
            fields.push_child(
                note(error, k.c.danger.icon)
                    .key("proxy-error")
                    .role("alert"),
            );
        }
        let mut footer = Popover::footer(k);
        if s.proxy.is_some() {
            footer.push_child(
                Button::new(ButtonKind::Secondary, tr!("Remove Proxy"))
                    .build(k)
                    .key("proxy-remove")
                    .on_press(|d: &mut Desktop, tx: &mut Tx| save(d, true, tx)),
            );
        }
        let submit = Button::new(ButtonKind::Primary, tr!("Save"))
            .build(k)
            .key("proxy-save")
            .on_press(submit);
        Popover::above_status(k, height)
            .key("proxy-popover")
            .child(Popover::header(k, &tr!("Proxy")).child(close))
            .child(fields)
            .child(footer.child(rune::el().grow(1.0)).child(submit))
    }

    pub(crate) fn show(&self, s: &S, k: &Kit, height: f32, stack: &mut OverlayStack<Desktop>) {
        let name = tr!("Proxy");
        let body = self.body(s, k, height);
        let width = k.ext::<Metrics>().proxy_width();
        if s.settings.appearance.status_bar_visible {
            stack.anchored_popover(
                "status-right",
                Popover {
                    name: &name,
                    placement: Placement::TopEnd,
                    width: Some(width),
                    boundary: None,
                    body,
                },
                close,
            );
        } else {
            stack.popover_dialog("proxy-dialog", &name, body, width, close);
        }
    }
}

impl S {
    pub(super) fn proxy_changed(&mut self, out: &mut super::Effects) {
        for entry in self.settings.servers.clone() {
            let id = entry.id;
            if entry.paired.is_some() || self.background_connection(id).is_none() {
                continue;
            }
            let Some(server) = self.servers.get(&id) else {
                continue;
            };
            let held = server.disconnected() || server.stopping;
            self.retire(id, out);
            if let Some(server) = self.servers.get_mut(&id) {
                server.retry.held = held;
                server.worker_available = false;
                out.push(super::Effect::StartWorker(server.epoch(id), entry));
            }
        }
    }
}
