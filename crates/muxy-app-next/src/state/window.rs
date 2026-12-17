#[cfg(target_os = "macos")]
pub(crate) mod frame;

use std::collections::VecDeque;

use muxy_app_core::settings::CloseBehavior;
use muxy_app_core::{PaneId, ProjectStatus, ServerId, Tab, TabId, TabWindowId};
use muxy_desktop_core::boot::CloseCheckId;
use muxy_protocol::{SessionId, SessionStatus};
use muxy_ui_next::DialogState;

use super::messages::{Changed, Effect, Msg, WindowCmd};
use super::{Effects, S};
use crate::desktop::{Desktop, dispatch};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Win {
    Main,
    Tab(TabWindowId),
    Quick,
}

impl Win {
    pub(super) fn activate(self, tx: &mut rune::Tx) {
        if self != Win::key(tx.window_key()) {
            match self {
                Win::Tab(id) => tx.focus_window(id.to_string()),
                Win::Main => tx.focus_window(crate::desktop::MAIN),
                Win::Quick => tx.focus_window("quick"),
            }
        }
    }

    pub(crate) fn key(key: Option<&str>) -> Self {
        if key == Some("quick") {
            return Self::Quick;
        }
        key.and_then(|key| key.parse().ok())
            .map_or(Self::Main, Self::Tab)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct DialogId(pub(super) u64);

pub(super) struct CloseRequest {
    pub window: Win,
    pub tabs: Vec<TabId>,
    pub panes: Vec<PaneId>,
    pub whole_tab: bool,
    pub ending: Vec<(PaneId, ServerId, SessionId)>,
    pub checking: usize,
    pub check: Option<CloseCheckId>,
    pub dialog: Option<DialogId>,
    pub behavior: CloseBehavior,
    pub restart: Option<bool>,
}

#[derive(Default)]
pub(crate) struct WindowUi {
    #[cfg(target_os = "macos")]
    frame: frame::Frame,
    pub(crate) screen: [f32; 4],
    pub(crate) zones: std::collections::HashMap<crate::view::move_drag::Zone, [f32; 4]>,
    pub(crate) previous_tab: Option<TabId>,
    pub(crate) hovered_pane: Option<PaneId>,
    pub(crate) settle_pane: Option<PaneId>,
    pub(super) shown_tab: Option<TabId>,
    pub(crate) tab_drag: Option<(TabId, f32)>,
    pub(crate) settle_tab: Option<TabId>,
    pub(crate) animate_tabs: bool,
    pub(crate) animate_split: Option<TabId>,
    pub(crate) terminal: crate::terminal::WindowStyle,
    pub(crate) menu_tab: Option<TabId>,
    pub(crate) tab_menu: muxy_ui_next::MenuState,
    pub(crate) pane_menu: muxy_ui_next::MenuState,
    pub(crate) pane_context: Option<(PaneId, Option<isize>)>,
    pub(super) native: Option<Box<super::native_modal::NativeModal>>,
    pub(super) modal_picker: muxy_ui_next::PickerState,
    pub(crate) tab_dialog: DialogState<Desktop>,
    pub(super) presented_tab: Option<DialogId>,
    pub(super) git: Box<super::git::Form>,
    pub(super) server_form: Option<Box<super::remotes::Form>>,
    pub(crate) route: DialogState<Desktop>,
    pub(crate) apps: muxy_ui_next::MenuState,
    pub(super) parent: Option<(rune::WindowHandle, rune::AppHandle<Desktop>)>,
    pub(crate) popup: Option<rune::PopupMenuRequest>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) native_covered: bool,
    pub(crate) server_popup: Option<ServerId>,
    pub(crate) folder_menus: [muxy_ui_next::MenuState; 2],
    pub(super) next_dialog: u64,
    pub(super) prompts: VecDeque<(DialogId, super::projects::Prompt)>,
    pub(super) loading_logo: u64,
    pub(super) logo: Option<Box<super::logo::Crop>>,
    pub(super) active: bool,
    pub(super) option: [bool; 2],
    pub(super) swipe: super::mouse::Swipe,
    pub(super) composition: super::input::Composition,
    focus: Target,
    pub(super) palette: super::command_palette::CommandPalette,
    pub(super) overlay: Option<Overlay>,
    pub(super) composer: Option<Composer>,
}

#[allow(dead_code, reason = "Overlay coverage is set by the workspace")]
#[derive(PartialEq)]
pub(super) enum Overlay {
    Marked,
    Unmarked,
}

#[derive(PartialEq)]
pub(super) enum Composer {
    Floating,
    Closing,
    Loose,
}

#[derive(Default)]
enum Target {
    #[default]
    Root,
    Terminal(PaneId),
}

pub(super) fn window(s: &mut S, win: Win, cmd: WindowCmd, out: &mut Effects) -> Changed {
    match cmd {
        WindowCmd::Activate(active) => {
            if win == Win::Quick {
                s.quick_focus(active, out);
            }
            let Some(ui) = s.windows.get_mut(&win) else {
                return Changed::None;
            };
            ui.active = active;
            if !active {
                ui.option = [false; 2];
                if win == Win::Main {
                    s.modifiers(rune::Mods::NONE, out);
                    s.set_peek(super::sidebar_peek::Peek::Hidden, out);
                }
            }
            if active {
                s.foreground = win;
                s.alerts.refresh();
                if let Some(l) = s.location() {
                    s.history.record(l);
                }
                out.push(Effect::ReloadTerminal);
                s.project_command(win, super::messages::ProjectCmd::Refresh, out);
                s.reconnect_waiting(out);
            }
            return Changed::Focus;
        }
        WindowCmd::Bounds(bounds) => {
            let saved = match win {
                Win::Main if s.state.window().bounds != Some(bounds) => {
                    s.state.set_window_bounds(Some(bounds))
                }
                Win::Tab(id) => s.state.set_tab_window_bounds(id, Some(bounds)),
                _ => return Changed::None,
            };
            if saved.is_ok() {
                out.push(Effect::save_soon());
            }
        }
        WindowCmd::RefreshFocus => return Changed::Focus,
        WindowCmd::Close => {
            if win == Win::Main {
                s.flush_draft(out);
            }
            s.windows.remove(&win);
            out.extend([Effect::save(), Effect::RedrawShared]);
        }
    }
    Changed::None
}

pub(super) fn sync_pane_focus(s: &mut S, changed: &Changed, out: &mut Effects) {
    if *changed != Changed::Focus {
        return;
    }
    for win in s.windows.keys().copied().collect::<Vec<_>>() {
        let active = s
            .active(win)
            .filter(|_| win != Win::Quick || s.quick.visible);
        if let Some(pane) = active.and_then(|id| s.pane_runtime.get_mut(&id)) {
            pane.completed = false;
        }
        let ui = s.windows.entry(win).or_default();
        let previous = ui.focused_pane();
        ui.focus = active
            .filter(|_| ui.active && !ui.modal())
            .map_or(Target::Root, Target::Terminal);
        let current = ui.focused_pane();
        if current != previous {
            ui.composition.cancel();
            if let Some(id) = previous {
                s.focus_input(win, id, false, out);
            }
            if let Some(id) = current {
                if s.state.is_settings_pane(id) {
                    out.push(Effect::ReloadTerminal);
                }
                out.push(Effect::Focus(win, id));
                s.reclaim_size(id, out);
                s.focus_input(win, id, true, out);
            }
        }
        if let Some(pane) = current {
            s.acknowledge_activity(pane, out);
        }
    }
}

impl WindowUi {
    pub(crate) fn modal(&self) -> bool {
        self.palette.is_open() || self.overlay.is_some() || self.hides_overlay_webviews()
    }

