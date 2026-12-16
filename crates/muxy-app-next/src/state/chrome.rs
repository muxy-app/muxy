use muxy_app_core::ProjectStatus;
use muxy_core::{shortcuts::ShortcutId as Id, tr};
use muxy_desktop_core::opener::{self, ProjectApp};

use super::{Effect, Effects, Msg, S, Then, Win, messages::WindowCmd, transact};
use crate::navigation::{Location, Step};

impl S {
    pub(super) fn location(&self) -> Option<Location> {
        let p = self.state.current_project()?;
        (p.status() == ProjectStatus::Available && self.server_shown(p.server_id)).then(|| {
            Location {
                project: p.id,
                tab: self.main_tab().map(|t| t.id),
            }
        })
    }

    pub(crate) fn history_step(&self, forward: bool) -> Option<Step> {
        self.history.step(forward, false, self.location(), |mut l| {
            let p = self.state.project(l.project)?;
            if p.status() != ProjectStatus::Available
                || !self.state.is_listed(p)
                || !self.server_shown(p.server_id)
                || p.parent_id.is_some_and(|id| !self.trees_visible(id))
            {
                return None;
            }
            if l.tab.is_none() {
                l.tab = self.state.window().selected_tab.get(&p.id).copied();
            }
            l.tab
                .is_none_or(|id| p.listed_tabs().any(|t| t.id == id))
                .then_some(l)
        })
    }

    pub(super) fn go(&self, forward: bool, out: &mut Effects) {
        if let Some(Step::Location(index, target)) = self.history_step(forward) {
            transact(out, Then::Navigate(index), move |s| match target.tab {
                Some(tab) => s.select_tab(target.project, tab),
                None => s.select_project(target.project),
            });
        }
    }

    pub(crate) fn project_app(&self) -> Option<&ProjectApp> {
        self.state
            .current_project()
            .filter(|p| p.server_id.is_local() && p.status() == ProjectStatus::Available)?;
        opener::default_project_app(&self.apps, self.settings.openers.project_target.as_deref())
    }

    pub(super) fn launch(&self, choice: Option<String>, out: &mut Effects) {
        let (Some(p), Some(default)) = (self.state.current_project(), self.project_app()) else {
            return;
        };
        let app = choice.as_ref().unwrap_or(&default.id);
        if !self.apps.iter().any(|a| a.id == *app) {
            return;
        }
        if choice.is_some() && self.settings.openers.project_target.as_ref() != Some(app) {
            out.push(Effect::DefaultApp(app.clone()));
        }
        out.push(Effect::Launch(p.directory.clone(), app.clone()));
    }

    pub(super) fn placeholder(&mut self, name: String, out: &mut Effects) {
        let ui = self.windows.entry(Win::Main).or_default();
        let dialog = muxy_ui_next::Dialog::alert(
            name,
            tr!("This feature is not available yet."),
            tr!("Close"),
        );
        if ui
            .route
            .open(dialog, |d, _, tx| {
                crate::desktop::dispatch(d, Msg::Window(Win::Main, WindowCmd::DismissRoute), tx);
            })
            .is_ok()
        {
            out.push(Effect::RedrawShared);
        }
    }

    pub(super) fn toggle_bar(&mut self, id: Option<Id>, out: &mut Effects) {
        let a = &mut self.settings.appearance;
        let old = Box::new(a.clone());
        let shown = match id {
            Some(Id::ToggleStatusBar) => &mut a.status_bar_visible,
            Some(_) => &mut a.top_bar_buttons_visible,
            None => &mut a.rail_expanded,
        };
        *shown = !*shown;
        out.extend([Effect::Appearance(old), Effect::RedrawShared]);
    }

    pub(crate) fn existing_count(&self) -> usize {
        let Some(p) = self.state.current_project() else {
            return 0;
        };
        let Some(entries) = self
            .existing_sessions
            .get(&p.id)
            .filter(|l| !l.entries.is_empty())
        else {
            return 0;
        };
        let refs = self.state.session_references(p.server_id);
        entries
            .entries
            .iter()
            .filter(|e| !e.attached && !refs.contains(&e.info.id))
            .count()
    }
}
