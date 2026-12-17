use super::{Effect, Effects, ResultView, S, Value, Win, json};
use crate::{
    commands::{self, Command, Palette},
    state::{Then, transact},
};
use muxy_app_core::{extensions::api, settings::InterfaceSize};
use muxy_core::shortcuts::ShortcutId as Id;

fn builtin() -> impl Iterator<Item = Command> {
    commands::all().filter(|cmd| {
        cmd.palette != Palette::Hidden
            && !cmd.id().starts_with("browser")
            && !matches!(
                cmd.shortcut,
                Some(
                    Id::Quit
                        | Id::EndAllSessionsAndQuit
                        | Id::InstallCommandLineTool
                        | Id::HideApp
                        | Id::HideOthers
                        | Id::ShowAll
                        | Id::ToggleFullScreen
                        | Id::Minimize
                        | Id::Zoom
                )
            )
    })
}
impl S {
    fn preference_values(&self) -> Value {
        let a = &self.settings.appearance;

        let size = match a.interface_size {
            InterfaceSize::Regular => "regular",
            InterfaceSize::Large => "large",
            InterfaceSize::ExtraLarge => "extraLarge",
            InterfaceSize::Huge => "huge",
        };
        json!({"theme.light":a.light_theme,"theme.dark":a.dark_theme,"interfaceSize":size,"sidebar":a.sidebar_expanded,"statusBar":a.status_bar_visible,"paneHeaders":a.pane_headers,"tips":a.tips_visible,"confirmProcess":self.settings.window.confirm_running_process,"terminal.fontSize":self.terminal.font_size,"terminal.fontFamily":self.terminal.font_families.first()})
    }
    fn extension_preference(&mut self, verb: &str, args: &Value, out: &mut Effects) -> ResultView {
        if verb == "preferences.get" {
            return Ok(self.preference_values());
        }
        let themes = muxy_ui_next::theme::THEMES
            .iter()
            .map(|&(n, _)| n)
            .chain(self.themes.keys().map(String::as_str));
        if verb == "preferences.themes" {
            return Ok(Value::Array(
                themes.map(|name| json!({"name":name})).collect(),
            ));
        }
        let key = api::text(args, "key")?;
        let value = &args["value"];
        let flag = || {
            value
                .as_bool()
                .map(|x| x.to_string())
                .ok_or_else(|| format!("{key} must be true or false"))
        };
        let (id, v) = match key {
            "tips" => ("tips", flag()?),
            "sidebar" => ("sidebar", flag()?),
            "statusBar" => ("status-bar", flag()?),
            "paneHeaders" => ("pane-headers", flag()?),
            "confirmProcess" => ("confirm-process", flag()?),
            "theme.dark" | "theme.light" => {
                let name = api::text(args, "value")?;
                if !themes.into_iter().any(|t| t == name) {
                    return Err(format!("unknown theme '{name}'"));
                }
                (
                    if key == "theme.dark" {
                        "dark-theme"
                    } else {
                        "light-theme"
                    },
                    name.to_owned(),
                )
            }
            "interfaceSize" => (
                "interface-size",
                match api::text(args, "value")? {
                    "extraLarge" => "extra_large",
                    n @ ("regular" | "large" | "huge") => n,
                    other => return Err(format!("invalid interface size '{other}'")),
                }
                .to_owned(),
            ),
            "terminal.fontSize" => (
                "font-size",
                value
                    .as_f64()
                    .filter(|v| (6.0..=48.0).contains(v))
                    .ok_or("invalid font size")?
                    .to_string(),
            ),
            "terminal.fontFamily" => ("font-family", api::text(args, "value")?.into()),
            _ => return Err(format!("unknown preference '{key}'")),
        };
        self.preference(id, v, out);
        Ok(Value::Null)
    }
    pub(super) fn app_control(&mut self, v: &str, a: &Value, out: &mut Effects) -> ResultView {
        let appearance = &self.settings.appearance;
        let visible = |current: bool| a["visible"].as_bool().is_none_or(|x| x != current);
        let mut shortcut = |id| {
            if let Some(c) = commands::all().find(|c| c.shortcut == Some(id)) {
                out.push(c.message(Win::Main).dispatch());
            }
        };
        match v {
            "preferences.get" | "preferences.themes" | "preferences.set" => {
                return self.extension_preference(v, a, out);
            }
            "ui.setSidebar" => {
                if visible(appearance.sidebar_expanded) {
                    shortcut(Id::ToggleSidebar);
                }
            }
            "ui.setAgentsPanel" => {
                if visible(appearance.agents_panel_visible) {
                    shortcut(Id::ToggleAgentsPanel);
                }
            }
            "ui.setAgentSessions" => {
                if visible(appearance.agent_sessions_visible) {
                    shortcut(Id::ToggleAgentSessions);
                }
            }
            "ui.toggleFloats" => shortcut(Id::ToggleFloatingTerminals),
            "ui.openSettings" => self.open_settings(None, out),
            "ui.openCommandPalette" => shortcut(Id::ToggleCommandPalette),
            "ui.back" => shortcut(Id::NavigateBack),
            "ui.forward" => shortcut(Id::NavigateForward),
            "clipboard.writeText" => out.push(Effect::Copy(api::text(a, "text")?.to_owned())),
            "commands.list" => {
                let commands=builtin().map(|c|json!({"id":c.id(),"kind":"app","title":c.title(),"enabled":c.available(self,Win::Main),"shortcut":c.shortcut.and_then(|id|self.settings.keymap.chord(id)).map(ToString::to_string)}));
                let custom=self.settings.commands.iter().map(|c|json!({"id":c.shortcut_id(),"kind":"custom","title":c.name,"enabled":self.custom_command_project().is_some()}));
                return Ok(Value::Array(commands.chain(custom).collect()));
            }
            "commands.run" => {
                let key = api::text(a, "id")?;
                if let Some(id) = key.strip_prefix("command.") {
                    let c = self
                        .settings
                        .commands
                        .iter()
                        .find(|c| c.id == id)
                        .ok_or_else(|| format!("command not found {key}"))?;
                    if a["command"].as_str() != Some(&c.command) {
                        return Err("command changed".into());
                    }
                    self.custom_command(Win::Main, id, out);
                } else {
                    let command = builtin()
                        .find(|c| c.id() == key)
                        .ok_or_else(|| format!("command not found {key}"))?;
                    if !command.available(self, Win::Main) {
                        return Err(format!("command {key} is not available now"));
                    }
                    out.push(command.message(Win::Main).dispatch());
                }
            }
            _ => return self.workspace_control(v, a, out),
        }
        Ok(Value::Null)
    }
    fn workspace_control(&mut self, v: &str, a: &Value, out: &mut Effects) -> ResultView {
        match v {
            "workspaces.list" => {
                return Ok(Value::Array(
                    self.state
                        .workspaces()
                        .iter()
                        .map(|w| json!({"id":w.id,"name":w.name}))
                        .collect(),
                ));
            }
            "workspaces.create" => {
                let name = api::text(a, "name")?.to_owned();
                transact(out, Then::Changed, move |s| {
                    s.create_workspace(&name).map(drop)
                });
            }
            "workspaces.rename" | "workspaces.switch" | "workspaces.delete" => {
                let key = api::text(a, "identifier")?;
                let id = self
                    .state
                    .workspaces()
                    .iter()
                    .find(|w| w.name == key || w.id.to_string() == key)
                    .ok_or("unknown workspace")?
                    .id;
                match v {
                    "workspaces.switch" => {
                        transact(out, Then::Changed, move |s| s.select_workspace(Some(id)));
                    }
                    "workspaces.delete" => {
                        transact(out, Then::Changed, move |s| s.delete_workspace(id));
                    }
                    _ => {
                        let name = api::text(a, "name")?.to_owned();
                        transact(out, Then::Changed, move |s| s.rename_workspace(id, &name));
                    }
                }
            }
            "tabs.move" => {
                let key = api::text(a, "tabId")?;
                let (p, from) = self
                    .state
                    .projects()
                    .iter()
                    .find_map(|p| Some((p, p.tabs.iter().position(|t| t.id.to_string() == key)?)))
                    .ok_or("missing tab")?;
                let project = p.id;
                let to = a["index"]
                    .as_u64()
                    .and_then(|i| usize::try_from(i).ok())
                    .filter(|&i| i < p.tabs.len())
                    .ok_or("invalid index")?;
                transact(out, Then::Changed, move |s| s.move_tab(project, from, to));
            }
            "projects.setIcon" | "projects.setColor" => {
                let key = api::text(a, "identifier")?;
                let id = self
                    .state
                    .projects()
                    .iter()
                    .find(|p| p.name == key || p.id.to_string() == key)
                    .ok_or("unknown project")?
                    .id;
                if v == "projects.setIcon" {
                    let icon = a["icon"].as_str().map(str::to_owned);
                    transact(out, Then::Changed, move |s| s.set_project_icon(id, icon));
                } else {
                    let color = api::text(a, "color")?
                        .parse()
                        .map_err(|_| "invalid color")?;
                    transact(out, Then::Changed, move |s| s.set_project_color(id, color));
                }
            }
            _ => return self.project_control(v, a, out),
        }
        Ok(Value::Null)
    }
}

