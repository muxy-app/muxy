use super::{
    Action, Dialog, Effect, Effects, Job, Msg, Runner, S, ServerCmd, ServerId, Win, ssh, tr,
};
use crate::state::{Then, projects::Prompt, transact};
use Action::{Batch, Forget, Group, Move, Saved};
impl S {
    pub(crate) fn remote_ids(&self, popup: bool) -> Vec<ServerId> {
        let query = if popup {
            String::new()
        } else {
            self.preferences.filter.text.to_lowercase()
        };
        self.known_servers()
            .into_iter()
            .filter(|&id| {
                self.settings.server(id).is_some_and(|e| {
                    let terms = format!(
                        "{} {} {}",
                        e.name,
                        e.destination(),
                        e.group.as_deref().unwrap_or_default()
                    )
                    .to_lowercase();
                    query.split_whitespace().all(|word| terms.contains(word))
                })
            })
            .collect()
    }
    pub(in crate::state) fn prune_selection(&mut self) {
        let ids = self.remote_ids(false);
        self.sidebar.selection.retain(|id| ids.contains(id));
    }
    pub(crate) fn tick(&mut self, id: Option<ServerId>, range: bool) {
        let shown = self.remote_ids(false);
        let selected = &mut self.sidebar.selection;
        let pos = |target| shown.iter().position(|&id| Some(id) == target);
        if let (true, Some(a), Some(b)) = (range, pos(self.sidebar.anchor), pos(id)) {
            for &i in &shown[a.min(b)..=a.max(b)] {
                if !selected.contains(&i) {
                    selected.push(i);
                }
            }
        } else if let Some(id) = id {
            if selected.contains(&id) {
                selected.retain(|&i| i != id);
            } else {
                selected.push(id);
            }
        } else if selected.len() == shown.len() {
            selected.clear();
        } else {
            *selected = shown;
        }
        self.sidebar.anchor = id;
    }
    pub(super) fn group_action(&mut self, a: Action, out: &mut Effects) {
        match a {
            Batch(ids, connect) => {
                let mut asked = false;
                for id in ids {
                    if connect
                        && self.servers.get(&id).is_some_and(|s| s.password_needed)
                        && std::mem::replace(&mut asked, true)
                    {
                        continue;
                    }
                    self.server_command(
                        if connect {
                            ServerCmd::Connect(id)
                        } else {
                            ServerCmd::Disconnect(id)
                        },
                        out,
                    );
                }
            }
            Group(ids, None) => {
                self.ask(Win::Main, Prompt::Group(ids));
            }
            Group(ids, Some(name)) => {
                let d = Dialog::confirm(
                    tr!("Delete Group?"),
                    tr!("Delete “%@”? Its servers will not be removed.", name),
                    tr!("Delete"),
                    tr!("Cancel"),
                );
                self.confirm(
                    Win::Main,
                    d,
                    Effect::Manage(Job::List(ids, Some(String::new()))),
                );
            }
            Move(ids, name) => out.push(Effect::Manage(Job::List(ids, Some(name)))),
            Forget(ids) => {
                let (title, body) = if let [id] = ids.as_slice()
                    && let Some(e) = self.settings.server(*id)
                {
                    (
                        tr!("Forget %@?", e.name.as_str()),
                        tr!(
                            "Its projects and layouts leave this app; nothing on the server changes."
                        ),
                    )
                } else {
                    (
                        tr!("Forget %lld Servers?", ids.len()),
                        tr!(
                            "Their projects and layouts leave this app; nothing on the servers changes."
                        ),
                    )
                };
                self.confirm(
                    Win::Main,
                    Dialog::confirm(title, body, tr!("Forget"), tr!("Cancel")),
                    Effect::Manage(Job::List(ids, None)),
                );
            }
            Saved(entries, ids) => {
                self.refresh_servers(entries, None, out);
                self.prune_selection();
                if !ids.is_empty() {
                    transact(out, Then::Changed, move |s| {
                        ids.iter().try_for_each(|&id| s.forget_server(id))
                    });
                }
            }
            _ => {}
        }
    }
}
impl Runner {
    pub(super) fn write_group(&self, s: &S, mut ids: Vec<ServerId>, group: Option<String>) -> Msg {
        use muxy_app_core::settings::PairingTokens;
        let mut settings = s.settings.clone();
        let path = self.state_path.with_file_name("settings.toml");
        let result = if let Some(group) = group {
            let r = settings.set_servers_group(&ids, ssh::group_name(&group).as_deref(), &path);
            ids.clear();
            r
        } else {
            let tokens = path.with_file_name("paired-servers.toml");
            let paired = ids
                .iter()
                .any(|&id| settings.server(id).is_some_and(|e| e.paired.is_some()));
            if paired {
                PairingTokens::load(&tokens).and_then(|saved| {
                    PairingTokens::remove(&tokens, &ids)?;
                    settings.remove_servers(&ids, &path).inspect_err(|_| {
                        for &id in &ids {
                            if let Some(t) = saved.token(id) {
                                let _ = PairingTokens::set(&tokens, id, &t);
                            }
                        }
                    })
                })
            } else {
                settings.remove_servers(&ids, &path)
            }
        };
        match result {
            Ok(()) => Msg::Remote(Saved(settings.servers, ids)),
            Err(e) => Msg::EditFailed(crate::state::EditError::Change(e.to_string())),
        }
    }
}
