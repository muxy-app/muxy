use muxy_app_core::{PaneId, TabWindowId, WindowBounds};
use muxy_protocol::{MAX_COLS, MAX_ROWS, Size};
use muxy_ui::runtime::App;

use super::AppModel;

impl AppModel {
    pub(super) fn remember_terminal_area(&mut self, pane: PaneId, size: Size, cx: &App) {
        let zoomed = self
            .terminal(&pane)
            .is_some_and(|terminal| terminal.view.read(cx).zoomed_font_size().is_some());
        if !zoomed && let Some((window, [width, height])) = self.pane_share(pane) {
            self.terminal_areas.insert(
                window,
                Size {
                    cols: scale(size.cols, 1.0 / width, MAX_COLS),
                    rows: scale(size.rows, 1.0 / height, MAX_ROWS),
                },
            );
        }
    }

    pub(super) fn estimated_viewport(&self, pane: PaneId) -> Option<Size> {
        let (window, [width, height]) = self.pane_share(pane)?;
        let area = self.terminal_areas.get(&window)?;
        Some(Size {
            cols: scale(area.cols, width, MAX_COLS),
            rows: scale(area.rows, height, MAX_ROWS),
        })
    }

    pub(super) fn window_resized(
        &mut self,
        window: Option<TabWindowId>,
        before: Option<WindowBounds>,
        after: WindowBounds,
    ) {
        let size = |bounds: WindowBounds| (bounds.width.to_bits(), bounds.height.to_bits());
        if before.map(size) != Some(size(after)) {
            self.terminal_areas.remove(&window);
        }
    }

    fn pane_share(&self, pane: PaneId) -> Option<(Option<TabWindowId>, [f32; 2])> {
        let tab = self.tab(self.state.pane_tab(pane)?)?;
        if tab.floating() {
            return None;
        }
        let [pane_width, pane_height] = if tab.zoomed == Some(pane) {
            [1.0, 1.0]
        } else {
            let (_, [_, _, width, height]) = tab
                .layout
                .rects()
                .into_iter()
                .find(|(leaf, _)| *leaf == pane)?;
            [width, height]
        };
        let [group_width, group_height] = self
            .tab_project(tab.id)
            .and_then(|project| project.groups())
            .filter(|_| tab.window.is_none())
            .and_then(|groups| {
                let group = groups.group_of(tab.id)?.id();
                let (_, [_, _, width, height]) = groups
                    .layout()
                    .rects()
                    .into_iter()
                    .find(|(leaf, _)| *leaf == group)?;
                Some([width, height])
            })
            .unwrap_or([1.0, 1.0]);
        let share = [pane_width * group_width, pane_height * group_height];
        (share.iter().all(|part| *part > 0.0))
            .then(|| (tab.window.as_ref().map(|window| window.id), share))
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The value is clamped to the cell range first"
)]
fn scale(cells: u16, factor: f32, limit: u16) -> u16 {
    (f32::from(cells) * factor)
        .round()
        .clamp(1.0, f32::from(limit)) as u16
}
