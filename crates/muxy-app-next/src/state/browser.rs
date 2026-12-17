use super::{EditError, Effect, Effects, PaneId, ProjectId, S, Then, Win, socket::Call};
use muxy_app_core::browser::{
    self, BrowserPane,
    automation::{Args, flag, optional_string, string},
};
use polybrowser::{Profile, ProfileManager};
use serde_json::{Value, json};

#[cfg_attr(
    windows,
    allow(dead_code, reason = "Windows restores browser placeholders only")
)]
#[derive(Default)]
pub(crate) struct Info {
    pub(crate) title: String,
    pub(crate) icon: Option<rune::Pixels>,
    pub(super) history: [bool; 2],
    pub(super) focus: bool,
    pub(super) child: bool,
}

impl S {
    pub(crate) fn browser_title(&self, id: PaneId) -> Option<&str> {
        browser::display_title(
            self.browsers.get(&id).map_or("", |i| &i.title),
            self.state.browser(id)?.url.as_deref(),
        )
    }

    pub(super) fn profiles(&self) -> polybrowser::Result<ProfileManager> {
        ProfileManager::open_at(self.settings_path.with_file_name("browser"))
    }

    pub(super) fn profile(&self, name: Option<&str>) -> Result<Profile, String> {
        let profiles = self.profiles().map_err(|e| e.to_string())?;
        let get = |s: &str| profiles.get(s.parse().ok()?).ok();
        if let Some(name) = name.filter(|s| !s.is_empty()) {
            return get(name)
                .or_else(|| profiles.find(name).ok()?)
                .ok_or_else(|| format!("no browser profile named '{name}'"));
        }
        get(&self.settings.browser.default_profile)
            .map_or_else(|| profiles.get_or_create("Default"), Ok)
            .map_err(|e| e.to_string())
    }

    fn shown_browser_anchor(&self, project: ProjectId) -> Option<PaneId> {
        if self.state.current_project_id() == Some(project) {
            return self.active(Win::Main);
        }
        let tab = self.state.window().selected_tab.get(&project)?;
        let tab = self
            .state
            .project(project)?
            .tabs
            .iter()
            .find(|t| t.id == *tab)?;
        self.state
            .shown_pane(tab)
            .or_else(|| tab.layout.leaves().first().copied())
    }

    pub(super) fn browser_tab(&self, url: Option<String>, out: &mut Effects) {
        if let Some(project) = self.state.current_project_id() {
            match self.profile(None) {
                Ok(p) => {
                    let pane = BrowserPane::new(
                        url.clone().or_else(|| self.settings.browser.home_url()),
                        Some(p.id().to_string()),
                    );
                    out.push(Effect::edit(move |state| {
                        let (_, id) = state.open_browser(project, pane, true)?;
                        Ok(Then::Browser(id, url.is_none(), false))
                    }));
                }
                Err(e) => out.push(super::Msg::EditFailed(EditError::Change(e)).dispatch()),
            }
        }
    }

    fn browser_list(&self, target: Option<ProjectId>) -> Value {
        let mut tabs = Vec::new();
        for p in self
            .state
            .projects()
            .iter()
            .filter(|p| target.is_none_or(|t| t == p.id))
        {
            for pane in p.tabs.iter().flat_map(|t| &t.panes) {
                let id = pane.id;
                if let Some(b) = self.state.browser(id) {
                    let profile = self
                        .profile(b.profile.as_deref())
                        .or_else(|_| self.profile(None))
                        .map(|p| p.name().to_owned())
                        .unwrap_or_default();
                    tabs.push(json!({"tabId":id.to_string(),"title":self.browser_title(id).unwrap_or_default(),"url":b.url.as_deref().unwrap_or_default(),"profile":profile,"active":self.shown_browser_anchor(p.id)==Some(id)}));
                }
            }
        }
        tabs.into()
    }

    pub(super) fn browser_request(&self, call: Call, out: &mut Effects) {
        let verb = call.request.verb.trim_start_matches("browser.");
        if !self.browser_enabled() {
            let result = if verb == "list" {
                Ok(json!([]))
            } else {
                Err("the built-in browser is disabled".into())
            };
            return out.push(Effect::Reply(call, result));
        }
        match self.browser_op(verb, &call.request.args) {
            #[cfg(not(windows))]
            Ok(Op::Page(id)) => out.push(Effect::PageCall(id, call)),
            Ok(Op::List(target)) => out.push(Effect::Reply(call, Ok(self.browser_list(target)))),
            Ok(Op::Edit(edit)) => out.push(Effect::edit(move |s| match edit(s) {
                Ok(id) => Ok(Then::BrowserReply(call, id)),
                Err(e) => Err(EditError::Show(call, e.to_string())),
            })),
            Err(e) => out.push(Effect::Reply(call, Err(e))),
        }
    }

    fn browser_op(&self, verb: &str, args: &Args) -> Result<Op, String> {
        let url = |input: &str| {
            self.settings
                .browser
                .resolve(input)
                .ok_or_else(|| "invalid url".to_owned())
        };
        if matches!(verb, "open" | "list") {
            let (project, worktree) = (
                optional_string(args, "project"),
                optional_string(args, "worktree"),
            );
            let select = project.is_none() && worktree.is_none();
            if verb == "list" && select {
                return Ok(Op::List(None));
            }
            let project = browser::resolve_target(&self.state, project, worktree)?;
            if verb == "list" {
                return Ok(Op::List(Some(project)));
            }
            if self
                .state
                .project(project)
                .is_none_or(|p| p.status() == muxy_app_core::ProjectStatus::Missing)
            {
                return Err("project is missing".into());
            }
            let profile = self.profile(optional_string(args, "profile"))?;
            let address = optional_string(args, "url")
                .map(url)
                .transpose()?
                .or_else(|| self.settings.browser.home_url());
            let pane = BrowserPane::new(address, Some(profile.id().to_string()));
            let anchor = self.shown_browser_anchor(project).filter(|&p| {
                flag(args, "split")
                    && !self
                        .state
                        .pane_window(p)
                        .and_then(|w| self.state.tab_window(w))
                        .is_some_and(|(_, _, w)| w.is_floating())
            });
            return Ok(Op::Edit(Box::new(move |s| match anchor {
                Some(p) => s.split_browser(p, pane, select),
                None => s.open_browser(project, pane, select).map(|(_, id)| id),
            })));
        }
        let tab = string(args, "tabId")?;
        let id = self
            .state
            .browser_pane(tab)
            .ok_or_else(|| format!("browser tab not found {tab}"))?;
        match verb {
            "close" => Ok(Op::Edit(Box::new(move |s| s.close_pane(id).map(|()| id)))),
            "navigate" => {
                let url = url(string(args, "url")?)?;
                Ok(Op::Edit(Box::new(move |s| {
                    s.set_browser_url(id, Some(url)).map(|_| id)
                })))
            }
            #[cfg(not(windows))]
            _ => Ok(Op::Page(id)),
            #[cfg(windows)]
            _ => Err("the built-in browser is disabled".into()),
        }
    }
}

type Edit =
    Box<dyn FnOnce(&mut muxy_app_core::AppState) -> Result<PaneId, muxy_app_core::AppError>>;
enum Op {
    #[cfg(not(windows))]
    Page(PaneId),
    List(Option<ProjectId>),
    Edit(Edit),
}
