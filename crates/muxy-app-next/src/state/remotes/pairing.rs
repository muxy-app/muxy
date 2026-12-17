use super::{
    Action, Effect, Effects, Failed, Form, Job, Msg, Runner, S, ServerEntry, ServerId, Win, tr,
};
use muxy_app_core::settings::{PairedServer, PairingTokens};
use muxy_client::{Client, ClientError};
use muxy_protocol::{DeviceKind, ErrorCode, Paired, PairingInvite};

#[derive(Default)]
pub(in crate::state) struct Pairing {
    pub(in crate::state) running: bool,
    unsaved: Option<(PairingInvite, Paired)>,
}
#[derive(Clone)]
pub(crate) struct Request {
    ticket: ServerId,
    id: Option<ServerId>,
    name: String,
    group: Option<String>,
    invite: Option<PairingInvite>,
}
impl Request {
    fn new(f: &Form, s: &S) -> Result<Self, String> {
        let [name, group, link] = [0, 1, 2].map(|i| f.fields[i].text.trim());
        if !name.is_empty() {
            ServerEntry::validate_name(name).map_err(|e| e.to_string())?;
        }
        if !group.is_empty() {
            ServerEntry::validate_group(group).map_err(|e| e.to_string())?;
        }
        let invite = if link.is_empty() && f.id.is_some() {
            None
        } else {
            Some(PairingInvite::parse_link(link).map_err(|_| {
                tr!("Paste the whole pairing link from the other computer's Settings → Clients.")
            })?)
        };
        let request = Self {
            ticket: f.ticket,
            id: f.id,
            name: name.into(),
            group: (!group.is_empty()).then(|| group.into()),
            invite,
        };
        request.existing(s)?;
        Ok(request)
    }
    fn existing<'a>(&self, s: &'a S) -> Result<Option<&'a ServerEntry>, String> {
        let owner = self.invite.as_ref().and_then(|i| {
            s.settings.servers.iter().find(|e| {
                e.paired
                    .as_ref()
                    .is_some_and(|p| p.has_certificate(&i.fingerprint))
            })
        });
        let Some(id) = self.id else { return Ok(owner) };
        if let Some(e) = owner.filter(|e| e.id != id) {
            return Err(tr!("This link is for %@, which is already listed. Pair it again from its own Edit… form.",&e.name).into());
        }
        s.settings
            .server(id)
            .filter(|e| e.paired.is_some())
            .map(Some)
            .ok_or_else(|| tr!("This remote server is no longer listed").into())
    }
    pub(super) fn save(
        &self,
        runner: &Runner,
        s: &S,
        paired: Option<&Paired>,
    ) -> Result<(Vec<ServerEntry>, Option<ServerId>), Box<dyn std::error::Error>> {
        let old = self.existing(s)?;
        let mut settings = s.settings.clone();
        let path = runner.state_path.with_file_name("settings.toml");
        let mut entry = if let (Some(i), Some(p)) = (&self.invite, paired) {
            let mut e = ServerEntry::paired(
                p.name.clone(),
                PairedServer {
                    hosts: i.hosts.clone(),
                    port: i.port,
                    fingerprint: muxy_core::hex::encode(&i.fingerprint),
                    device: p.credential.device,
                },
            );
            if let Some(old) = old {
                e.id = old.id;
                e.name.clone_from(&old.name);
            }
            e
        } else {
            old.ok_or_else(|| tr!("This remote server is no longer listed"))?
                .clone()
        };
        if !self.name.is_empty() {
            entry.name.clone_from(&self.name);
        }
        entry.group = self.group.clone().or_else(|| {
            old.filter(|_| self.id.is_none())
                .and_then(|e| e.group.clone())
        });
        entry.validate()?;
        let id = entry.id;
        let tokens = path.with_file_name("paired-servers.toml");
        let write = || {
            if old.is_some() {
                settings.update_server(entry, &path)
            } else {
                settings.add_server(entry, &path)
            }
        };
        if let Some(p) = paired {
            let previous = PairingTokens::load(&tokens)?.token(id);
            PairingTokens::set(&tokens, id, &p.credential.token)?;
            write().inspect_err(|_| {
                let _ = match previous {
                    Some(t) => PairingTokens::set(&tokens, id, &t),
                    None => PairingTokens::remove(&tokens, &[id]),
                };
            })?;
        } else {
            write()?;
        }
        Ok((settings.servers, paired.map(|_| id)))
    }
}
impl S {
    pub(super) fn pair_server(&mut self, out: &mut Effects) {
        if self.pairing.running {
            return;
        }
        let Some(f) = self.windows[&Win::Main].server_form.as_ref() else {
            return;
        };
        let r = match Request::new(f, self) {
            Ok(r) => Box::new(r),
            Err(error) => {
                return out.push(Msg::Remote(Action::Tested(f.ticket, Failed(error))).dispatch());
            }
        };
        self.pairing.running = true;
        if let Some(i) = r.invite.clone() {
            if let Some((_, p)) = self.pairing.unsaved.as_ref().filter(|(old, _)| old == &i) {
                out.push(Effect::Manage(Job::Pair(r, Some(p.clone()))));
            } else {
                out.push(Effect::Background(Box::new(move || {
                    let result = Client::pair(&i, &computer_name(), DeviceKind::Computer)
                        .map(|(client, p)| {
                            client.disconnect();
                            p
                        })
                        .map_err(|e| pairing_failure(&e));
                    Msg::Remote(Action::Paired(r, result))
                })));
            }
        } else {
            out.push(Effect::Manage(Job::Pair(r, None)));
        }
    }
    pub(super) fn pair_result(&mut self, r: &Request, error: Option<String>, out: &mut Effects) {
        self.pairing.running = false;
        let current = self.editor().filter(|f| f.ticket == r.ticket);
        if let Some(error) = error {
            if let Some(f) = current {
                f.result = Some(Failed(error));
            } else {
                self.fail(error, out);
            }
        } else {
            if current.is_some() {
                self.windows.entry(Win::Main).or_default().server_form = None;
            }
            if r.invite.is_some() {
                self.pairing.unsaved = None;
            }
        }
    }
    pub(super) fn accepted(&mut self, r: Box<Request>, p: Paired, out: &mut Effects) {
        self.pairing.unsaved = r.invite.clone().map(|i| (i, p.clone()));
        out.push(Effect::Manage(Job::Pair(r, Some(p))));
    }
}
fn pairing_failure(error: &ClientError) -> String {
    match error {
        ClientError::Server(reply) if reply.code == ErrorCode::Unauthorized => tr!(
            "This link has expired or was already used. Copy a new one from the other computer."
        )
        .to_string(),
        ClientError::Server(reply) => reply.message.clone(),
        ClientError::IdentityMismatch => tr!(
            "The computer at this link isn't the one that made it. Copy the link again from its Settings → Clients."
        )
        .to_string(),
        ClientError::Io(error) => tr!(
            "Can't reach the computer in this link (%@). Both computers must be on the same network or VPN. On macOS, also allow Muxy in System Settings → Privacy & Security → Local Network, then pair again.",
            error.to_string()
        )
        .to_string(),
        error => error.to_string(),
    }
}