    pub(crate) fn focused_pane(&self) -> Option<PaneId> {
        match self.focus {
            Target::Terminal(id) => Some(id),
            Target::Root => None,
        }
    }
}

#[allow(dead_code, reason = "Workspace layers consult these coverage rules")]
impl WindowUi {
    pub(crate) fn hides_terminal_scroll(&self) -> bool {
        self.modal() || self.composer.is_some()
    }
    pub(super) fn hides_webviews(&self) -> bool {
        self.modal() || self.composer == Some(Composer::Floating)
    }
    pub(super) fn hides_overlay_webviews(&self) -> bool {
        self.native.is_some()
            || self.git.picking
            || self.server_form.is_some()
            || self.route.is_open()
            || !self.prompts.is_empty()
    }
    pub(super) fn hides_spinners(&self) -> bool {
        self.palette.is_open()
            || self.overlay == Some(Overlay::Unmarked)
            || self.composer == Some(Composer::Floating)
    }
    pub(crate) fn blocks_pane_drag(&self) -> bool {
        self.hides_webviews() || self.composer == Some(Composer::Closing)
    }
}

impl S {
    pub(crate) fn main_tab(&self) -> Option<&Tab> {
        let project = self
            .state
            .current_project()
            .filter(|p| p.status() != ProjectStatus::Missing)?;
        let id = self.state.window().selected_tab.get(&project.id)?;
        project
            .tabs
            .iter()
            .find(|tab| tab.id == *id && !tab.detached())
    }

