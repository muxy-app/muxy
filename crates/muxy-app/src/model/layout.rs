use muxy_app_core::settings::SidebarView;
use muxy_ui::runtime::{Context, Window};

use super::AppModel;

impl AppModel {
    pub(crate) fn tab_view(&self) -> bool {
        self.appearance.sidebar_view == SidebarView::Tabs && !self.extension_sidebar_active()
    }

    pub(crate) fn main_top_bar_hidden(&self) -> bool {
        cfg!(target_os = "macos")
            && self.tab_view()
            && !self.appearance.tab_view_top_bar
            && self
                .state
                .current_project()
                .is_none_or(|project| project.groups().is_none())
    }

    pub(crate) fn tabs_in_top_row(&self) -> bool {
        !self.tab_view()
            && self
                .state
                .current_project()
                .is_none_or(|project| project.groups().is_none())
    }

    pub(crate) fn show_sidebar_view(
        &mut self,
        view: SidebarView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_sidebar_filter(cx);
        self.appearance.sidebar_view = view;
        self.appearance.sidebar_expanded |= view == SidebarView::Tabs;
        self.save_appearance(cx);
        self.pin_sidebar_peek(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(crate) fn agents_panel_enabled(&self) -> bool {
        if self.tab_view() {
            self.appearance.agents_panel_in_tab_view
        } else {
            self.appearance.agents_panel_visible
        }
    }

    pub(crate) fn set_agents_panel_enabled(&mut self, enabled: bool) {
        if self.tab_view() {
            self.appearance.agents_panel_in_tab_view = enabled;
        } else {
            self.appearance.agents_panel_visible = enabled;
        }
    }
}
