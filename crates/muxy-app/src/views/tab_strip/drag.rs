use muxy_ui::Stack;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use muxy_app_core::{Axis, Direction, Project, ProjectId, ProjectStatus, TabId};
use muxy_ui::drag::Pointer;
use muxy_ui::runtime::{Bounds, Context, Pixels, Point, Window, point, px, size};

use crate::model::AppModel;
use crate::views::move_drag::Moving;
use crate::views::tab_sidebar::drag::{EDGE, FASTEST, STEP};
use muxy_ui::ScrollState;

#[derive(Default)]
pub(crate) struct TabDragState {
    gesture: Option<TabDrag>,
    pub(crate) cells: TabBounds,
    pub(crate) strips: TabBounds,
    pub(crate) slides: Slides,
    pub(crate) rows: TabBounds,
    pub(crate) row_slides: Slides,
    scrolling: Option<muxy_ui::runtime::Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Strip,
    List,
}

impl Source {
    const fn axis(self) -> Axis {
        match self {
            Self::Strip => Axis::Horizontal,
            Self::List => Axis::Vertical,
        }
    }
}

const SLIDE: Duration = Duration::from_millis(160);

#[derive(Default)]
struct Lane {
    moving: HashMap<TabId, (Pixels, Instant)>,
    layout: HashMap<TabId, Pixels>,
}

#[derive(Clone, Default)]
pub(crate) struct Slides(Rc<RefCell<Lane>>);

impl Slides {
    pub(crate) fn offset(&self, tab: TabId) -> Pixels {
        self.0
            .borrow()
            .moving
            .get(&tab)
            .map_or(px(0.0), |(from, since)| sliding(*from, *since))
    }

    fn measure(&self, tabs: &[TabId], bounds: &[Bounds<Pixels>], axis: Axis) -> bool {
        let mut lane = self.0.borrow_mut();
        for (tab, bounds) in tabs.iter().zip(bounds) {
            let start = match axis {
                Axis::Horizontal => bounds.left(),
                Axis::Vertical => bounds.top(),
            };
            lane.layout.insert(*tab, start);
        }
        lane.moving.retain(|_, (_, since)| since.elapsed() < SLIDE);
        !lane.moving.is_empty()
    }

    fn shift(&self, order: &[TabId]) {
        let mut lane = self.0.borrow_mut();
        let starts: Vec<_> = order
            .iter()
            .filter_map(|tab| lane.layout.get(tab).copied())
            .collect();
        if starts.len() != order.len() {
            return;
        }
        let mut slots = starts.clone();
        slots.sort_by(|a, b| f32::from(*a).total_cmp(&f32::from(*b)));
        let now = Instant::now();
        for ((tab, start), slot) in order.iter().zip(starts).zip(slots) {
            let shown = start
                + lane
                    .moving
                    .get(tab)
                    .map_or(px(0.0), |(from, since)| sliding(*from, *since));
            let from = shown - slot;
            if f32::from(from).abs() >= 0.5 {
                lane.moving.insert(*tab, (from, now));
            } else {
                lane.moving.remove(tab);
            }
        }
    }

    pub(crate) fn clear(&self) {
        *self.0.borrow_mut() = Lane::default();
    }
}

