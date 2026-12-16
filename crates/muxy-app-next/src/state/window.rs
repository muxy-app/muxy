use std::collections::VecDeque;

use muxy_app_core::settings::CloseBehavior;
use muxy_app_core::{PaneId, ServerId, TabId, TabWindowId};
use muxy_desktop_core::boot::CloseCheckId;
use muxy_protocol::SessionId;

use super::messages::{Changed, Effect, WindowCmd};
use super::{Effects, S};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum Win {
    Main,
    Tab(TabWindowId),
    Quick,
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
pub(super) struct WindowUi {
    pub next_dialog: u64,
    pub prompts: VecDeque<(DialogId, super::projects::Prompt)>,
    pub logo: Option<(muxy_app_core::ProjectId, std::path::PathBuf)>,
    active: bool,
    focus: Target,
    pub overlay: Option<Overlay>,
    pub composer: Option<Composer>,
}

#[allow(dead_code, reason = "Overlay coverage is set by the workspace")]
#[derive(PartialEq)]
pub(super) enum Overlay {
    Marked,
    Unmarked,
}
#[allow(dead_code, reason = "Composer coverage is set by the workspace")]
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
            s.windows.entry(win).or_default().active = active;
            if active {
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
        WindowCmd::Close => {
            s.windows.remove(&win);
            out.extend([Effect::save(), Effect::RedrawShared]);
        }
    }
    Changed::None
}

pub(super) fn sync_pane_focus(s: &mut S, changed: &Changed, _: &mut Effects) {
    if *changed != Changed::Focus {
        return;
    }
    for win in s.windows.keys().copied().collect::<Vec<_>>() {
        let active = s.active(win);
        if let Some(pane) = active.and_then(|id| s.pane_runtime.get_mut(&id)) {
            pane.completed = false;
        }
        let ui = s.windows.entry(win).or_default();
        ui.focus = active
            .filter(|_| ui.active && !ui.modal())
            .map_or(Target::Root, Target::Terminal);
    }
}

impl WindowUi {
    pub(super) fn modal(&self) -> bool {
        self.overlay.is_some() || !self.prompts.is_empty()
    }

    pub(super) fn focused_pane(&self) -> Option<PaneId> {
        match self.focus {
            Target::Terminal(id) => Some(id),
            Target::Root => None,
        }
    }
}

#[allow(dead_code, reason = "Workspace layers consult these coverage rules")]
impl WindowUi {
    pub(super) fn hides_terminal_scroll(&self) -> bool {
        self.modal() || self.composer.is_some()
    }
    pub(super) fn hides_webviews(&self) -> bool {
        self.modal() || self.composer == Some(Composer::Floating)
    }
    pub(super) fn hides_overlay_webviews(&self) -> bool {
        !self.prompts.is_empty()
    }
    pub(super) fn hides_spinners(&self) -> bool {
        self.overlay == Some(Overlay::Unmarked) || self.composer == Some(Composer::Floating)
    }
    pub(super) fn blocks_pane_drag(&self) -> bool {
        self.hides_webviews() || self.composer == Some(Composer::Closing)
    }
}

impl S {
    pub(crate) fn main_tab(&self) -> Option<&muxy_app_core::Tab> {
        let project = self.state.current_project()?;
        let id = self.state.window().selected_tab.get(&project.id)?;
        project.tabs.iter().find(|tab| {
            tab.id == *id
                && !tab.detached()
                && project.status() != muxy_app_core::ProjectStatus::Missing
        })
    }

    pub(super) fn window_title(&self) -> String {
        let project = self.state.current_project().map_or("", |p| p.name.trim());
        let tab = self
            .main_tab()
            .map_or("", |t| t.title(self.state.window().active_pane).trim());
        match (tab, project) {
            ("", "") => muxy_core::release::Channel::current().app_name().to_owned(),
            (tab, "") => tab.to_owned(),
            ("", project) => project.to_owned(),
            (tab, project) => format!("{tab} — {project}"),
        }
    }
}
