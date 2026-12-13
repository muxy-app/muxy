use gpui::Context;
use muxy_app_core::ServerId;
use muxy_app_core::settings::AppLayout;

use super::AppModel;

impl AppModel {
    pub(crate) fn set_layout(&mut self, layout: AppLayout, cx: &mut Context<Self>) {
        if self.appearance.layout == layout {
            return;
        }
        self.appearance.layout = layout;
        self.save_appearance(cx);
        self.layout_changed(cx);
    }

    pub(crate) fn main_top_bar_hidden(&self) -> bool {
        cfg!(target_os = "macos")
            && self.appearance.layout == AppLayout::TabFocused
            && !self.extension_sidebar_active()
            && self
                .state
                .current_project()
                .is_none_or(|project| project.groups().is_none())
    }

    pub(super) fn layout_changed(&mut self, cx: &mut Context<Self>) {
        self.cancel_titlebar_drag(cx);
        self.tab_sidebar_selection = None;
        self.dismiss_overlay(cx);
        self.settle_layout(cx);
        cx.notify();
    }

    pub(super) fn settle_layout(&mut self, cx: &mut Context<Self>) {
        for server in self.servers.ids() {
            self.settle_layout_on(server, cx);
        }
        self.settle_selection(cx);
    }

    pub(super) fn settle_layout_on(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if self.appearance.layout == AppLayout::TabFocused {
            self.remove_empty_projects(server, cx);
        } else if let Some(runtime) = self.servers.get_mut(server) {
            runtime.catalog.empty_cleanup.drop_unsent();
        }
    }

    pub(super) fn settle_layout_once(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let ready = self.state.project_intents(server).is_empty()
            && self.servers.get_mut(server).is_some_and(|runtime| {
                let ready = !runtime.settled && runtime.catalog.restore.is_none();
                runtime.settled |= ready;
                ready
            });
        if ready {
            self.settle_layout_on(server, cx);
        }
    }

    pub(super) fn check_tabs(&mut self, cx: &mut Context<Self>) {
        if !self.needs_a_tab() {
            return;
        }
        let model = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = model.update(cx, |model, cx| {
                if model.needs_a_tab() {
                    model.new_project_in_home(cx);
                }
            });
        });
    }

    fn needs_a_tab(&self) -> bool {
        self.tab_focused_without_tabs() && !self.quit_when_closed && !self.quitting()
    }

    fn tab_focused_without_tabs(&self) -> bool {
        self.appearance.layout == AppLayout::TabFocused
            && self
                .state
                .projects()
                .iter()
                .filter(|project| self.server_shown(project.server_id))
                .all(|project| project.tabs.is_empty())
    }

    pub(super) fn tab_closed(&mut self, cx: &mut Context<Self>) {
        if self.tab_focused_without_tabs() {
            self.quit_when_closed = true;
            let model = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = model.update(cx, Self::quit_once_closed);
            });
        }
    }

    pub(super) fn quit_once_closed(&mut self, cx: &mut Context<Self>) {
        let cleaning = self.close_request.is_some()
            || self
                .servers
                .iter()
                .any(|(_, runtime)| runtime.catalog.empty_cleanup.sending());
        if !self.quit_when_closed || cleaning {
            return;
        }
        self.quit_when_closed = false;
        if self.tab_focused_without_tabs() {
            self.quit(cx);
        }
        self.check_tabs(cx);
    }
}
