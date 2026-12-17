use super::{
    Action, Dialog, Effect, Effects, Job, Msg, Runner, S, ServerCmd, ServerEntry, ServerId, Win,
    ssh, tr,
};
use crate::state::projects::Prompt;
use Action::{Batch, Forget, Group, Listed, Move};
impl S {
    pub(crate) fn members<'a>(
        &'a self,
        group: Option<&'a str>,
    ) -> impl Iterator<Item = &'a ServerEntry> {
        self.settings
            .servers
            .iter()
            .filter(move |e| e.group.as_deref() == group)
    }
    pub(crate) fn listed(&self, popup: bool) -> Vec<&ServerEntry> {
        let query = if popup {
            String::new()
        } else {
            self.preferences.filter.text.to_lowercase()
        };
        let groups = self.settings.server_groups();
        let mut entries = Vec::new();
        for group in groups.into_iter().map(Some).chain([None]) {
            entries.extend(self.members(group).filter(|e| {
                if query.is_empty() {
                    return true;
                }
                let fields = [e.name.as_str(), e.destination(), group.unwrap_or_default()];
                let terms = fields.join(" ").to_lowercase();
                query.split_whitespace().all(|word| terms.contains(word))
            }));
        }
        entries
    }
    pub(crate) fn remote_ids(&self, popup: bool) -> Vec<ServerId> {
        self.listed(popup).iter().map(|e| e.id).collect()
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
            Batch(ids, cmd) => {
                let mut asked = false;
                for id in ids {
                    if !matches!(cmd(id), ServerCmd::Disconnect(_))
                        && self.servers.get(&id).is_some_and(|s| s.password_needed)
                        && std::mem::replace(&mut asked, true)
                    {
                        continue;
                    }
                    self.server_command(cmd(id), out);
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
            _ => {}
        }
    }
}
impl Runner {
    pub(super) fn write_group(&self, s: &S, ids: Vec<ServerId>, group: Option<&str>) -> Msg {
        use muxy_app_core::settings::PairingTokens;
        let mut settings = s.settings.clone();
        let path = self.state_path.with_file_name("settings.toml");
        let result = if let Some(group) = group {
            settings.set_servers_group(&ids, ssh::group_name(group).as_deref(), &path)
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
        let forgotten = if group.is_none() { ids } else { vec![] };
        match result {
            Ok(()) => Msg::Remote(Listed(settings.servers, None, forgotten)),
            Err(e) => Msg::EditFailed(crate::state::EditError::Change(e.to_string())),
        }
    }
}
