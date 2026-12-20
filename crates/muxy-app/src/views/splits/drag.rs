use std::cell::RefCell;
use std::rc::Rc;

use gpui::{DispatchPhase, MouseDownEvent, Styled, canvas};
use muxy_app_core::{Layout, PaneId, ProjectId, TabId};
use muxy_ui::drag::{Pointer, track_drag};
use muxy_ui::runtime::{
    self, AnyElement, Bounds, Context, IntoElement, MouseButton, Pixels, Point, Window, WindowId,
    px,
};

mod target;
pub(crate) use target::{DropTarget, target_at};

use crate::model::AppModel;
use crate::model::tab_windows::Surface;
use crate::views::move_drag::Moving;

#[derive(Default)]
pub(crate) struct LayoutDragState {
    pub(crate) geometry: TabGeometry,
    pane: Option<PaneDrag>,
    pub(crate) preview: Option<Preview>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TabGeometry(Rc<RefCell<Vec<Placement>>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub(crate) window: WindowId,
    pub(crate) tab: TabId,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) scale: f32,
}

impl TabGeometry {
    pub(crate) fn clear(&self, window: WindowId) {
        self.0.borrow_mut().retain(|entry| entry.window != window);
    }

    pub(crate) fn set(&self, window: WindowId, tab: TabId, bounds: Bounds<Pixels>, scale: f32) {
        let mut entries = self.0.borrow_mut();
        entries.retain(|entry| entry.tab != tab);
        entries.push(Placement {
            window,
            tab,
            bounds,
            scale,
        });
    }

    pub(crate) fn get(&self, tab: TabId) -> Option<(Bounds<Pixels>, f32)> {
        self.placement(tab).map(|entry| (entry.bounds, entry.scale))
    }

    pub(crate) fn placement(&self, tab: TabId) -> Option<Placement> {
        self.0
            .borrow()
            .iter()
            .copied()
            .find(|entry| entry.tab == tab)
    }

    pub(crate) fn at(&self, window: WindowId, position: Point<Pixels>) -> Option<Placement> {
        self.0
            .borrow()
            .iter()
            .rev()
            .copied()
            .find(|entry| entry.window == window && entry.bounds.contains(&position))
    }
}

struct PaneDrag {
    window: WindowId,
    surface: Surface,
    project: ProjectId,
    tab: TabId,
    pane: PaneId,
    origin: Point<Pixels>,
    active: bool,
    handle: bool,
    layout: Layout,
    geometry: (Bounds<Pixels>, f32),
    position: Point<Pixels>,
    hover: Point<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DropIntent {
    pub(crate) source: PaneId,
    pub(crate) target: DropTarget,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Preview {
    pub(crate) intent: DropIntent,
    pub(crate) bounds: Bounds<Pixels>,
}

impl LayoutDragState {
    pub(crate) fn active(&self) -> bool {
        self.pane.as_ref().is_some_and(|drag| drag.active)
    }

    pub(crate) fn cancel(&mut self) -> bool {
        let changed = self.pane.take().is_some();
        self.preview.take().is_some() || changed
    }
}

pub(crate) fn pane_bounds(
    layout: &Layout,
    placement: Placement,
    pane: PaneId,
) -> Option<Bounds<Pixels>> {
    pane_rects(layout, placement.bounds, placement.scale)
        .into_iter()
        .find(|(id, _)| *id == pane)
        .map(|(_, bounds)| bounds)
}

fn pane_rects(
    layout: &Layout,
    bounds: Bounds<Pixels>,
    scale: f32,
) -> Vec<(PaneId, Bounds<Pixels>)> {
    let mut result = Vec::new();
    visit_panes(layout, bounds, scale, &mut |pane, bounds| {
        result.push((pane, bounds));
    });
    result
}

fn visit_panes(
    layout: &Layout,
    bounds: Bounds<Pixels>,
    scale: f32,
    visit: &mut impl FnMut(PaneId, Bounds<Pixels>),
) {
    match layout {
        Layout::Leaf(pane) => visit(*pane, bounds),
        Layout::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let [a, _, b] = super::split_bounds(bounds, *axis, *ratio, scale);
            visit_panes(first, a, scale, visit);
            visit_panes(second, b, scale, visit);
        }
    }
}

fn hit<T: Copy>(
    rects: &[(T, Bounds<Pixels>)],
    position: Point<Pixels>,
) -> Option<(T, Bounds<Pixels>)> {
    rects.iter().copied().find(|(_, bounds)| {
        bounds.size.width > px(0.0) && bounds.size.height > px(0.0) && bounds.contains(&position)
    })
}

impl AppModel {
    pub(crate) fn layout_drag_pending(&self) -> bool {
        self.tab_drag.pending() || self.layout_drag.pane.is_some()
    }

