use std::path::Path;

use muxy_app_core::browser::{
    api,
    automation::{Args, flag, string},
};
use muxy_app_core::settings::{Settings, TerminalSettings};
use muxy_app_core::{AppError, AppState, PaneId, ProjectId, ServerId};
use muxy_core::{shortcuts::ShortcutSettings, tr};
use muxy_desktop_core::app_socket::{self, AppSocket, Incoming};
use muxy_protocol::SessionId;
use rune::AppHandle;
use serde_json::json;

use super::messages::Opening;
use super::{EditError, Effect, Effects, Msg, Quitting, S, Then, adoption};
use crate::desktop::{Bridge, Desktop};

pub(crate) type Call = Box<Request>;
type Response = Result<serde_json::Value, String>;
pub(crate) struct Request {
    pub request: api::Request,
    pub reply: Box<dyn FnOnce(Response) + Send>,
}
impl Request {
    pub(crate) fn reply(self, result: Response) {
        (self.reply)(result);
    }
}
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("verb", &self.request.verb)
            .finish_non_exhaustive()
    }
}
pub(super) type Listener = (AppSocket, Bridge<Incoming>);
pub(crate) type Reload = Result<Box<(Settings, TerminalSettings)>, String>;

pub(super) fn listen(path: &Path, handle: AppHandle<Desktop>) -> Option<Listener> {
    match app_socket::listen(&path.with_file_name(api::SOCKET)) {
        Ok((socket, requests)) => Some((
            socket,
            Bridge::start(requests, handle, |request| {
                Msg::Request(Box::new(Request {
                    request: request.request.clone(),
                    reply: Box::new(move |result| request.reply(result)),
                }))
            }),
        )),
        Err(error) => {
            muxy_desktop_core::diagnostics::event("browser.socket", format_args!("error={error}"));
            None
        }
    }
}

pub(super) fn reload_terminal(path: &Path, model: &S) -> Option<Msg> {
    let path = path.with_file_name("terminal.toml");
    if !path.exists() {
        return None;
    }
    let loaded = TerminalSettings::load_native(&path).and_then(|terminal| {
        model.settings.validate_command_shortcuts(&terminal)?;
        Ok(terminal)
    });
    if loaded.as_ref().is_ok_and(|t| *t == model.terminal) && model.problems.configuration.is_none()
    {
        return None;
    }
    Some(Msg::Reloaded(
        None,
        loaded
            .map(|t| Box::new((model.settings.clone(), t)))
            .map_err(|e| e.to_string()),
    ))
}

pub(super) fn load(path: &Path) -> Reload {
    let (settings, terminal) = Settings::load(&path.with_file_name("settings.toml"))
        .and_then(|settings| {
            let terminal = TerminalSettings::load_native(&path.with_file_name("terminal.toml"))?;
            settings.validate_command_shortcuts(&terminal)?;
            Ok((settings, terminal))
        })
        .map_err(|error| error.to_string())?;
    validate_quick(&settings)?;
    Ok(Box::new((settings, terminal)))
}

pub(super) fn validate_quick(settings: &Settings) -> Result<(), String> {
    let quick = &settings.quick_terminal;
    if quick.enabled
        && let Some(chord) = quick
            .shortcut
            .key_combo()
            .and_then(muxy_core::quick_terminal::keys::KeyCombo::keystroke)
    {
        for shortcut in muxy_core::shortcuts::ALL {
            if shortcut
                .contexts
                .iter()
                .any(|context| settings.keymap.keys(shortcut.id, *context).contains(&chord))
            {
                return Err(tr!(
                    "The %@ shortcut conflicts with Quick Terminal",
                    shortcut.id.replace('_', " ")
                )
                .to_string());
            }
        }
    }
    Ok(())
}

enum Show {
    Keep(PaneId),
    Select(PaneId),
    Open(ProjectId, SessionId, Opening),
}

impl Show {
    fn apply(self, state: &mut AppState) -> Result<PaneId, AppError> {
        match self {
            Self::Select(pane) => {
                super::floating::reveal(state, pane)?;
                Ok(pane)
            }
            Self::Open(project, session, opening) => {
                adoption::open_tab(state, project, session, opening)
            }
            Self::Keep(pane) => Ok(pane),
        }
    }
}

