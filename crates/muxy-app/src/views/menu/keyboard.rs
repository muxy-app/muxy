use muxy_ui::runtime::{self, Context, Pixels, Point, Window};

use crate::model::AppModel;
use crate::views::move_drag::ZoneKind;
use crate::views::overlays::Overlay;
use crate::views::tab_menu::Order;
use crate::views::tab_sidebar::group_id;

impl AppModel {
    pub(crate) fn show_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let position = self.below(
            window,
            |zone| matches!(zone, ZoneKind::Tab { tab: id, .. } if id == tab),
        );
        let order = if self.tab_view() {
            Order::Down
        } else {
            Order::Across
        };
        self.open_tab_menu(tab, order, position, window, cx);
        self.highlight_menu(cx);
    }

    pub(crate) fn show_pane_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_pane() else {
            return;
        };
        let Some(items) = self.terminal_menu_items(id, cx) else {
            return;
        };
        let position = self
            .terminal(&id)
            .and_then(|pane| pane.view.read(cx).below_cursor())
            .unwrap_or_else(|| self.editor_position(window));
        self.open_menu(items, position, window, cx);
        self.highlight_menu(cx);
    }

    pub(crate) fn show_project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.state.current_project() else {
            return;
        };
        let id = project.id;
        let items = self.project_menu(project);
        let position = self.below(window, |zone| zone == ZoneKind::Project(id));
        self.open_menu_from(&group_id(id), items, position, window, cx);
        self.highlight_menu(cx);
    }

    fn below(&self, window: &Window, wanted: impl Fn(ZoneKind) -> bool) -> Point<Pixels> {
        self.move_drag
            .zones
            .bounds(window.window_handle().window_id(), wanted)
            .map_or_else(
                || self.editor_position(window),
                |bounds| runtime::point(bounds.left(), bounds.bottom()),
            )
    }

    pub(crate) fn highlight_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.from_keyboard = true;
            menu.popup.highlight_end(false);
            cx.notify();
        }
    }
}
