use muxy_app_core::{PaneId, ProjectStatus};

use super::S;
use super::messages::{Changed, Effect, WindowCmd};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum Win {
    Main,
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
        Some(id) if ui.active && visible => Target::Terminal(id),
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
