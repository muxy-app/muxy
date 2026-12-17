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
        let filter = &self.preferences.filter.text;
        let query = if popup { "" } else { filter.as_str() }.to_lowercase();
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
            if let Some(i) = selected.iter().position(|&i| i == id) {
                selected.remove(i);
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
        let change = |ids, group| Effect::Manage(Job::List(ids, group));
        match a {
            Batch(ids, cmd) => {
                let mut asked = false;
                for id in ids {
                    let command = cmd(id);
                    if !matches!(command, ServerCmd::Disconnect(_))
                        && self.servers.get(&id).is_some_and(|s| s.password_needed)
                        && std::mem::replace(&mut asked, true)
                    {
                        continue;
                    }
                    self.server_command(command, out);
                }
            }
            Group(ids, None) => {
                self.ask(Win::Main, Prompt::Group(ids));
            }
            Group(ids, Some(name)) => {
                let body = tr!("Delete “%@”? Its servers will not be removed.", name);
                let dialog =
                    Dialog::confirm(tr!("Delete Group?"), body, tr!("Delete"), tr!("Cancel"));
                self.confirm(Win::Main, dialog, change(ids, Some(String::new())));
            }
            Move(ids, name) => out.push(change(ids, Some(name))),
            Forget(ids) => {
                let single = ids
                    .first()
                    .filter(|_| ids.len() == 1)
                    .and_then(|&id| self.settings.server(id));
                let title = match single {
                    Some(e) => tr!("Forget %@?", e.name.as_str()),
                    None => tr!("Forget %lld Servers?", ids.len()),
                };
                let body = if single.is_some() {
                    tr!("Its projects and layouts leave this app; nothing on the server changes.")
                } else {
                    tr!(
                        "Their projects and layouts leave this app; nothing on the servers changes."
                    )
                };
                let dialog = Dialog::confirm(title, body, tr!("Forget"), tr!("Cancel"));
                self.confirm(Win::Main, dialog, change(ids, None));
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