fn sliding(from: Pixels, since: Instant) -> Pixels {
    let t = (since.elapsed().as_secs_f32() / SLIDE.as_secs_f32()).clamp(0.0, 1.0);
    from * (1.0 - t).powi(3)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TabDrop {
    Split { beside: TabId, edge: Direction },
    Into { group: TabId, before: Option<TabId> },
}

struct TabDrag {
    project: ProjectId,
    tab: TabId,
    previous: Option<TabId>,
    origin: Point<Pixels>,
    source: Source,
    active: bool,
    last_target: Option<TabId>,
    drop: Option<(TabDrop, Bounds<Pixels>)>,
}

const EDGE_ZONE: f32 = 0.3;

impl TabDragState {
    pub(crate) fn begin(
        &mut self,
        project: ProjectId,
        tab: TabId,
        previous: Option<TabId>,
        origin: Point<Pixels>,
        source: Source,
    ) {
        self.gesture = Some(TabDrag {
            project,
            tab,
            previous,
            origin,
            source,
            active: false,
            last_target: None,
            drop: None,
        });
    }

    pub(crate) fn pending(&self) -> bool {
        self.gesture.is_some()
    }

    pub(crate) fn lifted(&self) -> Option<TabId> {
        self.gesture
            .as_ref()
            .filter(|drag| drag.active)
            .map(|drag| drag.tab)
    }

    pub(crate) fn end(&mut self) -> bool {
        self.scrolling = None;
        self.slides.clear();
        self.row_slides.clear();
        self.gesture.take().is_some_and(|drag| drag.active)
    }

    pub(crate) fn cancel_unavailable(&mut self, project: Option<&Project>, blocked: bool) {
        if blocked
            || self.gesture.as_ref().is_some_and(|drag| {
                project.is_none_or(|project| {
                    drag.project != project.id
                        || project.status() == ProjectStatus::Missing
                        || !project.tabs.iter().any(|tab| tab.id == drag.tab)
                })
            })
        {
            self.end();
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.gesture.as_ref().is_some_and(|drag| drag.active)
    }

    fn measured(&self, source: Source) -> (&TabBounds, &Slides) {
        match source {
            Source::Strip => (&self.cells, &self.slides),
            Source::List => (&self.rows, &self.row_slides),
        }
    }

    pub(crate) fn home(&self, tab: TabId) -> Option<Bounds<Pixels>> {
        let source = self
            .gesture
            .as_ref()
            .map_or(Source::Strip, |drag| drag.source);
        self.measured(source)
            .0
            .borrow()
            .iter()
            .find(|(id, _)| *id == tab)
            .map(|(_, bounds)| *bounds)
    }

    #[cfg(test)]
    pub(crate) fn preview(&self) -> Option<Bounds<Pixels>> {
        self.gesture
            .as_ref()
            .filter(|drag| drag.active)
            .and_then(|drag| drag.drop)
            .map(|(_, bounds)| bounds)
    }

    pub(crate) fn clear_bounds(&self) {
        self.cells.borrow_mut().clear();
        self.strips.borrow_mut().clear();
    }
}

pub(crate) type TabBounds = Rc<RefCell<Vec<(TabId, Bounds<Pixels>)>>>;

impl AppModel {
    pub(crate) fn begin_tab_drag(
        &mut self,
        tab: TabId,
        position: Point<Pixels>,
        source: Source,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self
            .state
            .projects()
            .iter()
            .find(|project| project.tabs.iter().any(|candidate| candidate.id == tab))
        else {
            return;
        };
        let previous = match project.groups() {
            Some(groups) => groups.group_of(tab).map(muxy_app_core::TabGroup::selected),
            None => self.state.window().selected_tab.get(&project.id).copied(),
        };
        self.tab_drag
            .begin(project.id, tab, previous, position, source);
        cx.notify();
    }

    pub(crate) fn cancel_titlebar_drag(&mut self, cx: &mut Context<Self>) {
        self.cancel_tab_and_layout_drags(cx);
        #[cfg(target_os = "macos")]
        {
            if let Some(drag) = &self.window_drag {
                drag.cancel();
            }
            self.tab_windows.cancel_drags();
        }
    }

    pub(crate) fn cancel_tab_and_layout_drags(&mut self, cx: &mut Context<Self>) {
        self.cancel_move(cx);
        let layout_changed = self.layout_drag.cancel();
        let tab_changed = self.tab_drag.pending();
        self.tab_drag.end();
        if tab_changed || layout_changed {
            cx.notify();
        }
    }

    pub(in crate::views) fn tab_pointer(
        &mut self,
        pointer: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.tab_drag.pending() {
            return false;
        }
        match pointer {
            Pointer::Moved(at) => {
                move_pointer(self, at, window, cx);
                self.scroll_list_near(at, window, cx);
                self.scroll_strip_near(at, window, cx);
                return self.tab_drag.is_active();
            }
            Pointer::Lost => {
                self.cancel_titlebar_drag(cx);
                return false;
            }
            Pointer::Released(at) => move_pointer(self, at, window, cx),
        }
        if self.move_drag.target().is_some() {
            self.tab_drag.end();
            self.finish_move(cx);
            cx.notify();
            return true;
        }
        self.cancel_move(cx);
        let drop = self
            .tab_drag
            .gesture
            .as_ref()
            .filter(|drag| drag.active)
            .and_then(|drag| Some((drag.tab, drag.drop?.0, drag.previous)));
        let active = self.tab_drag.end();
        if let Some((tab, drop, previous)) = drop {
            self.drop_tab(tab, drop, previous, cx);
        }
        cx.notify();
        active
    }

    fn strip_scroll_step(&self, position: Point<Pixels>) -> Option<(ScrollState, Point<Pixels>)> {
        let project = self.state.current_project()?;
        let (_, scroll) = self
            .tab_strips
            .scrolls()
            .into_iter()
            .filter(|(group, _)| match group {
                None => self.tabs_in_top_row(),
                Some(group) => project
                    .groups()
                    .is_some_and(|groups| groups.group(*group).is_some()),
            })
            .find(|(_, scroll)| scroll.bounds().contains(&position))?;
        let bounds = scroll.bounds();
        let edge = self.metrics.scaled(EDGE);
        let speed = |distance: Pixels| {
            px(FASTEST) * (1.0 - f32::from(distance) / f32::from(edge)).clamp(0.0, 1.0)
        };
        let by = speed(position.x - bounds.left()) - speed(bounds.right() - position.x);
        let from = scroll.offset();
        let to = (from.x + by).clamp(-scroll.max_offset().x, px(0.0));
        (to != from.x).then(|| (scroll, point(to, from.y)))
    }

    fn scroll_strip_near(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab_drag.scrolling.is_some()
            || !self.tab_drag.is_active()
            || self.strip_scroll_step(position).is_none()
        {
            return;
        }
        self.tab_drag.scrolling = Some(cx.spawn_in(window, async move |model, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let scrolled = model.update_in(cx, Self::scroll_strip_step);
                if !scrolled.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn scroll_strip_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let position = window.mouse_position();
        if self.tab_drag.is_active() {
            move_pointer(self, position, window, cx);
        }
        let step = self
            .strip_scroll_step(position)
            .filter(|_| self.tab_drag.is_active());
        let Some((scroll, offset)) = step else {
            self.tab_drag.scrolling = None;
            return false;
        };
        scroll.set_offset(offset);
        cx.notify();
        true
    }

    fn tab_drop_at(
        &self,
        tab: TabId,
        position: Point<Pixels>,
    ) -> Option<(TabDrop, Bounds<Pixels>)> {
        let project = self.state.current_project()?;
        let visible = self.visible_tabs();
        let siblings = project.group_tabs(tab);
        let strip = self
            .tab_drag
            .strips
            .borrow()
            .iter()
            .find(|(shown, bounds)| visible.contains(shown) && bounds.contains(&position))
            .map(|(shown, _)| *shown);
        if let Some(shown) = strip {
            return self.join_group(tab, shown, None);
        }
        let crate::views::splits::drag::Placement {
            tab: shown, bounds, ..
        } = self
            .layout_drag
            .geometry
            .at(self.window.window_id(), position)
            .filter(|placement| visible.contains(&placement.tab))?;
        match edge_at(position, bounds) {
            None => self.join_group(tab, shown, None),
            Some(edge) => (!siblings.contains(&shown) || siblings.len() > 1).then(|| {
                (
                    TabDrop::Split {
                        beside: shown,
                        edge,
                    },
                    half(bounds, edge),
                )
            }),
        }
    }

    fn join_group(
        &self,
        tab: TabId,
        target: TabId,
        before: Option<TabId>,
    ) -> Option<(TabDrop, Bounds<Pixels>)> {
        let project = self.state.current_project()?;
        if project.group_tabs(tab).contains(&target) {
            return None;
        }
        let shown = project
            .groups()
            .and_then(|groups| groups.group_of(target))
            .map_or(target, muxy_app_core::TabGroup::selected);
        let (bounds, _) = self.layout_drag.geometry.get(shown)?;
        Some((
            TabDrop::Into {
                group: target,
                before,
            },
            bounds,
        ))
    }
}

fn edge_at(position: Point<Pixels>, bounds: Bounds<Pixels>) -> Option<Direction> {
    let width = f32::from(bounds.size.width).max(1.0);
    let height = f32::from(bounds.size.height).max(1.0);
    [
        (
            Direction::Left,
            f32::from(position.x - bounds.left()) / width,
        ),
        (
            Direction::Right,
            f32::from(bounds.right() - position.x) / width,
        ),
        (Direction::Up, f32::from(position.y - bounds.top()) / height),
        (
            Direction::Down,
            f32::from(bounds.bottom() - position.y) / height,
        ),
    ]
    .into_iter()
    .filter(|(_, distance)| *distance < EDGE_ZONE)
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(edge, _)| edge)
}

fn half(bounds: Bounds<Pixels>, edge: Direction) -> Bounds<Pixels> {
    let width = bounds.size.width / 2.0;
    let height = bounds.size.height / 2.0;
    match edge {
        Direction::Left => Bounds::new(bounds.origin, size(width, bounds.size.height)),
        Direction::Right => Bounds::new(
            point(bounds.left() + width, bounds.top()),
            size(width, bounds.size.height),
        ),
        Direction::Up => Bounds::new(bounds.origin, size(bounds.size.width, height)),
        Direction::Down => Bounds::new(
            point(bounds.left(), bounds.top() + height),
            size(bounds.size.width, height),
        ),
    }
}

pub(crate) fn measure_tabs(
    cells: Stack,
    ids: Vec<TabId>,
    targets: TabBounds,
    slides: Slides,
    source: Source,
) -> Stack {
    cells.measure_strip(move |bounds, clip| {
        let mut targets = targets.borrow_mut();
        targets.retain(|(id, _)| !ids.contains(id));
        targets.extend(
            ids.iter()
                .zip(bounds)
                .map(|(id, bounds)| (*id, bounds.intersect(&clip))),
        );
        slides.measure(&ids, bounds, source.axis())
    })
}

pub(crate) fn crossed(
    position: Point<Pixels>,
    own: Bounds<Pixels>,
    other: Bounds<Pixels>,
    axis: Axis,
) -> bool {
    match axis {
        Axis::Horizontal if other.left() >= own.left() => position.x >= other.center().x,
        Axis::Horizontal => position.x <= other.center().x,
        Axis::Vertical if other.top() >= own.top() => position.y >= other.center().y,
        Axis::Vertical => position.y <= other.center().y,
    }
}

pub(crate) fn move_pointer(
    model: &mut AppModel,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) {
    let covered = model.coverage().modal();
    model
        .tab_drag
        .cancel_unavailable(model.state.current_project(), covered);
    let Some(drag) = &mut model.tab_drag.gesture else {
        cx.notify();
        return;
    };
    if !drag.active {
        if (position - drag.origin).magnitude() < 4.0 {
            return;
        }
        drag.active = true;
        cx.notify();
    }
    let (tab, source, last_target, previous) = (drag.tab, drag.source, drag.last_target, drag.drop);
    let Some(project) = model.state.current_project() else {
        return;
    };
    let snapshot = model.tab_drag.measured(source).0.borrow();
    let own = snapshot
        .iter()
        .find(|(id, _)| *id == tab)
        .map(|(_, bounds)| *bounds);
    let hovered = snapshot.iter().find_map(|(id, bounds)| {
        (*id != tab
            && bounds.contains(&position)
            && project.tabs.iter().any(|candidate| candidate.id == *id))
        .then_some((*id, *bounds))
    });
    drop(snapshot);
    let (target, drop, holding) = match hovered {
        Some((target, other))
            if source == Source::List || project.group_tabs(tab).contains(&target) =>
        {
            let reached = own.is_none_or(|own| crossed(position, own, other, source.axis()));
            (reached.then_some(target), None, true)
        }
        Some((target, _)) => (None, model.join_group(tab, target, Some(target)), false),
        None => (None, model.tab_drop_at(tab, position), false),
    };
    let over_self = own.is_some_and(|own| own.contains(&position));
    if holding || over_self || drop.is_some() {
        let landing = target.and(hovered.map(|(_, bounds)| bounds));
        let local = drop.map(|(_, bounds)| bounds).or(landing).or(own);
        model.hold_move(Moving::Tab(tab), window, position, local, cx);
    } else {
        model.track_move(Moving::Tab(tab), window, position, cx);
    }
    if let Some(drag) = &mut model.tab_drag.gesture {
        drag.last_target = target;
        drag.drop = drop;
    }
    if drop != previous {
        cx.notify();
    }
    if target != last_target
        && let Some(target) = target
    {
        model.move_tab(tab, target, cx);
        if let Some(project) = model.state.current_project() {
            let order: Vec<_> = match source {
                Source::Strip => project.group_tabs(tab),
                Source::List => project.listed_tabs().map(|tab| tab.id).collect(),
            };
            model.tab_drag.measured(source).1.shift(&order);
        }
    }
}
