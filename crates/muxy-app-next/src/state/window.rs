use muxy_app_core::settings::CloseBehavior;
use muxy_app_core::{PaneId, ProjectStatus, ServerId, TabId};
use muxy_desktop_core::boot::CloseCheckId;
use muxy_protocol::SessionId;

use super::S;
use super::messages::{Changed, Effect, WindowCmd};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum Win {
    Main,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct DialogId(u64);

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
    let ui = s.windows.entry(Win::Main).or_default();
    let window = s.state.window();
    let visible = s.state.current_project().is_some_and(|p| {
        p.status() != ProjectStatus::Missing
            && window.selected_tab.contains_key(&p.id)
            && !s.state.visible_tabs(p.id).is_empty()
    });
    ui.focus.current = match window.active_pane {
        Some(id) if ui.active && visible => {
            if let Some(pane) = s.pane_runtime.get_mut(&id) {
                pane.completed = false;
            }
            Target::Terminal(id)
        }
        _ => Target::Root,
    };
}

impl WindowUi {
    pub(super) fn focused_pane(&self) -> Option<PaneId> {
        match self.focus.current {
            Target::Terminal(id) => Some(id),
            Target::Root => None,
        }
    }
}
