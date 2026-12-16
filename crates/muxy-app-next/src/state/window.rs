use muxy_app_core::settings::CloseBehavior;
use muxy_app_core::{PaneId, ServerId, TabId, TabWindowId};
use muxy_desktop_core::boot::CloseCheckId;
use muxy_protocol::SessionId;

use super::S;
use super::messages::{Changed, Effect, WindowCmd};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum Win {
    Main,
    #[allow(dead_code, reason = "Secondary windows supply their own source")]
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
    pub prompt: Option<(DialogId, super::projects::Prompt)>,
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

pub(super) fn window(s: &mut S, win: Win, cmd: WindowCmd, effects: &mut Vec<Effect>) -> Changed {
    match cmd {
        WindowCmd::Activate(active) => {
            s.windows.entry(win).or_default().active = active;
            if active {
                s.project_command(win, super::messages::ProjectCmd::Refresh, effects);
                s.reconnect_waiting(effects);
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
                effects.push(Effect::save_soon());
            }
        }
        WindowCmd::Close => effects.push(s.save()),
    }
    Changed::None
}

pub(super) fn sync_pane_focus(s: &mut S, changed: &Changed, _: &mut Vec<Effect>) {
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
        self.overlay.is_some() || self.prompt.is_some()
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
        self.prompt.is_some()
    }
    pub(super) fn hides_spinners(&self) -> bool {
        self.overlay == Some(Overlay::Unmarked) || self.composer == Some(Composer::Floating)
    }
    pub(super) fn blocks_pane_drag(&self) -> bool {
        self.hides_webviews() || self.composer == Some(Composer::Closing)
    }
}