use crate::state::{
    messages::{ProjectCmd, SessionCmd},
    moves::{Destination, Moving},
    tabs::{TabCmd, TabDrop},
};
use muxy_app_core::{Direction, PaneContent, ProjectId, TabPlace, TabSide, settings::ProjectOrder};

fn direction(value: &Value) -> Result<Direction, String> {
    match value.as_str().unwrap_or("right") {
        "right" => Ok(Direction::Right),
        "left" => Ok(Direction::Left),
        "up" => Ok(Direction::Up),
        "down" => Ok(Direction::Down),
        d => Err(format!("invalid direction '{d}'")),
    }
}
impl S {
    pub(super) fn extension_new_tab(&self, args: &Value, call: super::Call, out: &mut Effects) {
        let near = if let Some(anchor) = args["beside"].as_str() {
            let Some(id) = self
                .state
                .projects()
                .iter()
                .flat_map(|p| &p.tabs)
                .find(|t| t.id.to_string() == anchor)
                .map(|t| t.id)
            else {
                return call.reply(Err(format!("tab not found {anchor}")));
            };
            let side = match args["side"].as_str() {
                None | Some("right") => TabSide::Right,
                Some("left") => TabSide::Left,
                Some(side) => return call.reply(Err(format!("invalid side '{side}'"))),
            };
            Some((id, side))
        } else {
            None
        };
        let project = near
            .and_then(|(id, _)| {
                self.state
                    .projects()
                    .iter()
                    .find(|p| p.tabs.iter().any(|t| t.id == id))
                    .map(|p| p.id)
            })
            .or_else(|| self.state.current_project_id());
        let Some(project) = project else {
            return call.reply(Err("no active project".into()));
        };
        out.push(Effect::edit(move |state| {
            let tab = match near {
                Some((anchor, side)) => state.open_terminal_tab_adjacent(project, anchor, side),
                None => state.open_terminal_tab(project),
            };
            match tab {
                Ok(id) => {
                    if let Some(pane) = state.window().active_pane {
                        state.plan_creation(pane, None, None);
                    }
                    state.reveal_current_project();
                    Ok(Then::ExtensionTab(call, id))
                }
                Err(e) => Err(crate::state::EditError::Show(call, e.to_string())),
            }
        }));
    }