    pub(crate) fn cancel_layout_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.layout_drag_pending() {
            return false;
        }
        self.cancel_titlebar_drag(cx);
        true
    }

    pub(crate) fn cancel_drag_on_escape(
        &mut self,
        event: &runtime::KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && self.cancel_layout_drag(cx) {
            cx.stop_propagation();
        }
    }

    fn drag_blocked(&self) -> bool {
        self.coverage().blocks_pane_drag()
            || self.split_resize.active()
            || self.sidebar_resize.is_some()
    }

    pub(crate) fn validate_layout_drag(&mut self, cx: &mut Context<Self>) {
        let unavailable = self.drag_blocked()
            || self.layout_drag.pane.as_ref().is_some_and(|drag| {
                let shown = match drag.surface {
                    Surface::Main => {
                        self.state.current_project_id() == Some(drag.project)
                            && self.main_visible_tabs().contains(&drag.tab)
                    }
                    Surface::Tab(id) => {
                        self.window_tab(id) == Some(drag.tab) && self.tab_shown(drag.tab)
                    }
                };
                !shown
                    || self.layout_drag.geometry.get(drag.tab) != Some(drag.geometry)
                    || self
                        .tab(drag.tab)
                        .is_none_or(|tab| tab.zoomed.is_some() || tab.layout != drag.layout)
            });
        if unavailable && self.layout_drag.cancel() {
            cx.notify();
        }
        if !self.layout_drag.active() {
            self.set_drop_preview(None, cx);
        }
    }

    fn set_drop_preview(&mut self, preview: Option<Preview>, cx: &mut Context<Self>) {
        if self.layout_drag.preview != preview {
            self.layout_drag.preview = preview;
            cx.notify();
        }
    }

    fn begin_pane_drag(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left
            || !event.modifiers.platform
            || self.drag_blocked()
            || self.covered_by_toast(window, event.position)
        {
            return;
        }
        let placement = self
            .layout_drag
            .geometry
            .at(window.window_handle().window_id(), event.position);
        let surface = placement.map_or_else(
            || self.surface_of(window),
            |placement| self.tab_surface(placement.tab, window),
        );
        self.enter_surface(surface);
        let Some(Placement {
            tab, bounds, scale, ..
        }) = placement.filter(|placement| self.visible_tabs().contains(&placement.tab))
        else {
            return;
        };
        let Some(descriptor) = self.tab(tab) else {
            return;
        };
        let Some((pane, _)) = hit(
            &pane_rects(&descriptor.layout, bounds, scale),
            event.position,
        ) else {
            return;
        };
        self.start_pane_drag(pane, event.position, false, window, cx);
    }

    pub(crate) fn begin_pane_handle_drag(
        &mut self,
        pane: PaneId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Left && !self.drag_blocked() {
            self.start_pane_drag(pane, event.position, true, window, cx);
        }
    }

    fn start_pane_drag(
        &mut self,
        pane: PaneId,
        position: Point<Pixels>,
        handle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.state.pane_tab(pane) else {
            return;
        };
        let surface = self.tab_surface(tab, window);
        self.enter_surface(surface);
        if !self.visible_tabs().contains(&tab) {
            return;
        }
        let Some(geometry) = self.layout_drag.geometry.get(tab) else {
            return;
        };
        let Some(descriptor) = self.tab(tab).filter(|tab| tab.zoomed.is_none()) else {
            return;
        };
        let layout = descriptor.layout.clone();
        let Some(project) = self
            .tab_project(tab)
            .or_else(|| self.state.current_project())
            .map(|project| project.id)
        else {
            return;
        };
        self.layout_drag.cancel();
        self.tab_drag.end();
        self.cancel_move(cx);
        self.focus_pane(pane, cx);
        self.focus_active(window, cx);
        self.layout_drag.pane = Some(PaneDrag {
            window: window.window_handle().window_id(),
            surface,
            project,
            tab,
            pane,
            origin: position,
            active: false,
            handle,
            layout,
            geometry,
            position,
            hover: position,
        });
        cx.notify();
        cx.stop_propagation();
    }

