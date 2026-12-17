use muxy_app_core::{
    Direction, GroupId, Layout, PaneDrop, ProjectId, TabId, TabPlace, WindowBounds,
};
use muxy_ui_next::{
    Size,
    motion::Token,
    theme::{Colors, terminal::UNFOCUSED_OPACITY},
};
use rune::{Drag, Phase, Tx, el};

use super::{
    Cx, Desktop, El, Icon, Kit, Metrics, Msg, PaneId, S, Tab, TabCmd, Text, Win, dispatch, row, tr,
};
use crate::state::{
    moves::{Destination, Moving},
    tabs::TabDrop,
    window::WindowUi,
};

type Rect = [f32; 4];
type Point = [f32; 2];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Zone {
    Project(ProjectId, bool),
    Strip(Option<GroupId>),
    Tab(TabId),
    Body(TabId),
}

impl Zone {
    pub(super) fn watch(self, view: El) -> El {
        view.chain_on_layout_tx(move |d: &mut Desktop, r, tx| {
            if let Some(ui) = d.model.windows.get_mut(&Win::key(tx.window_key())) {
                ui.zones.insert(self, r);
            }
            tx.live_only();
        })
        .on_unmount(move |d: &mut Desktop, tx| {
            if let Some(ui) = d.model.windows.get_mut(&Win::key(tx.window_key())) {
                ui.zones.remove(&self);
            }
            tx.live_only();
        })
    }
}

pub(crate) struct Gesture {
    source: Moving,
    origin: Win,
    tab: TabId,
    layout: Option<(Layout, Rect)>,
    label: String,
    over: Option<Win>,
    point: Point,
    preview: Option<Preview>,
}

struct Preview {
    rect: Rect,
    cmd: Option<TabCmd>,
    refused: bool,
}

impl Preview {
    fn new(rect: Rect, cmd: Option<TabCmd>) -> Self {
        Self {
            rect,
            cmd,
            refused: false,
        }
    }
    fn refused(rect: Rect) -> Self {
        Self {
            rect,
            cmd: None,
            refused: true,
        }
    }
}

fn inside([x, y, w, h]: Rect, [px, py]: Point) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

fn edges([x, y, w, h]: Rect, [px, py]: Point) -> [(Direction, f32, f32); 4] {
    use Direction::{Down, Left, Right, Up};
    [
        (Left, px - x, w),
        (Right, x + w - px, w),
        (Up, py - y, h),
        (Down, y + h - py, h),
    ]
}

fn panes(layout: &Layout, [x, y, w, h]: Rect) -> impl Iterator<Item = (PaneId, Rect)> {
    layout
        .rects()
        .into_iter()
        .map(move |(p, [a, b, c, d])| (p, [x + a * w, y + b * h, c * w, d * h]))
}