    pub(super) fn window_title(&self) -> String {
        let project = self.state.current_project().map_or("", |p| p.name.trim());
        let tab = self.main_tab().map_or("", |t| {
            let shown = self.state.shown_pane(t);
            t.custom_title
                .as_deref()
                .or_else(|| {
                    t.displayed_pane(shown)
                        .and_then(|p| self.browser_title(p.id))
                })
                .unwrap_or_else(|| t.title(shown))
                .trim()
        });
        match (tab, project) {
            ("", "") => muxy_core::release::Channel::current().app_name().to_owned(),
            (tab, "") => tab.to_owned(),
            ("", project) => project.to_owned(),
            (tab, project) => format!("{tab} — {project}"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ServerStatus {
    Connected,
    Connecting,
    Disconnected,
    Stopping,
    Restarting,
}

impl S {
    pub(crate) fn server_status(&self, id: ServerId) -> ServerStatus {
        match self.servers.get(&id) {
            Some(s) if s.stopping => ServerStatus::Stopping,
            Some(s) if s.restarting.is_some() => ServerStatus::Restarting,
            Some(s) if s.ready() => ServerStatus::Connected,
            Some(s) if !s.disconnected() => ServerStatus::Connecting,
            _ => ServerStatus::Disconnected,
        }
    }

    pub(crate) fn session_status(&self, id: PaneId) -> SessionStatus {
        if let Some(pane) = self.pane_runtime.get(&id) {
            if pane.retained {
                return SessionStatus::Ended;
            }
            if pane.live().is_some() {
                return SessionStatus::Live;
            }
        }
        let Some((server, _)) = self.state.pane_session(id) else {
            return SessionStatus::Starting;
        };
        let Some(server) = self.servers.get(&server).filter(|s| s.ready()) else {
            return SessionStatus::Unavailable;
        };
        if self.pending.contains_key(&id) || server.catalog.restore.is_some() {
            return SessionStatus::Starting;
        }
        SessionStatus::Live
    }
}

pub(crate) fn parent(
    win: Win,
    app: Option<rune::AppHandle<Desktop>>,
) -> impl FnMut(&rune::WindowHandle) + Send {
    move |handle| {
        if let Some(app) = &app
            && cfg!(target_os = "macos")
            && !rune::is_headless()
        {
            let parent = (handle.clone(), app.clone());
            app.update(move |d, tx| {
                if let Some(ui) = d.model.windows.get_mut(&win) {
                    ui.parent = Some(parent);
                    dispatch(d, Msg::Window(win, WindowCmd::RefreshFocus), tx);
                }
            });
        }
    }
}