    fn move_pane_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.validate_layout_drag(cx);
        let Some(drag) = &mut self.layout_drag.pane else {
            return;
        };
        if !drag.active {
            if (position - drag.origin).magnitude() < 4.0 {
                return;
            }
            drag.active = true;
            cx.notify();
        }
        drag.position = position;
        let (bounds, scale) = drag.geometry;
        let here = window.window_handle().window_id();
        let covered = self
            .layout_drag
            .geometry
            .at(here, position)
            .is_some_and(|placement| placement.tab != drag.tab);
        if drag.window != here || !target::within(position, bounds) || covered {
            let pane = drag.pane;
            self.set_drop_preview(None, cx);
            self.track_move(Moving::Pane(pane), window, position, cx);
            return;
        }
        let Some(drag) = &mut self.layout_drag.pane else {
            return;
        };
        let pane = drag.pane;
        let target = target_at(&drag.layout, bounds, scale, position);
        let held = self.layout_drag.preview.as_ref().is_some_and(|preview| {
            target.as_ref() == Some(&preview.intent.target)
                || (target.is_some() && (position - drag.hover).magnitude() <= 4.0)
        });
        if held {
            if target.as_ref()
                == self
                    .layout_drag
                    .preview
                    .as_ref()
                    .map(|preview| &preview.intent.target)
            {
                drag.hover = position;
            }
        } else {
            drag.hover = position;
            let preview = target.and_then(|target| {
                let result = target.apply(&drag.layout, drag.pane)?;
                if result == drag.layout {
                    return None;
                }
                let (_, bounds) = pane_rects(&result, bounds, scale)
                    .into_iter()
                    .find(|(pane, _)| *pane == drag.pane)?;
                Some(Preview {
                    intent: DropIntent {
                        source: drag.pane,
                        target,
                    },
                    bounds,
                })
            });
            self.set_drop_preview(preview, cx);
        }
        let local = self
            .layout_drag
            .preview
            .as_ref()
            .map(|preview| preview.bounds)
            .or_else(|| {
                let drag = self.layout_drag.pane.as_ref()?;
                pane_rects(&drag.layout, bounds, scale)
                    .into_iter()
                    .find(|(pane, _)| *pane == drag.pane)
                    .map(|(_, bounds)| bounds)
            });
        self.hold_move(Moving::Pane(pane), window, position, local, cx);
    }

    fn pane_pointer(
        &mut self,
        pointer: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = &self.layout_drag.pane else {
            return false;
        };
        if drag.window != window.window_handle().window_id() {
            return false;
        }
        let position = match pointer {
            Pointer::Moved(at) => {
                self.move_pane_drag(at, window, cx);
                return true;
            }
            Pointer::Lost => {
                if self.layout_drag.cancel() {
                    cx.notify();
                }
                self.cancel_move(cx);
                return false;
            }
            Pointer::Released(at) => at,
        };
        self.validate_layout_drag(cx);
        let Some(drag) = &self.layout_drag.pane else {
            return false;
        };
        if drag.active {
            self.move_pane_drag(position, window, cx);
        }
        if self.move_drag.target().is_some() {
            self.layout_drag.cancel();
            self.finish_move(cx);
            return true;
        }
        self.cancel_move(cx);
        let Some(drag) = &self.layout_drag.pane else {
            return false;
        };
        if !drag.active {
            self.move_pane_drag(position, window, cx);
        } else if !target::within(position, drag.geometry.0)
            || (position - drag.position).magnitude() > 8.0
        {
            self.set_drop_preview(None, cx);
        }
        if let Some(drag) = self.layout_drag.pane.take() {
            if drag.active {
                self.finish_layout_drop(cx);
            } else if !drag.handle
                && let Some(pane) = self.grids.get(&drag.pane)
            {
                pane.view
                    .update(cx, |pane, cx| pane.command_click(position, cx));
            }
            cx.notify();
            return true;
        }
        false
    }

    pub(crate) fn finish_layout_drop(&mut self, cx: &mut Context<Self>) {
        if let Some(preview) = self.layout_drag.preview.take() {
            self.apply_layout_drop(preview.intent, cx);
        }
    }
}

pub(crate) fn track_pointer(cx: &Context<AppModel>) -> AnyElement {
    let on_down = cx.listener(AppModel::begin_pane_drag);
    let on_pointer = cx.processor(AppModel::pane_pointer);
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    on_down(event, window, cx);
                }
            });
            track_drag(window, on_pointer);
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}