fn pane_target(
    pane: PaneId,
    layout: &Layout,
    area: Rect,
    point: Point,
    band: f32,
) -> Option<Preview> {
    let (anchor, r) = panes(layout, area).find(|(_, r)| inside(*r, point))?;
    let drop = edges(r, point)
        .into_iter()
        .filter_map(|(edge, d, extent)| {
            let zone = extent * 0.3;
            if d >= zone {
                return None;
            }
            let depths = layout.dock_depths(anchor, edge);
            let step = band.min(zone / f32::from(u8::try_from(depths.len()).unwrap_or(u8::MAX)));
            let mut level = depths.len().saturating_sub(1);
            let mut reach = step;
            while level > 0 && d >= reach {
                level -= 1;
                reach += step;
            }
            Some((
                *depths.get(level)?,
                d,
                PaneDrop::Dock {
                    anchor,
                    edge,
                    level,
                },
            ))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
        .map_or(PaneDrop::Swap(anchor), |t| t.2);
    let same = layout.contains(pane);
    let next = match drop {
        PaneDrop::Swap(_) if same => layout.moved(pane, anchor, None)?,
        PaneDrop::Swap(_) => {
            let mut next = layout.clone();
            next.replace(anchor, pane);
            next
        }
        PaneDrop::Dock { edge, level, .. } if same => layout.docked(pane, anchor, edge, level)?,
        PaneDrop::Dock { edge, level, .. } => layout.inserted(pane, anchor, edge, level)?,
    };
    if next == *layout {
        return None;
    }
    let (_, rect) = panes(&next, area).find(|(id, _)| *id == pane)?;
    Some(Preview::new(
        rect,
        Some(TabCmd::Drop(Moving::Pane(pane), Destination::Split(drop))),
    ))
}

fn find(s: &S, id: TabId) -> Option<(&muxy_app_core::Project, &Tab)> {
    s.state
        .projects()
        .iter()
        .find_map(|p| Some((p, p.tabs.iter().find(|t| t.id == id)?)))
}

impl Gesture {
    fn start(s: &S, origin: Win, source: Moving) -> Option<Self> {
        let ui = s.windows.get(&origin)?;
        if matches!(source, Moving::Pane(_)) && ui.blocks_pane_drag() {
            return None;
        }
        let tab = match source {
            Moving::Tab(t) => t,
            Moving::Pane(p) => s.state.pane_tab(p)?,
        };
        let (_, t) = find(s, tab)?;
        let (layout, label) = match source {
            Moving::Tab(_) => (None, t.title(s.state.shown_pane(t)).to_owned()),
            Moving::Pane(p) if t.zoomed.is_none() => (
                Some((t.layout.clone(), *ui.zones.get(&Zone::Body(tab))?)),
                s.header_text(s.state.pane(p)?).0,
            ),
            Moving::Pane(_) => return None,
        };
        Some(Self {
            source,
            origin,
            tab,
            layout,
            label,
            over: None,
            point: [0.0; 2],
            preview: None,
        })
    }

    fn valid(&self, s: &S) -> bool {
        let Some((project, tab)) = find(s, self.tab) else {
            return false;
        };
        let Some(ui) = s.windows.get(&self.origin) else {
            return false;
        };
        if ui.modal()
            || (self.origin == Win::Main
                && !tab.floating()
                && s.state.current_project_id() != Some(project.id))
        {
            return false;
        }
        match &self.layout {
            Some((layout, rect)) => {
                tab.zoomed.is_none()
                    && *layout == tab.layout
                    && ui.zones.get(&Zone::Body(self.tab)) == Some(rect)
            }
            None => ui.zones.contains_key(&Zone::Tab(self.tab)),
        }
    }

    fn locate(&mut self, s: &S, point: Point, m: Metrics) {
        let ui = &s.windows[&self.origin];
        let [left, top, width, height] = ui.screen;
        self.point = point;
        self.over = Some(self.origin);
        if !inside([0.0, 0.0, width, height], point) {
            self.over = None;
            let [px, py] = [point[0] + left, point[1] + top];
            if cfg!(target_os = "macos")
                && let Some((win, target)) =
                    s.windows.iter().find(|(_, ui)| inside(ui.screen, [px, py]))
            {
                self.point = [px - target.screen[0], py - target.screen[1]];
                self.over = Some(*win);
            } else {
                let (width, height) = ui
                    .zones
                    .get(&Zone::Body(self.tab))
                    .map_or((width, height), |r| (r[2], r[3]));
                let bounds = WindowBounds {
                    x: f64::from(px - m.space_16()),
                    y: f64::from(py - m.space_16()),
                    width: f64::from(width),
                    height: f64::from(height + m.control_large()),
                };
                let can_open = find(s, self.tab)
                    .is_some_and(|(_, t)| !t.detached() || t.floating() || t.panes.len() > 1);
                self.preview = Some(Preview::new(
                    ui.screen,
                    can_open
                        .then_some(TabCmd::Drop(self.source, Destination::Window(Some(bounds)))),
                ));
                return;
            }
        }
        let target = &s.windows[&self.over.unwrap_or(self.origin)];
        self.preview = self.target(s, target, m).or_else(|| {
            if self.over != Some(self.origin) {
                return None;
            }
            let rect = match self.source {
                Moving::Pane(p) => {
                    let (layout, area) = self.layout.as_ref()?;
                    panes(layout, *area).find(|(id, _)| *id == p)?.1
                }
                Moving::Tab(id) => {
                    let mut r = *ui.zones.get(&Zone::Tab(id))?;
                    if let Some((_, x)) = ui.tab_drag {
                        let group = s.state.current_project()?.group_tabs(id);
                        let index = group.iter().position(|t| *t == id)?;
                        r[0] += super::tab_strip::position(index, r[2]) - x;
                    }
                    r
                }
            };
            Some(Preview::new(rect, None))
        });
    }

    fn strip(
        &self,
        s: &S,
        ui: &WindowUi,
        group: Option<GroupId>,
        area: Rect,
        m: Metrics,
    ) -> Option<Preview> {
        let (from, tab) = find(s, self.tab)?;
        let at = self.point;
        let project = s.state.current_project()?;
        if !s.state.can_move_into(from.id, project.id) {
            return Some(Preview::refused(area));
        }
        let selected = match group {
            Some(id) => project.groups()?.group(id)?.selected(),
            None => match s.main_tab() {
                Some(tab) => tab.id,
                None => {
                    return Some(Preview::new(
                        area,
                        Some(self.source.to(TabPlace::end(project.id))),
                    ));
                }
            },
        };
        let mut before = None;
        let mut x = area[0];
        for id in project.group_tabs(selected) {
            let [left, _, width, _] = *ui.zones.get(&Zone::Tab(id))?;
            if at[0] < left + width * 0.5 {
                before = Some(id);
                x = left;
                break;
            }
            x = left + width;
        }
        let command = match self.source {
            Moving::Tab(t) if project.group_tabs(selected).contains(&t) => return None,
            Moving::Tab(t) => TabCmd::DropTab(t, TabDrop::Into(selected, before), ui.previous_tab),
            Moving::Pane(_) => {
                if !tab.detached()
                    && tab.panes.len() == 1
                    && (before == Some(tab.id)
                        || ui
                            .zones
                            .get(&Zone::Tab(tab.id))
                            .is_some_and(|r| inside(*r, at)))
                {
                    return None;
                }
                TabCmd::Drop(
                    self.source,
                    Destination::Place(
                        TabPlace {
                            project: project.id,
                            before,
                        },
                        Some(selected),
                    ),
                )
            }
        };
        let line = [
            x - m.stroke(),
            area[1] + m.space_4(),
            m.focus_width(),
            area[3] - m.space_8(),
        ];
        Some(Preview::new(line, Some(command)))
    }
    fn target(&self, s: &S, ui: &WindowUi, m: Metrics) -> Option<Preview> {
        let (from, _) = find(s, self.tab)?;
        let at = self.point;
        for &id in s.floats.stack.iter().rev() {
            if let Some((p, t, _)) = s.state.tab_window(id)
                && let Some(&area) = ui.zones.get(&Zone::Body(t.id))
                && inside(area, at)
            {
                if !s.state.can_move_into(from.id, p.id) {
                    return Some(Preview::refused(area));
                }
                if let Moving::Pane(pane) = self.source
                    && t.zoomed.is_none()
                {
                    return pane_target(pane, &t.layout, area, at, m.space_16());
                }
                return None;
            }
        }
        for (&zone, &rect) in &ui.zones {
            if let Zone::Project(id, _) = zone
                && inside(rect, at)
            {
                return Some(if s.state.can_move_into(from.id, id) {
                    Preview::new(rect, Some(self.source.to(TabPlace::end(id))))
                } else {
                    Preview::refused(rect)
                });
            }
        }
        for (&zone, &area) in &ui.zones {
            if !inside(area, at) {
                continue;
            }
            match zone {
                Zone::Strip(group) => {
                    return self.strip(s, ui, group, area, m);
                }
                Zone::Body(id) => {
                    let (p, target) = find(s, id)?;
                    if !s.state.can_move_into(from.id, p.id) {
                        return Some(Preview::refused(area));
                    }
                    match self.source {
                        Moving::Pane(pane) if target.zoomed.is_none() => {
                            return pane_target(pane, &target.layout, area, at, m.space_16());
                        }
                        Moving::Tab(t) if !target.detached() => {
                            let siblings = p.group_tabs(t);
                            let mut rect = area;
                            let edge = edges(area, at)
                                .into_iter()
                                .map(|(edge, d, n)| (edge, d / n))
                                .filter(|(_, ratio)| *ratio < 0.3)
                                .min_by(|a, b| a.1.total_cmp(&b.1));
                            let drop = if let Some((edge, _)) = edge {
                                if siblings.contains(&id) && siblings.len() == 1 {
                                    return None;
                                }
                                let axis =
                                    usize::from(edge.axis() == muxy_app_core::Axis::Vertical);
                                rect[axis + 2] *= 0.5;
                                if matches!(edge, Direction::Right | Direction::Down) {
                                    rect[axis] += rect[axis + 2];
                                }
                                TabDrop::Split(id, edge)
                            } else if !siblings.contains(&id) {
                                TabDrop::Into(id, None)
                            } else {
                                return None;
                            };
                            return Some(Preview::new(
                                rect,
                                Some(TabCmd::DropTab(t, drop, ui.previous_tab)),
                            ));
                        }
                        _ => return None,
                    }
                }
                _ => {}
            }
        }
        None
    }
}

pub(crate) fn track(d: &mut Desktop, source: Moving, p: &Drag, tx: &mut Tx) -> bool {
    let win = Win::key(tx.window_key());
    if p.phase == Phase::Down {
        if let Moving::Pane(id) = source {
            crate::state::input::focus(d, id, tx);
        }
        d.model.gesture = Gesture::start(&d.model, win, source);
        return true;
    }
    let Some(mut drag) = d.model.gesture.take() else {
        return p.cancelled();
    };
    let active = drag.preview.is_some() || p.dx.hypot(p.dy) >= 4.0;
    let valid = !p.cancelled() && drag.source == source && drag.valid(&d.model);
    let m = Metrics::new(d.model.settings.appearance.interface_size.multiplier());
    if active && valid {
        drag.locate(&d.model, p.window_point(), m);
        tx.animated();
    }
    #[cfg(target_os = "macos")]
    if let Some(ghost) = &d.ghost {
        if active && valid && p.phase == Phase::Move && drag.over.is_none() {
            let label = drag.label.clone();
            let appearance = d.model.settings.appearance.clone();
            ghost.update(move |s, _| *s = (label, appearance));
            ghost.show();
        } else {
            ghost.hide();
        }
    }
    if valid && p.phase == Phase::Move {
        d.model.gesture = Some(drag);
    } else if valid && let Some(drop) = drag.preview {
        if drop.refused {
            dispatch(
                d,
                Msg::EditFailed(crate::state::messages::EditError::Change(
                    tr!("Tabs and panes move only between projects on the same computer.")
                        .into_owned(),
                )),
                tx,
            );
        } else if let Some(cmd) = drop.cmd {
            dispatch(d, Msg::Tab(win, cmd), tx);
            if let Moving::Pane(id) = source
                && let Some(tab) = d.model.state.pane_tab(id)
            {
                let owner = d
                    .model
                    .state
                    .pane_window(id)
                    .map(Win::Tab)
                    .filter(|w| d.model.windows.contains_key(w))
                    .unwrap_or(Win::Main);
                if let Some(ui) = d.model.windows.get_mut(&owner) {
                    ui.settle_pane = Some(id);
                    ui.settle_tab = Some(tab);
                }
                if let Win::Tab(w) = owner
                    && win != owner
                {
                    tx.focus_window(w.to_string());
                }
            }
        }
    }
    active || !valid
}

pub(super) fn fade(s: &S, source: Moving, view: El) -> El {
    if s.gesture
        .as_ref()
        .is_some_and(|g| g.preview.is_some() && g.source == source)
    {
        view.layer_opacity(UNFOCUSED_OPACITY)
    } else {
        view
    }
}

fn chip(label: &str, k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    row()
        .key("move-chip")
        .h(m.control())
        .w(m.tab_max())
        .px(m.space_8())
        .gap(m.space_6())
        .items_center()
        .fill(k.c.layer_02)
        .radius(k.radius.md)
        .border(m.stroke(), k.c.border_base)
        .inert()
        .child(Icon::Terminal.build(k, Size::Compact, k.c.text_accent))
        .child(Text::Label.truncated(k, label).min_w(0.0).shrink())
}

pub(super) fn overlay(mut root: El, s: &S, k: &Kit, cx: &Cx<Desktop>) -> El {
    let win = Win::key(cx.window_key());
    root = root.on_screen_layout(move |d: &mut Desktop, screen| {
        if let Some(ui) = d.model.windows.get_mut(&win) {
            ui.screen = screen;
        }
    });
    let Some(drag) = s.gesture.as_ref() else {
        return root;
    };
    let Some(preview) = &drag.preview else {
        return root;
    };
    let metrics = k.ext::<Metrics>();
    if drag.over == Some(win) {
        let [left, top, width, height] = preview.rect;
        let color = if preview.refused {
            k.c.danger.fg
        } else {
            k.c.bg_accent
        };
        let mark = el()
            .key("drop-mark")
            .absolute(left, top)
            .size(width, height)
            .inert();
        let mark = if width <= metrics.focus_width() {
            mark.fill(color)
        } else {
            mark.radius(k.radius.sm)
                .border(metrics.focus_width(), color)
                .fill(color.alpha(k.ext::<Colors>().accent_soft.a))
        };
        root = root.child(Token::Standard.apply(mark, cx));
    } else if cfg!(target_os = "macos") || drag.over.is_some() || win != drag.origin {
        return root;
    }
    let offset = metrics.space_16();
    let at = |p: f32, length: f32, limit: f32| {
        if p + offset + length <= limit {
            p + offset
        } else {
            (p - offset - length).clamp(0.0, (limit - length).max(0.0))
        }
    };
    let x = at(drag.point[0], metrics.tab_max(), cx.window_width());
    let y = at(drag.point[1], metrics.control(), cx.window_height());
    root.child(chip(&drag.label, k).absolute(x, y))
}

#[cfg(target_os = "macos")]
use muxy_app_core::settings::Appearance;

#[cfg(target_os = "macos")]
pub(crate) type Ghost = rune::OverlayHandle<(String, Appearance)>;

#[cfg(target_os = "macos")]
pub(crate) fn ghost(app: &mut rune::App<Desktop>, appearance: &Appearance) -> Ghost {
    use rune::{DisplayTarget, OverlayOptions, OverlayPlacement, OverlaySpec};
    let m = Metrics::new(appearance.interface_size.multiplier());
    let spec = OverlaySpec::new(
        "tab-drag",
        (m.tab_max(), m.control()),
        |(label, a): &(String, Appearance), cx| {
            let dark = cx.system_dark();
            let scheme = muxy_ui_next::theme::ColorScheme::named(a.theme(dark), dark);
            chip(
                label,
                &scheme.kit(Metrics::new(a.interface_size.multiplier())),
            )
        },
    )
    .options(OverlayOptions {
        placement: Some(OverlayPlacement::FollowPointer {
            offset: (m.space_16(), m.space_16()),
        }),
        display: DisplayTarget::UnderPointer,
        follow_pointer: true,
        ..Default::default()
    });
    app.overlay(spec, (String::new(), appearance.clone()))
}
