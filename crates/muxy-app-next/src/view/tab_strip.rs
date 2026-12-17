use super::move_drag::{self, Zone};
use crate::state::moves::Moving;
use muxy_app_core::{TabGroup, TabId, TabSide};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::{
    Tooltip,
    motion::Token,
    theme::{parse_hex, tinted_surface},
};
use rune::{Color, Cursor, Drag, Phase, Tx, el, memo};

use super::{
    Button, Cx, Desktop, El, Icon, Kit, Metrics, Msg, PaneContent, ProjectStatus, S, Tab, TabCmd,
    Text, Win, activity, dispatch, row, tr,
};

pub(super) fn build(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    group: Option<&TabGroup>,
    stack: &mut super::OverlayStack<Desktop>,
) -> El {
    let m = k.ext::<Metrics>();
    let key = group.map_or_else(
        || "tab-strip".to_owned(),
        |g| format!("group-strip-{}", g.id()),
    );
    let mut root = row()
        .key(&key)
        .w_full()
        .h(m.control_large())
        .items_center()
        .fill(k.c.bg_base);
    let Some(project) = s.state.current_project().filter(|p| {
        p.status() != ProjectStatus::Missing && p.groups().is_some() == group.is_some()
    }) else {
        return root;
    };
    let tabs: Vec<_> = group.map_or_else(
        || project.listed_tabs().collect(),
        |group| {
            group
                .tabs()
                .iter()
                .filter_map(|id| project.tabs.iter().find(|t| t.id == *id))
                .collect()
        },
    );
    let count = f32::from(u16::try_from(tabs.len()).unwrap_or(u16::MAX));
    let width = cx.layout_size(&key).map_or(cx.window_width(), |r| r[0]);
    let available = (width - m.control_medium() - m.space_8()).max(0.0);
    let cell = (available / count.max(1.0)).clamp(m.tab_min(), m.tab_max());
    let selected = group
        .map(TabGroup::selected)
        .or_else(|| s.main_tab().map(|t| t.id));
    let mut track = row().w(count * cell).h_full();
    let Some(ui) = s.windows.get(&Win::Main) else {
        return root;
    };
    let numbered = s.hints.visible.then(|| s.navigation_tabs());
    let mut lifted = None;
    for (i, tab) in tabs.into_iter().enumerate() {
        let home = position(i, cell);
        let id = tab.id;
        let drag = ui.tab_drag.filter(|(t, _)| *t == id);
        let left = drag.map_or(home, |(_, x)| x);
        let slot = row().w(cell).h_full().absolute(left, 0.0).child(cell_view(
            s,
            k,
            cx,
            tab,
            cell,
            Some(id) == selected,
            numbered.as_deref(),
        ));
        let slot = Zone::Tab(id).watch(super::tab_menu::attach(s, project, tab, slot, stack));
        if drag.is_some() {
            track.push_child(
                el().absolute(home, 0.0)
                    .w(cell)
                    .h_full()
                    .fill(k.c.hover)
                    .inert(),
            );
            lifted = Some(Token::Instant.apply(move_drag::fade(s, Moving::Tab(id), slot), cx));
        } else if ui.settle_tab == Some(id) {
            track.push_child(Token::Emphasized.apply(slot, cx));
        } else if ui.animate_tabs {
            track.push_child(Token::Standard.apply(slot, cx));
        } else {
            track.push_child(slot);
        }
    }
    track.extend_children(lifted);

    let plus = new_tab(s, k, group, &key);
    let overflow = available < m.tab_min() * count;
    let mut plus = Some(plus);
    if group.is_some() && overflow {
        track = row()
            .h_full()
            .items_center()
            .child(track)
            .children(plus.take());
    }
    let list = if overflow {
        row()
            .h_full()
            .min_w(0.0)
            .grow(1.0)
            .flex_basis(0.0)
            .scroll_x()
            .scroll_x_wheel(true)
            .child(track)
    } else {
        track
    };
    root = root.child(
        list.key(format!("{key}-scroll"))
            .role("tablist")
            .label(tr!("Tabs")),
    );
    Zone::Strip(group.map(TabGroup::id)).watch(root.children(plus))
}