    pub(super) fn extension_tabs(&self, project: Option<ProjectId>) -> Value {
        let Some(p) = project.and_then(|id| self.state.project(id)) else {
            return json!([]);
        };
        Value::Array(p.tabs.iter().enumerate().map(|(index,t)|{
            let shown=self.state.shown_pane(t);
            let kind=match t.displayed_pane(shown).map(|p|&p.content){
                Some(PaneContent::Webview(_))=>"extensionWebView",
                Some(PaneContent::Browser(_))=>"browser",
                _=>"terminal"
            };
            json!({"index":index,"id":t.id,"kind":kind,"title":t.title(shown),"isActive":self.state.window().selected_tab.get(&p.id)==Some(&t.id),"isPinned":t.pinned,"color":t.color.as_ref().map(muxy_app_core::Color::as_str),"customTitle":t.custom_title,"isDetached":t.detached(),"paneIDs":t.panes.iter().map(|p|p.id).collect::<Vec<_>>()})
        }).collect())
    }

    pub(super) fn extension_pane(
        &mut self,
        verb: &str,
        args: &Value,
        out: &mut Effects,
    ) -> ResultView {
        let id = api::text(args, "paneID")?
            .parse()
            .map_err(|_| "invalid pane")?;
        let project = self.state.pane_project(id).ok_or("pane not found")?.id;
        let command = match verb {
            "panes.focus" => TabCmd::Focus(id),
            "panes.zoom" => {
                let zoomed = self
                    .state
                    .placed_pane(id)
                    .and_then(|placed| placed.tab)
                    .is_some_and(|t| t.zoomed == Some(id));
                if args["zoomed"].as_bool() == Some(zoomed) {
                    return Ok(Value::Null);
                }
                TabCmd::Zoom(id)
            }
            "panes.equalize" => TabCmd::Equalize(id),
            "panes.split" => TabCmd::Split(id, direction(&args["direction"])?),
            "panes.float" => TabCmd::Float(crate::state::floating::Action::Float(id)),
            "panes.moveToWindow" => TabCmd::Drop(Moving::Pane(id), Destination::Window(None)),
            "panes.moveToTab" => {
                let destination = if let Some(key) = args["destination"].as_str() {
                    self.state
                        .projects()
                        .iter()
                        .find(|p| p.id.to_string() == key || p.name == key)
                        .ok_or("unknown destination")?
                        .id
                } else {
                    project
                };
                Moving::Pane(id).to(TabPlace::end(destination))
            }
            "panes.rename" => {
                let title = api::text(args, "title")?.to_owned();
                transact(out, Then::Changed, move |s| s.set_pane_title(id, title));
                return Ok(Value::Null);
            }
            "panes.readScreen" => {
                let lines = usize::try_from(args["lines"].as_u64().unwrap_or(50))
                    .unwrap_or(500)
                    .clamp(1, 500);
                let grid = self
                    .pane_runtime
                    .get(&id)
                    .and_then(|r| r.grid())
                    .ok_or("pane not ready")?;
                let mut rows: Vec<_> = (0..grid.history.len() + grid.rows.len())
                    .rev()
                    .filter_map(|i| grid.content_row(i))
                    .map(|row| {
                        row.iter()
                            .map(|run| run.text.as_str())
                            .collect::<String>()
                            .trim_end()
                            .to_owned()
                    })
                    .skip_while(String::is_empty)
                    .take(lines)
                    .collect();
                rows.reverse();
                return Ok(json!(rows.join("\n")));
            }
            _ => {
                let action = match verb {
                    "panes.close" => SessionCmd::Close(id),
                    "panes.detach" => SessionCmd::Detach(id),
                    "panes.restart" => SessionCmd::Restart(id, args["proxy"] == true),
                    "panes.send" | "panes.sendKeys" => {
                        if self
                            .pane_runtime
                            .get(&id)
                            .and_then(super::super::pane_runtime::PaneRuntime::live)
                            .is_none()
                        {
                            return Err("pane not ready".into());
                        }
                        let bytes = if verb == "panes.send" {
                            api::text(args, "text")?.as_bytes().to_vec()
                        } else {
                            key_bytes(api::text(args, "key")?)?.to_vec()
                        };
                        SessionCmd::Bytes(id, bytes)
                    }
                    _ => return Err(format!("unsupported extension API: {verb}")),
                };
                self.session_command(Win::Main, action, out);
                return Ok(Value::Null);
            }
        };
        self.tab_command(Win::Main, command, out);
        Ok(Value::Null)
    }

