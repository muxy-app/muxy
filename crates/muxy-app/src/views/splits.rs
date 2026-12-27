use muxy_ui::{CachedRegion, Drawing, Measure, SplitAxis, SplitPane};
pub(crate) mod drag;
mod header;

pub(crate) use header::{HeaderWidths, Perform};

use muxy_ui::{
    Align, BorderWidth, Direction, Justify, Length, Paint, Radius, Sides, Space, Stack, TextStyle,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use muxy_app_core::{Axis, Branch, GroupId, Layout, PaneContent, ProjectId, Tab, TabGroup, TabId};
use muxy_ui::drag::Pointer;
use muxy_ui::runtime::{
    AnyElement, Bounds, Context, CursorStyle, FluentBuilder, IntoElement, MouseButton, Pixels,
    Point, Role, SharedString, Size, Window, WindowId, px,
};

use super::terminal::pane::PaneEvent;
use crate::l10n::tr;
use crate::model::AppModel;

#[derive(Clone, Default)]
pub(crate) struct SplitResizeState(Rc<RefCell<Option<SplitResize>>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SplitOwner {
    Tab(TabId),
    Groups(ProjectId),
}

struct SplitResize {
    window: WindowId,
    owner: SplitOwner,
    path: Vec<Branch>,
    axis: Axis,
    ratio: f32,
    pointer: Point<Pixels>,
    bounds: Bounds<Pixels>,
}

impl SplitResize {
    fn ratio_at(&self, pointer: Point<Pixels>) -> f32 {
        let (delta, extent) = match self.axis {
            Axis::Horizontal => (pointer.x - self.pointer.x, self.bounds.size.width),
            Axis::Vertical => (pointer.y - self.pointer.y, self.bounds.size.height),
        };
        (self.ratio + f32::from(delta) / (f32::from(extent) - 1.0).max(1.0)).clamp(0.15, 0.85)
    }

    fn apply(&self, model: &mut AppModel, pointer: Point<Pixels>) -> bool {
        let ratio = self.ratio_at(pointer);
        match self.owner {
            SplitOwner::Tab(tab) => {
                model.tab_shown(tab) && model.state.set_ratio(tab, &self.path, ratio).is_ok()
            }
            SplitOwner::Groups(project) => {
                model.state.current_project_id() == Some(project)
                    && model
                        .state
                        .set_group_ratio(project, &self.path, ratio)
                        .is_ok()
            }
        }
    }
}

impl SplitResizeState {
    pub(crate) fn active(&self) -> bool {
        self.0.borrow().is_some()
    }
    pub(crate) fn end(&self) -> bool {
        self.0.borrow_mut().take().is_some()
    }
    fn source(&self) -> Option<WindowId> {
        self.0.borrow().as_ref().map(|resize| resize.window)
    }

    pub(super) fn cursor(&self, window: &Window) -> Option<CursorStyle> {
        self.0
            .borrow()
            .as_ref()
            .filter(|resize| resize.window == window.window_handle().window_id())
            .map(|resize| resize_cursor(resize.axis))
    }
}

fn resize_cursor(axis: Axis) -> CursorStyle {
    match axis {
        Axis::Horizontal => CursorStyle::ResizeLeftRight,
        Axis::Vertical => CursorStyle::ResizeUpDown,
    }
}

pub(crate) fn render(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let tab = model.tab(model.active_tab()?)?;
    let project = model.state.current_project()?;
    let content = match project.groups() {
        Some(groups) => {
            let width = model.main_content.get().map_or_else(
                || {
                    f32::from(super::titlebar::content_size(window).width)
                        - model.sidebar_width()
                        - super::rail::width(model)
                },
                |bounds| f32::from(bounds.size.width),
            );
            let space = (width, window.scale_factor());
            group_node(groups.layout(), Vec::new(), project.id, space, model, cx)
        }
        None => tab_content(tab, model, cx),
    };
    let owner = cx.weak_entity();
    Some(
        split_container(model, cx)
            .child(content)
            .child(Measure::bounds_changes(
                &model.style(),
                model.main_content.clone(),
                cx.entity_id(),
            ))
            .move_drag(
                move |source, cx| {
                    owner.upgrade().is_some_and(|entity| {
                        let model = entity.read(cx);
                        model.tab_drag.pending() && source == model.window.window_id()
                    })
                },
                cx.processor(AppModel::tab_pointer),
            )
            .into_any_element(),
    )
}

pub(crate) fn tab_window_body(
    tab: &Tab,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    split_container(model, cx)
        .child(tab_content(tab, model, cx))
        .into_any_element()
}

fn split_container(model: &AppModel, cx: &Context<AppModel>) -> Stack {
    let resize = model.split_resize.clone();
    Stack::block(&model.style()).relative().fill().move_drag(
        move |source, _| resize.source() == Some(source),
        cx.processor(AppModel::split_resize_pointer),
    )
}

impl AppModel {
    fn split_resize_pointer(
        &mut self,
        pointer: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Pointer::Moved(at) = pointer {
            let state = self.split_resize.clone();
            let resize = state.0.borrow();
            let Some(resize) = resize.as_ref() else {
                return false;
            };
            if resize.apply(self, at) {
                cx.notify();
                return true;
            }
        }
        self.finish_split_resize(window.window_handle().window_id(), cx)
    }

    pub(crate) fn finish_split_resize(&mut self, window: WindowId, cx: &mut Context<Self>) -> bool {
        if self.split_resize.source() != Some(window) {
            return false;
        }
        self.split_resize.end();
        self.save_split_resize(cx);
        true
    }
}

fn tab_content(tab: &Tab, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let id = tab.id;
    let content = match tab.zoomed {
        Some(zoomed) => zoomed_frame(zoomed, tab, model, cx),
        None => node(&tab.layout, tab, Vec::new(), model, cx),
    };
    let geometry = model.layout_drag.geometry.clone();
    Stack::block(&model.style())
        .relative()
        .fill()
        .child(content)
        .child(Measure::tab(&model.style(), id, move |placement| {
            geometry.set(placement);
        }))
        .into_any_element()
}

fn group_node(
    layout: &Layout<GroupId>,
    path: Vec<Branch>,
    project: ProjectId,
    (width, scale): (f32, f32),
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    match layout {
        Layout::Leaf(id) => model
            .state
            .current_project()
            .and_then(|project| project.groups())
            .and_then(|groups| groups.group(*id))
            .and_then(|group| group_element(group, width, model, cx))
            .unwrap_or_else(|| Stack::block(&model.style()).fill().into_any_element()),
        Layout::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let mut first_path = path.clone();
            first_path.push(Branch::First);
            let mut second_path = path.clone();
            second_path.push(Branch::Second);
            let area = Bounds::new(Point::default(), Size::new(px(width), px(width)));
            let [a, _, b] = SplitPane::bounds(area, split_axis(*axis), *ratio, scale);
            let [a, b] = [a, b].map(|child| (f32::from(child.size.width), scale));
            let first = group_node(first, first_path, project, a, model, cx);
            let second = group_node(second, second_path, project, b, model, cx);
            split(
                SplitOwner::Groups(project),
                path,
                *axis,
                *ratio,
                [first, second],
                model,
            )
        }
    }
}

fn group_element(
    group: &TabGroup,
    width: f32,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let tab = model.tab(group.selected())?;
    Some(
        Stack::new(&model.style())
            .direction(Direction::Column)
            .test_selector(move || format!("tab-group-{}", group.id()))
            .fill()
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .child(super::tab_strip::group_strip(group, width, model, cx))
            .child(
                Stack::block(&model.style())
                    .height(Length::px(1.0))
                    .fixed()
                    .background(Paint::Border),
            )
            .child(
                Stack::block(&model.style())
                    .relative()
                    .flexible()
                    .min_height(Length::ZERO)
                    .clip(true)
                    .child(tab_content(tab, model, cx)),
            )
            .into_any_element(),
    )
}

fn zoomed_frame(
    pane: muxy_app_core::PaneId,
    tab: &Tab,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let radius = model.metrics.radius_lg();
    let background = model.theme.bg;
    let header_above = model.header_above_frame(pane);
    let frame = Stack::new(&model.style())
        .test_selector(|| "zoomed-pane-frame".into())
        .relative()
        .fill()
        .min_width(Length::ZERO)
        .min_height(Length::ZERO)
        .border_width(
            Sides::ALL,
            BorderWidth::px(f32::from(model.metrics.spacing7())),
        )
        .border_paint(background)
        .when(header_above, |frame| {
            frame.border_width(Sides::TOP, BorderWidth::px(0.0))
        })
        .child(
            Drawing::new(&model.style(), move |bounds, drawing| {
                drawing.outline(
                    bounds.dilate(radius),
                    radius * 2.0,
                    BorderWidth::px(f32::from(radius + px(1.0))),
                    false,
                    background,
                );
            })
            .fill()
            .into_element()
            .absolute(),
        )
        .child(
            Stack::new(&model.style())
                .relative()
                .fill()
                .min_width(Length::ZERO)
                .min_height(Length::ZERO)
                .child(
                    Stack::new(&model.style())
                        .fill()
                        .min_width(Length::ZERO)
                        .min_height(Length::ZERO)
                        .radius(Radius::px(f32::from(radius)))
                        .border_width(Sides::ALL, BorderWidth::Hairline)
                        .border_paint(Paint::BorderSolid)
                        .shadow(muxy_ui::Elevation::Elevated)
                        .clip(true)
                        .child(pane_element(pane, tab, model, cx)),
                )
                .children(corner_covers(header_above, model)),
        );
    if !header_above {
        return frame.into_any_element();
    }
    let group = SharedString::from(format!("zoomed-pane-{pane}"));
    Stack::new(&model.style())
        .direction(Direction::Column)
        .group(group.clone())
        .fill()
        .min_width(Length::ZERO)
        .min_height(Length::ZERO)
        .children(
            tab.panes
                .iter()
                .find(|candidate| candidate.id == pane)
                .map(|pane| header::header(pane, tab, group, model, cx)),
        )
        .child(
            Stack::new(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .min_height(Length::ZERO)
                .child(frame),
        )
        .into_any_element()
}

fn corner_covers(square_top: bool, model: &AppModel) -> Vec<AnyElement> {
    let radius = model.metrics.radius_lg();
    let background = model.theme.bg;
    [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .filter(|(_, bottom)| *bottom || !square_top)
        .map(|(right, bottom)| {
            let corner = Stack::block(&model.style())
                .absolute()
                .size(radius)
                .clip(true);
            let corner = if right {
                corner.right(Length::ZERO)
            } else {
                corner.left(Length::ZERO)
            };
            let corner = if bottom {
                corner.bottom(Length::ZERO)
            } else {
                corner.top(Length::ZERO)
            };
            corner
                .child(
                    Drawing::new(&model.style(), move |bounds, drawing| {
                        let mut circle = bounds;
                        circle.size = circle.size + circle.size;
                        if right {
                            circle.origin.x -= radius;
                        }
                        if bottom {
                            circle.origin.y -= radius;
                        }
                        drawing.outline(
                            circle.dilate(radius),
                            radius * 2.0,
                            BorderWidth::px(f32::from(radius)),
                            false,
                            background,
                        );
                    })
                    .fill()
                    .into_element(),
                )
                .into_any_element()
        })
        .collect()
}

fn node(
    layout: &Layout,
    tab: &Tab,
    path: Vec<Branch>,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let (axis, ratio, first, second) = match layout {
        Layout::Split {
            axis,
            ratio,
            first,
            second,
        } => (axis, ratio, first, second),
        Layout::Leaf(id) => {
            return pane_element(*id, tab, model, cx);
        }
    };
    let mut first_path = path.clone();
    first_path.push(Branch::First);
    let mut second_path = path.clone();
    second_path.push(Branch::Second);
    let first = node(first, tab, first_path, model, cx);
    let second = node(second, tab, second_path, model, cx);
    split(
        SplitOwner::Tab(tab.id),
        path,
        *axis,
        *ratio,
        [first, second],
        model,
    )
}

fn split(
    owner: SplitOwner,
    path: Vec<Branch>,
    axis: Axis,
    ratio: f32,
    children: [AnyElement; 2],
    model: &AppModel,
) -> AnyElement {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    let state = model.split_resize.clone();
    let (id, selector) = match owner {
        SplitOwner::Tab(tab) => (
            format!("split-{tab}-{path:?}"),
            format!("split-divider-{path:?}"),
        ),
        SplitOwner::Groups(project) => (
            format!("group-split-{project}-{path:?}"),
            format!("group-divider-{path:?}"),
        ),
    };
    let grip = model.metrics.resize_handle_hit_area();
    let hit = Stack::block(&model.style())
        .id(SharedString::from(id))
        .test_selector(move || selector.clone())
        .absolute()
        .block_mouse_except_scroll()
        .over_scroll_bars()
        .cursor(resize_cursor(axis))
        .when(!model.webviews.panes.is_empty(), |hit| {
            hit.child(model.webview_grip(None, resize_cursor(axis)))
        })
        .on_press(MouseButton::Left, move |event, window, cx| {
            *state.0.borrow_mut() = Some(SplitResize {
                window: window.window_handle().window_id(),
                owner,
                path: path.clone(),
                axis,
                ratio,
                pointer: event.position,
                bounds: bounds.get(),
            });
            window.refresh();
            cx.stop_propagation();
        });
    let offset = px(-ratio) - (grip - px(1.0)) * 0.5;
    let hit = match axis {
        Axis::Horizontal => hit
            .left(Length::relative(ratio))
            .margin(Sides::LEFT, offset)
            .top(Length::ZERO)
            .width(grip)
            .height(Length::FULL),
        Axis::Vertical => hit
            .top(Length::relative(ratio))
            .margin(Sides::TOP, offset)
            .left(Length::ZERO)
            .height(grip)
            .width(Length::FULL),
    };
    let row = match owner {
        SplitOwner::Tab(tab) if model.tab(tab).is_some_and(|tab| tab.window.is_none()) => {
            model.buttons_over_panes()
        }
        _ => None,
    };
    SplitPane::with_divider(
        &model.style(),
        split_axis(axis),
        ratio,
        Paint::BorderSolid,
        children,
        move |bounds| measured.set(bounds),
        move |line| below_buttons(line, axis, row),
    )
    .into_element()
    .child(hit)
    .into_any_element()
}

fn below_buttons(
    mut line: Bounds<Pixels>,
    axis: Axis,
    row: Option<Size<Pixels>>,
) -> Bounds<Pixels> {
    if let Some(row) = row
        && axis == Axis::Horizontal
        && line.top() < row.height
        && line.left() < row.width
    {
        let cut = (row.height - line.top()).min(line.size.height);
        line.origin.y += cut;
        line.size.height -= cut;
    }
    line
}

fn split_axis(axis: Axis) -> SplitAxis {
    match axis {
        Axis::Horizontal => SplitAxis::Horizontal,
        Axis::Vertical => SplitAxis::Vertical,
    }
}

fn split_bounds(
    bounds: Bounds<Pixels>,
    axis: Axis,
    ratio: f32,
    scale_factor: f32,
) -> [Bounds<Pixels>; 3] {
    SplitPane::bounds(bounds, split_axis(axis), ratio, scale_factor)
}

fn pane_name(content: &PaneContent, title: &str) -> SharedString {
    let kind = match content {
        PaneContent::Terminal { .. } => tr!("Terminal"),
        PaneContent::Settings => tr!("Settings"),
        PaneContent::Webview(_) => tr!("Extension"),
        PaneContent::Browser(_) => tr!("Browser"),
        PaneContent::Servers => tr!("Servers"),
    };
    if title.is_empty() || title == kind.as_ref() {
        kind
    } else {
        tr!("%@: %@", kind.as_ref(), title)
    }
}

fn pane_state(focused: bool, zoomed: bool) -> Option<SharedString> {
    super::sidebar::describe([
        focused.then(|| tr!("Focused")),
        zoomed.then(|| tr!("Zoomed")),
    ])
}

const UNFOCUSED_DIM: f32 = 0.35;

fn pane_element(
    id: muxy_app_core::PaneId,
    tab: &Tab,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let pane = tab.panes.iter().find(|pane| pane.id == id);
    let name = pane.map_or_else(
        || tr!("Pane"),
        |pane| {
            let title = match pane.content {
                PaneContent::Browser(_) => model.browser_title(id, cx),
                _ => None,
            };
            pane_name(&pane.content, title.unwrap_or(&pane.title))
        },
    );
    let group = SharedString::from(format!("pane-{id}"));
    let dimmed =
        model.active_pane().is_some_and(|active| active != id) && model.visible_panes().len() > 1;
    let actions = model.grids.contains_key(&id).then(|| {
        muxy_ui::accessibility::action(
            &model.style(),
            SharedString::from(format!("pane-actions-{id}")),
            tr!("Actions for %@", name.as_ref()),
            cx.listener(move |model, position, _, cx| {
                if let Some(pane) = model.terminal(&id) {
                    pane.view
                        .update(cx, |_, cx| cx.emit(PaneEvent::ContextMenu(*position)));
                }
            }),
        )
    });
    let header =
        pane.filter(|pane| model.pane_header_shown(pane, tab) && !model.header_above_frame(id));
    let ruled = header.is_some_and(|pane| pane.content == PaneContent::Settings);
    Stack::new(&model.style())
        .direction(Direction::Column)
        .id(group.clone())
        .test_selector(move || format!("pane-{id}"))
        .group(group.clone())
        .role(Role::Group)
        .label(name)
        .when_some(
            pane_state(model.active_pane() == Some(id), tab.zoomed == Some(id)),
            Stack::description,
        )
        .relative()
        .fill()
        .min_width(Length::ZERO)
        .min_height(Length::ZERO)
        .children(actions)
        .when_some(header, |element, pane| {
            element.child(header::header(pane, tab, group, model, cx))
        })
        .child(
            Stack::new(&model.style())
                .relative()
                .flexible()
                .min_width(Length::ZERO)
                .min_height(Length::ZERO)
                .when(ruled, |content| {
                    content
                        .border_width(Sides::TOP, BorderWidth::Hairline)
                        .border_paint(Paint::Border)
                })
                .child(pane_content(id, model, cx))
                .when(dimmed, |content| {
                    content.child(
                        Stack::block(&model.style())
                            .test_selector(move || format!("pane-dim-{id}"))
                            .absolute()
                            .inset(Sides::ALL, Length::ZERO)
                            .background(
                                header::surface(id, model, cx)
                                    .background
                                    .opacity(UNFOCUSED_DIM),
                            ),
                    )
                }),
        )
        .into_any_element()
}

fn pane_content(id: muxy_app_core::PaneId, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    if model.state.is_settings_pane(id)
        && let Some(settings) = &model.settings_tab
    {
        return Stack::block(&model.style())
            .fill()
            .on_press_capture(cx.listener(move |model, _, _, cx| model.focus_pane(id, cx)))
            .child(settings.root.clone())
            .into_any_element();
    }
    if let Some(surface) = model.webviews.panes.get(&id) {
        return surface.view.clone().into_any_element();
    }
    if let Some(view) = model.browser_view(id) {
        return view.clone().into_any_element();
    }
    if model.state.browser(id).is_some() {
        let reason = model.browser_unavailable(id).unwrap_or_default();
        return Stack::block(&model.style())
            .fill()
            .id(SharedString::from(format!("browser-placeholder-{id}")))
            .test_selector(|| "browser-placeholder".into())
            .on_press(
                MouseButton::Left,
                cx.listener(move |model, _, window, cx| {
                    model.focus_pane(id, cx);
                    model.focus_active(window, cx);
                }),
            )
            .child(super::browser::placeholder(
                &reason,
                !model.browser_enabled(),
                &model.style(),
            ))
            .into_any_element();
    }
    if let Some(descriptor) = model
        .state
        .projects()
        .iter()
        .flat_map(|p| &p.tabs)
        .flat_map(|t| &t.panes)
        .find_map(|pane| match &pane.content {
            PaneContent::Webview(descriptor) if pane.id == id => Some(descriptor),
            _ => None,
        })
    {
        return Stack::block(&model.style())
            .fill()
            .background(Paint::Bg)
            .id(SharedString::from(format!("webview-placeholder-{id}")))
            .test_selector(|| "webview-placeholder".into())
            .on_press(
                MouseButton::Left,
                cx.listener(move |model, _, window, cx| {
                    model.focus_pane(id, cx);
                    model.focus_active(window, cx);
                }),
            )
            .child(super::webview::placeholder(
                &descriptor.owner,
                &descriptor.kind,
                &model.style(),
            ))
            .into_any_element();
    }
    let Some(pane) = model.grids.get(&id) else {
        return Stack::block(&model.style()).fill().into_any_element();
    };
    let offline = model.state.pane_server(id).filter(|server| {
        !server.is_local()
            && model.status_of(*server) != crate::model::ServerStatus::Connected
            && pane.view.read(cx).displayed_grid().is_none()
    });
    let terminal = CachedRegion::full_size(pane.view.clone());
    let Some(server) = offline else {
        return terminal;
    };
    Stack::block(&model.style())
        .relative()
        .fill()
        .child(terminal)
        .child(offline_notice(id, server, model, cx))
        .into_any_element()
}

fn offline_notice(
    id: muxy_app_core::PaneId,
    server: muxy_app_core::ServerId,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let name = model.server_label(server);
    let connecting = model.status_of(server) != crate::model::ServerStatus::Disconnected;
    let text = if connecting {
        tr!("Connecting to %@…", &name)
    } else {
        tr!("%@ is disconnected", &name)
    };
    Stack::new(&model.style())
        .direction(Direction::Column)
        .test_selector(move || format!("pane-offline-{id}"))
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(Space::S4)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .child(muxy_ui::accessibility::label(
            SharedString::from(format!("pane-offline-text-{id}")),
            text,
        ))
        .when(!connecting, |notice| {
            notice.child(
                Stack::block(&model.style())
                    .test_selector(move || format!("pane-connect-{id}"))
                    .child(
                        muxy_ui::controls::Button::new(
                            &model.style(),
                            format!("settings-button-pane-connect-{id}"),
                            &tr!("Connect"),
                        )
                        .on_activate(cx.listener(
                            move |model, _, _, cx| {
                                model.connect_server(server, cx);
                                cx.notify();
                            },
                        )),
                    ),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_says_what_it_shows_and_its_title_when_that_adds_anything() {
        let terminal = PaneContent::Terminal { session: None };
        assert_eq!(pane_name(&terminal, "Terminal").as_ref(), "Terminal");
        assert_eq!(pane_name(&terminal, "").as_ref(), "Terminal");
        assert_eq!(pane_name(&terminal, "vim").as_ref(), "Terminal: vim");
    }

    #[test]
    fn a_pane_says_whether_it_is_focused_or_zoomed() {
        assert_eq!(pane_state(false, false), None);
        assert_eq!(pane_state(true, false), Some("Focused".into()));
        assert_eq!(pane_state(false, true), Some("Zoomed".into()));
        assert_eq!(pane_state(true, true), Some("Focused, Zoomed".into()));
    }
}