fn computer_name() -> String {
    #[cfg(unix)]
    let name = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .trim()
        .to_owned();
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let mut label = String::new();
    for character in name
        .strip_suffix(".local")
        .unwrap_or(&name)
        .chars()
        .filter(|character| !character.is_control())
    {
        if label.len() + character.len_utf8() > muxy_protocol::MAX_DEVICE_NAME {
            break;
        }
        label.push(character);
    }
    if label.is_empty() {
        tr!("Computer").to_string()
    } else {
        label
    }
}

#[cfg(test)]
mod tests {
    use muxy_protocol::ErrorReply;

    use super::*;

    #[test]
    fn an_expired_link_says_to_copy_a_new_one() {
        let expired = ClientError::Server(ErrorReply {
            code: ErrorCode::Unauthorized,
            message: "this device is not paired with the server".into(),
        });
        assert!(pairing_failure(&expired).contains("expired"));
        let old = ClientError::Server(ErrorReply {
            code: ErrorCode::Unsupported,
            message: "Update it there.".into(),
        });
        assert_eq!(pairing_failure(&old), "Update it there.");
        let blocked = ClientError::Io(std::io::Error::from(std::io::ErrorKind::HostUnreachable));
        assert!(pairing_failure(&blocked).contains("Local Network"));
    }

    #[cfg(unix)]
    #[test]
    fn closing_then_retrying_an_accepted_link_does_not_spend_it_twice()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::test_support::{Harness, stub_boot};
        use muxy_desktop_core::boot::Work;
        use muxy_protocol::{DeviceCredential, DeviceId, ServerIdentity};
        let mut h = Harness::new(stub_boot(muxy_app_core::AppState::bootstrap()?));
        let path = h.profile.path().join("settings.toml");
        let tokens = path.with_file_name("paired-servers.toml");
        let i = PairingInvite {
            hosts: vec!["studio.local".into()],
            port: 7419,
            fingerprint: [171; 32],
            secret: [1; 16],
        };
        let pair = || crate::launch::opened(&[i.to_link()]);
        h.send(pair());
        let s = &mut h.desktop.model;
        let f = s.editor().ok_or("missing form")?;
        f.fields[1].text = "x".repeat(257);
        assert!(
            Request::new(s.windows[&Win::Main].server_form.as_ref().ok_or("form")?, s).is_err()
        );
        h.send(pair());
        let s = &h.desktop.model;
        let request = Request::new(s.windows[&Win::Main].server_form.as_ref().ok_or("form")?, s)?;
        h.send(Msg::Remote(Action::Cancel));
        let credential = DeviceCredential {
            device: DeviceId::new(),
            token: [3; 32],
        };
        let p = Paired {
            credential,
            server: ServerIdentity::new(),
            name: "Studio".into(),
        };
        std::fs::write(&path, "[broken")?;
        h.send(Msg::Remote(Action::Paired(Box::new(request), Ok(p))));
        assert!(h.desktop.model.settings.servers.is_empty());
        std::fs::write(&path, "")?;
        h.send(pair());
        h.send(Msg::Remote(Action::Save));
        let id = h.desktop.model.settings.servers[0].id;
        assert_eq!(
            PairingTokens::load(&tokens)?.token(id),
            Some(credential.token)
        );
        assert!(
            h.take_work(id)
                .iter()
                .any(|(_, w)| matches!(w, Work::Connect))
        );
        h.send(Msg::Remote(Action::Edit(Some(id))));
        h.desktop.model.editor().ok_or("form")?.fields[0].text = "New".into();
        h.send(Msg::Remote(Action::Save));
        assert_eq!(
            h.desktop
                .model
                .settings
                .server(id)
                .ok_or("missing server")?
                .name,
            "New"
        );
        assert_eq!(
            PairingTokens::load(&tokens)?.token(id),
            Some(credential.token)
        );
        Ok(())
    }
}