fn new_tab(s: &S, k: &Kit, group: Option<&TabGroup>, key: &str) -> El {
    let m = k.ext::<Metrics>();
    let anchor = group.and_then(|g| g.tabs().last()).copied();
    let mut help = Tooltip::new(tr!("New Tab"));
    if let Some(chord) = s.settings.keymap.chord(ShortcutId::NewTab) {
        help = help.shortcut(chord.as_str());
    }
    let plus = Button::toolbar(
        k,
        Icon::Plus,
        tr!("New Tab"),
        m.control_medium(),
        m.icon_md(),
    )
    .key(format!("{key}-new"))
    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
        let cmd = anchor.map_or(TabCmd::New, |t| TabCmd::Beside(t, TabSide::Right));
        act(d, cmd, tx);
    });
    help.build(plus).mx(m.space_4())
}

pub(super) fn act(d: &mut Desktop, cmd: TabCmd, tx: &mut Tx) {
    dispatch(d, Msg::Tab(Win::Main, cmd), tx);
    if let Some(pane) = d
        .model
        .windows
        .get(&Win::Main)
        .and_then(crate::state::window::WindowUi::focused_pane)
    {
        tx.focus(format!("pane-{pane}"), false);
    }
}

fn select(d: &mut Desktop, id: TabId, tx: &mut Tx) {
    let previous = d
        .model
        .state
        .current_project()
        .and_then(|p| p.groups()?.group_of(id))
        .map(TabGroup::selected)
        .or_else(|| d.model.main_tab().map(|t| t.id));
    d.model.windows.entry(Win::Main).or_default().previous_tab = previous.filter(|t| *t != id);
    act(d, TabCmd::Select(id), tx);
}

fn interactive_cell(id: TabId, title: &str, width: f32, selected: bool) -> El {
    row()
        .role("tab")
        .label(title)
        .a11y_selected(selected)
        .w(width)
        .h_full()
        .items_center()
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .clip_rounded(0.0)
        .focusable(false)
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            select(d, id, tx);
        })
        .press_on_down()
        .on_drag(move |d: &mut Desktop, drag, tx| {
            reorder(d, id, drag, tx);
            move_drag::track(d, Moving::Tab(id), drag, tx);
        })
        .on_middle_press(move |d: &mut Desktop, tx: &mut Tx| act(d, TabCmd::Close(id), tx))
}