impl S {
    pub(super) fn request(&mut self, incoming: Call, out: &mut Effects) {
        let verb = incoming.request.verb.as_str();
        let error = if self.quitting != Quitting::Idle {
            "Muxy is closing".into()
        } else if verb == "settings.reload" {
            return out.push(Effect::Reload(Some(incoming)));
        } else if verb == "session.show" {
            match self.show(&incoming.request.args) {
                Ok(Show::Keep(pane)) => return out.push(Effect::shown(incoming, pane)),
                Ok(show) => {
                    return out.push(Effect::edit(move |state| match show.apply(state) {
                        Ok(pane) => Ok(Then::Shown(incoming, pane)),
                        Err(error) => Err(EditError::Show(incoming, error.to_string())),
                    }));
                }
                Err(error) => error,
            }
        } else if verb.starts_with("browser.") {
            return self.browser_request(incoming, out);
        } else if verb.starts_with("extension.") {
            return self.extension_request(incoming, out);
        } else {
            format!("unknown command {verb}")
        };
        out.push(Effect::Reply(incoming, Err(error)));
    }

    fn show(&self, args: &Args) -> Result<Show, String> {
        let session = string(args, "session")?
            .parse()
            .ok()
            .and_then(SessionId::new)
            .ok_or("invalid session ID")?;
        let project = string(args, "project")?;
        let local = ServerId::local();
        let server = &self.servers[&local];
        if !server.ready() || server.catalog.restore.is_some() || server.catalog.pending {
            return Err(api::NOT_READY.into());
        }
        let background = flag(args, "background");
        if let Some(pane) = self
            .state
            .session_panes(local, session)
            .find(|&p| self.state.pane_tab(p).is_some())
        {
            return Ok(if background {
                Show::Keep(pane)
            } else {
                Show::Select(pane)
            });
        }
        let owner = self
            .state
            .projects()
            .iter()
            .find(|p| p.server_id == local && p.id.to_string() == project)
            .ok_or(api::NOT_READY)?;
        let opening = if background {
            Opening::Background
        } else {
            Opening::Selected
        };
        Ok(Show::Open(owner.id, session, opening))
    }

    pub(super) fn reloaded(&mut self, incoming: Option<Call>, loaded: Reload, out: &mut Effects) {
        let reply = match loaded {
            Ok(loaded) => {
                let (mut settings, terminal) = *loaded;
                settings.servers = std::mem::take(&mut self.settings.servers);
                let previous = self
                    .system_dark
                    .map(|dark| crate::terminal::server_colors(self, dark));
                if !settings.appearance.tips_visible {
                    self.tip_action(super::tips::Action::Dismiss, out);
                }
                let translate = settings.appearance.language != self.settings.appearance.language;
                if self.settings.quick_terminal.enabled
                    && !settings.quick_terminal.enabled
                    && self.state.quick_terminal().is_some()
                {
                    self.remove_quick(out);
                }
                let changed_quick = self.settings.quick_terminal != settings.quick_terminal;
                self.settings = settings;
                self.sync_sidebar_view();
                if translate {
                    self.apply_language();
                }
                self.set_peek(super::sidebar_peek::Peek::Hidden, out);
                self.sync_visible(out);
                for pane in self.pane_runtime.values_mut() {
                    pane.zoom = pane
                        .zoom
                        .filter(|z| z.to_bits() != terminal.font_size.to_bits());
                }
                self.terminal = terminal;
                if let Some((id, v)) = &self.preferences.drag
                    && let Some(base) = &mut self.preferences.preview
                {
                    (**base).clone_from(&self.terminal);
                    let _ = self.terminal.set_preference(id, v);
                }
                if let Some(dark) = self.system_dark
                    && (changed_quick
                        || previous != Some(crate::terminal::server_colors(self, dark)))
                {
                    self.send_colors(dark, out);
                }
                for ui in self.windows.values_mut() {
                    ui.terminal = crate::terminal::WindowStyle::default();
                }
                self.refresh_palettes();
                self.problems.configure(None);
                out.push(Effect::RefreshBindings);
                Ok(json!({"reloaded": true}))
            }
            Err(error) => {
                self.problems.configure(Some(
                    tr!("Could not reload configuration: %@", &error).into_owned(),
                ));
                Err(error)
            }
        };
        out.push(Effect::RedrawShared);
        if let Some(incoming) = incoming {
            out.push(Effect::Reply(incoming, reply));
        }
    }
}

impl Effect {
    pub(super) fn shown(incoming: Call, pane: PaneId) -> Self {
        Self::Reply(incoming, Ok(pane.to_string().into()))
    }
}