    fn project_control(&mut self, verb: &str, args: &Value, out: &mut Effects) -> ResultView {
        match verb{
            "projects.sort"=>{
                let order=match api::text(args,"order")?{
                    "manual"=>ProjectOrder::Manual,
                    "name"=>ProjectOrder::Name,
                    "nameDescending"=>ProjectOrder::NameDescending,
                    "recentlyActive"=>ProjectOrder::RecentlyActive,
                    "dateAdded"=>ProjectOrder::DateAdded,
                    order=>return Err(format!("invalid order '{order}'"))
                };
                let old=Box::new(self.settings.appearance.clone());
                self.settings.appearance.sidebar_project_order=order;
                out.push(Effect::Appearance(old));
            }
            "projects.removed"=>return Ok(Value::Array(self.state.removed_projects().iter().enumerate().map(|(index,p)|json!({"index":index,"name":p.name,"path":p.directory,"isLocal":p.server_id.is_local()})).collect())),
            "projects.restore"=>{
                let index=args["index"].as_u64().and_then(|i|usize::try_from(i).ok()).filter(|&i|i<self.state.removed_projects().len()).ok_or("no removed project at that index")?;
                self.project_command(Win::Main,ProjectCmd::Restore(index),out);
            }
            "tabs.moveToWindow"|"tabs.dock"|"tabs.split"=>{
                let key=api::text(args,"tabId")?;
                let (p,t)=self.state.projects().iter().find_map(|p|Some((p,p.tabs.iter().find(|t|t.id.to_string()==key)?))).ok_or("unknown tab")?;
                let cmd=match verb{
                    "tabs.dock" if !t.detached()=>return Err("the tab is in the main window".into()),
                    "tabs.dock"=>Moving::Tab(t.id).to(TabPlace::end(p.id)),
                    "tabs.moveToWindow" if t.detached()=>return Err("the tab already has a window".into()),
                    "tabs.moveToWindow"=>TabCmd::Drop(Moving::Tab(t.id),Destination::Window(None)),
                    _=>{
                        let key=api::text(args,"besideId")?;
                        let beside=p.tabs.iter().find(|b|b.id!=t.id&&b.id.to_string()==key).ok_or("invalid target")?;
                        TabCmd::DropTab(t.id,TabDrop::Split(beside.id,direction(&args["edge"])?),None)
                    }
                };
                self.tab_command(Win::Main,cmd,out);
            }
            _=>return Err(format!("unsupported extension API: {verb}"))
        }
        Ok(Value::Null)
    }
}
fn key_bytes(key: &str) -> Result<&'static [u8], String> {
    Ok(match key.to_lowercase().as_str() {
        "escape" | "esc" => b"\x1b",
        "enter" | "return" => b"\r",
        "tab" => b"\t",
        "ctrl+c" | "ctrl-c" => b"\x03",
        "ctrl+d" | "ctrl-d" => b"\x04",
        "ctrl+z" | "ctrl-z" => b"\x1a",
        "backspace" => b"\x7f",
        _ => return Err(format!("unsupported key {key}")),
    })
}