#[allow(
    clippy::too_many_lines,
    reason = "Cell rendering and memo dependencies stay together"
)]
fn cell_view(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    tab: &Tab,
    width: f32,
    selected: bool,
    numbered: Option<&[TabId]>,
) -> El {
    let hint = numbered.and_then(|tabs| {
        let i = tabs.iter().position(|id| *id == tab.id)?;
        s.hint(*ShortcutId::TABS.get(i)?)
    });
    let hint = hint.as_deref();
    let m = k.ext::<Metrics>();
    let id = tab.id;
    let shown = s.state.shown_pane(tab);
    let pane = tab.displayed_pane(shown);
    let title = tab
        .custom_title
        .as_deref()
        .or_else(|| pane.and_then(|p| s.browser_title(p.id)))
        .unwrap_or_else(|| tab.title(shown));
    let bell = tab.panes.iter().any(|p| s.bells.contains(&p.id));
    let agent = pane.and_then(|p| s.provider(p));
    let focused = selected
        && s.active(Win::Main)
            .is_some_and(|id| tab.layout.contains(id));
    let badge = s.badge(&tab.panes);
    let content = pane.map(|p| &p.content);
    let kind = content.map(std::mem::discriminant);
    let color = tab.color.as_ref().map(muxy_app_core::Color::as_str);
    let kcolors = [
        k.c.bg_base,
        k.c.text_base,
        k.c.text_muted,
        k.c.bg_accent,
        k.c.danger.fg,
        k.c.warning.fg,
    ];
    let extension = pane
        .filter(|_| !tab.pinned && !bell)
        .and_then(|p| s.host.icons.get(&p.id));
    let favicon = pane
        .and_then(|p| s.browsers.get(&p.id))
        .and_then(|i| i.icon.as_ref())
        .filter(|_| !tab.pinned)
        .or_else(|| extension.and_then(|(_, p)| p.as_ref()));
    let version = (
        (
            title,
            favicon.map(rune::Pixels::signature),
            extension.map(|(i, _)| format!("{i:?}")),
        ),
        color,
        width.to_bits(),
        m.multiplier().to_bits(),
        (agent, badge, bell, hint),
        (selected, focused, tab.pinned, kind, tab.uses_proxy()),
        kcolors,
        muxy_core::l10n::language()
            .as_ref()
            .map(std::sync::Arc::as_ptr),
    );
    memo(format!("tab-cell-{id}"), version, || {
        let compact = width < m.tab_with_title();
        let ink = if selected {
            k.c.text_base
        } else {
            k.c.text_muted
        };
        let (icon, tint) = symbol(k, tab, agent, bell, content, ink);
        let icon = extension.map_or(icon, |(i, _)| *i);
        let mut glyph = hint.map_or_else(
            || {
                badge.glyph(
                    favicon.map_or_else(
                        || icon.glyph(m.icon_md(), tint),
                        |p| el().size(m.icon_md(), m.icon_md()).pixels(p),
                    ),
                    k,
                    cx,
                )
            },
            |label| muxy_ui_next::shortcut_badge(k, label, m.icon_md()),
        );
        if compact && !tab.pinned {
            glyph = glyph.group_opacity(1.0, 0.0);
        }
        let mut cell = interactive_cell(id, title, width, selected);
        if let Some(color) = color.and_then(parse_hex) {
            cell = cell.fill(tinted_surface(k.c.bg_base, color, selected));
        } else if selected {
            cell = cell.fill(k.c.layer_01);
        }
        let description = [
            tab.pinned.then(|| tr!("Pinned")),
            badge.description(),
            bell.then(|| tr!("Bell")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        if !description.is_empty() {
            cell = cell.description(description);
        }
        if compact {
            cell = cell.center().child(glyph).help(title);
        } else {
            cell = cell
                .pl(m.space_12())
                .pr(m.control() + m.stroke())
                .gap(m.space_6())
                .child(glyph)
                .child(
                    Text::Body
                        .truncated(k, title)
                        .font(m.popover_text(if selected {
                            k.ty.body_medium
                        } else {
                            k.ty.body
                        }))
                        .color(ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink(),
                );
        }
        if !tab.pinned {
            cell = cell.child(close(k, id, title, selected, compact, width));
        }
        edges(cell, k, focused)
    })
}

fn symbol(
    k: &Kit,
    tab: &Tab,
    agent: Option<muxy_protocol::AgentProvider>,
    bell: bool,
    content: Option<&PaneContent>,
    ink: Color,
) -> (Icon, Color) {
    let icon = if let Some(agent) = agent.filter(|_| !tab.pinned) {
        activity::provider(agent)
    } else if bell {
        Icon::Bell
    } else if tab.pinned {
        Icon::Pin
    } else if matches!(content, Some(PaneContent::Settings)) {
        Icon::Settings
    } else if matches!(content, Some(PaneContent::Browser(_))) {
        Icon::Globe
    } else if matches!(content, Some(PaneContent::Webview(_))) {
        Icon::Puzzle
    } else if tab.uses_proxy() {
        Icon::Network
    } else {
        Icon::Terminal
    };
    let tint = if matches!(icon, Icon::Bell | Icon::Network) {
        k.c.bg_accent
    } else {
        ink
    };
    (icon, icon.brand(tint))
}

fn edges(cell: El, k: &Kit, focused: bool) -> El {
    let m = k.ext::<Metrics>();
    let (stroke, underline) = (m.stroke(), m.stroke() + m.stroke());
    let (divider, accent) = (k.c.border_muted, k.c.bg_accent);
    cell.shape_with(move |[w, h], _| {
        let edges = rune::Shape::default().rect([w - stroke, 0.0, stroke, h], divider);
        if focused {
            edges.rect([0.0, h - underline, w - stroke, underline], accent)
        } else {
            edges
        }
    })
}

fn close(k: &Kit, id: TabId, title: &str, selected: bool, compact: bool, width: f32) -> El {
    let m = k.ext::<Metrics>();
    let x = if compact {
        (width - m.icon_md()) * 0.5
    } else {
        width - m.stroke() - m.space_10() - m.icon_md()
    };
    let name = tr!("Close %@", title);
    let mut close = row()
        .role("button")
        .label(name.clone())
        .help(name)
        .tab_always(true)
        .press_on_return()
        .absolute(x, 0.0)
        .w(m.icon_md())
        .h_full()
        .center()
        .cursor(Cursor::Pointer)
        .child(
            row()
                .size(m.icon_md(), m.icon_md())
                .center()
                .hover_fill(k.c.hover)
                .radius(k.radius.sm)
                .child(Icon::X.glyph(m.icon_xs(), k.c.icon_muted)),
        )
        .key(format!("close-tab-{id}"))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| act(d, TabCmd::Close(id), tx));
    if !selected || compact {
        close = close.group_opacity(0.0, 1.0);
    }
    close
}

pub(super) fn position(index: usize, width: f32) -> f32 {
    f32::from(u16::try_from(index).unwrap_or(u16::MAX)) * width
}

fn reorder(d: &mut Desktop, id: TabId, drag: &mut Drag, tx: &mut Tx) {
    let ui = d.model.windows.entry(Win::Main).or_default();
    let Some(project) = d
        .model
        .state
        .current_project()
        .filter(|p| p.status() == ProjectStatus::Available)
    else {
        ui.tab_drag = None;
        return;
    };
    let tabs = project.group_tabs(id);
    let Some(i) = tabs.iter().position(|t| *t == id) else {
        ui.tab_drag = None;
        return;
    };
    let width = drag.w;
    match drag.phase {
        Phase::Down => {
            drag.data = position(i, width);
            ui.settle_tab = None;
        }
        Phase::Move => {
            if ui.tab_drag.is_none() && drag.dx.hypot(drag.dy) < 4.0 {
                return;
            }
            let left = drag.data + drag.dx;
            let strip = (0.0..drag.h).contains(&(drag.start_y + drag.dy));
            ui.tab_drag = Some((
                id,
                if strip {
                    left.clamp(0.0, position(tabs.len() - 1, width))
                } else {
                    position(i, width)
                },
            ));
            let x = left + drag.start_x;
            if strip
                && let Some((_, &to)) = tabs.iter().enumerate().find(|(j, _)| {
                    let offset = x - position(*j, width);
                    (0.0..width).contains(&offset)
                        && (i < *j && offset >= width * 0.5 || i > *j && offset <= width * 0.5)
                })
            {
                act(d, TabCmd::Move(id, to), tx);
            }
            tx.animated();
        }
        Phase::Up => {
            if ui.tab_drag.take().is_none() {
                return;
            }
            if drag.cancelled()
                && let Some((_, &to)) = tabs
                    .iter()
                    .enumerate()
                    .find(|(j, _)| (position(*j, width) - drag.data).abs() < 0.5 && *j != i)
            {
                act(d, TabCmd::Move(id, to), tx);
            }
            d.model.windows.entry(Win::Main).or_default().settle_tab = Some(id);
            tx.animated();
        }
    }
}
