use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use muxy_app_core::{Axis, ProjectId};
use muxy_ui::runtime::{
    self, Bounds, Context, DragMoveEvent, Pixels, Point, Task, Window, point, px,
};
use muxy_ui::{Measure, Scroll};

use crate::model::AppModel;
use crate::views::sidebar::DraggedProject;
use crate::views::tab_strip::drag::{crossed, move_pointer};

pub(crate) const EDGE: f32 = 28.0;
pub(crate) const FASTEST: f32 = 12.0;
pub(crate) const STEP: Duration = Duration::from_millis(16);

type GroupBounds = Rc<RefCell<Vec<(ProjectId, Bounds<Pixels>)>>>;

#[derive(Default)]
pub(crate) struct ListDrag {
    pub(super) groups: GroupBounds,
    label: Option<DraggedProject>,
    scrolling: Option<Task<()>>,
}

pub(super) fn measure_group(root: ProjectId, model: &AppModel) -> Measure {
    let groups = model.list_drag.groups.clone();
    Measure::new(&model.style(), move |bounds| {
        let mut groups = groups.borrow_mut();
        match groups.iter_mut().find(|(project, _)| *project == root) {
            Some((_, whole)) => *whole = whole.union(&bounds),
            None => groups.push((root, bounds)),
        }
    })
}

pub(super) fn sorts_projects(list: Scroll, cx: &Context<AppModel>) -> Scroll {
    list.on_drag_move(
        cx.listener(|model, event: &DragMoveEvent<DraggedProject>, window, cx| {
            if event.event.pressed_button != Some(runtime::MouseButton::Left) {
                cx.stop_active_drag(window);
                return;
            }
            let at = event.event.position;
            if let Some(drag) = event.dragged_item().downcast_ref::<DraggedProject>() {
                model.sort_project(drag, at, cx);
                model.list_drag.label = Some(drag.clone());
            }
            model.scroll_list_near(at, window, cx);
        }),
    )
    .on_drop(cx.listener(|model, drag: &DraggedProject, window, cx| {
        model.list_drag.label = None;
        model.sort_project(drag, window.mouse_position(), cx);
    }))
}

impl AppModel {
    fn sort_project(&mut self, drag: &DraggedProject, at: Point<Pixels>, cx: &mut Context<Self>) {
        let target = {
            let groups = self.list_drag.groups.borrow();
            let own = groups.iter().find(|(project, _)| *project == drag.id);
            groups
                .iter()
                .filter(|_| self.sidebar_filter.scroll.bounds().contains(&at))
                .find(|(project, bounds)| *project != drag.id && bounds.contains(&at))
                .filter(|(_, other)| {
                    own.is_none_or(|(_, own)| crossed(at, *own, *other, Axis::Vertical))
                })
                .map(|(project, _)| *project)
        };
        drag.move_to(target, self, cx);
    }

    pub(crate) fn scroll_list_near(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.list_drag.scrolling.is_some()
            || window.window_handle() != self.window
            || !self.list_dragging(cx)
            || self.list_scroll_step(position).is_none()
        {
            return;
        }
        self.list_drag.scrolling = Some(cx.spawn_in(window, async move |model, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let scrolled = model.update_in(cx, Self::scroll_list_step);
                if !scrolled.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn list_dragging(&self, cx: &runtime::App) -> bool {
        self.tab_drag.is_active() || self.layout_drag.active() || cx.has_active_drag()
    }

    fn list_scroll_step(&self, position: Point<Pixels>) -> Option<Point<Pixels>> {
        if !self.tab_view() || self.sidebar_panel_width() <= 0.0 {
            return None;
        }
        let scroll = &self.sidebar_filter.scroll;
        let bounds = scroll.bounds();
        if !bounds.contains(&position) {
            return None;
        }
        let edge = self.metrics.scaled(EDGE);
        let speed = |distance: Pixels| {
            px(FASTEST) * (1.0 - f32::from(distance) / f32::from(edge)).clamp(0.0, 1.0)
        };
        let by = speed(position.y - bounds.top()) - speed(bounds.bottom() - position.y);
        let from = scroll.offset();
        let to = (from.y + by).clamp(-scroll.max_offset().y, px(0.0));
        (to != from.y).then(|| point(from.x, to))
    }

    fn scroll_list_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let position = window.mouse_position();
        let dragging = self.list_dragging(cx);
        if self.tab_drag.is_active() {
            move_pointer(self, position, window, cx);
        } else if self.layout_drag.active() {
            self.move_pane_drag(position, window, cx);
        } else if dragging && let Some(label) = self.list_drag.label.clone() {
            self.sort_project(&label, position, cx);
        }
        let step = self.list_scroll_step(position).filter(|_| dragging);
        let Some(offset) = step else {
            self.list_drag.label = None;
            self.list_drag.scrolling = None;
            return false;
        };
        self.sidebar_filter.scroll.set_offset(offset);
        cx.notify();
        true
    }
}