type TabEdit = Box<
    dyn FnOnce(
        &mut muxy_app_core::AppState,
    ) -> Result<muxy_app_core::TabId, muxy_app_core::AppError>,
>;
impl S {
    fn extension_directory(&self, args: &Value) -> Result<Option<std::path::PathBuf>, String> {
        let Some(relative) = args["directory"].as_str() else {
            return Ok(None);
        };
        let root = self
            .state
            .current_project()
            .ok_or("no project")?
            .directory
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let path = root
            .join(relative.trim_start_matches('/'))
            .canonicalize()
            .ok()
            .filter(|p| p.starts_with(&root) && p.is_dir())
            .ok_or("directory must be an existing folder inside the worktree")?;
        Ok(Some(path))
    }
    pub(super) fn validate_extension_tab(&self, args: &Value) -> Result<(), String> {
        if args["kind"] == "browser" {
            return if self.browser_enabled() {
                Ok(())
            } else {
                Err("the built-in browser is disabled".into())
            };
        }
        self.extension_tab_edit(args).map(drop)
    }
    pub(super) fn extension_tab_edit(&self, args: &Value) -> Result<TabEdit, String> {
        let project = self
            .state
            .current_project_id()
            .ok_or("no project is open")?;
        match args["kind"].as_str() {
            Some("terminal") => {
                let directory = self.extension_directory(args)?;
                let command = args["command"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                Ok(Box::new(move |s| {
                    let tab = s.open_terminal_tab(project)?;
                    let pane = crate::state::tabs::new_pane(s)?;
                    s.plan_creation(pane, directory.as_deref(), None);
                    if let Some(command) = command {
                        s.set_startup_command(pane, &command)?;
                    }
                    s.reveal_current_project();
                    Ok(tab)
                }))
            }
            Some("browser") if self.browser_enabled() => {
                let url = match args["url"].as_str().filter(|url| !url.trim().is_empty()) {
                    Some(input) => Some(self.settings.browser.resolve(input).ok_or("invalid url")?),
                    None => self.settings.browser.home_url(),
                };
                let browser = muxy_app_core::browser::BrowserPane::new(
                    url,
                    Some(self.profile(None)?.id().to_string()),
                );
                Ok(Box::new(move |s| {
                    s.open_browser(project, browser, true).map(|p| p.0)
                }))
            }
            Some("extensionWebView") => {
                let target = &args["extension"];
                let (desc, title) = self.extension_tab_descriptor(
                    api::text(target, "id")?,
                    api::text(target, "tabType")?,
                    target["data"].clone(),
                )?;
                let singleton = target["singleton"] == true;
                Ok(Box::new(move |s| {
                    s.open_webview(project, desc, &title, singleton)
                        .map(|p| p.0)
                }))
            }
            _ => Err("invalid open tab request: unknown kind".into()),
        }
    }
}
