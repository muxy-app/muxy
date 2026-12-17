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
    fn workspace_control(&self, v: &str, a: &Value, out: &mut Effects) -> ResultView {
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
            _ => return Err(format!("unsupported extension API: {v}")),
        }
        Ok(Value::Null)
    }
}
