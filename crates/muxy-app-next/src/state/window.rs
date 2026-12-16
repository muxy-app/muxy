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

#[expect(
    dead_code,
    reason = "The close reducer fills in frozen targets and the confirmation policy"
)]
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
    focus: Focus,
}

#[derive(Default)]
struct Focus {
    current: Target,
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
            if s.state.window().bounds != Some(bounds)
                && s.state.set_window_bounds(Some(bounds)).is_ok()
            {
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
        ui.focus.current = active
            .filter(|_| ui.active && ui.prompt.is_none())
            .map_or(Target::Root, Target::Terminal);
    }
}

impl WindowUi {
    pub(super) fn focused_pane(&self) -> Option<PaneId> {
        match self.focus.current {
            Target::Terminal(id) => Some(id),
            Target::Root => None,
        }
    }
}
