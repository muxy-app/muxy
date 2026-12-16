use super::*;
use crate::state::agents::{Action::*, Entry, left};
use muxy_app_core::settings::{
    AgentsPanelDensity, AgentsPanelDock::Right, AgentsPanelGrouping, AgentsPanelIcon,
};
use muxy_ui_next::{
    Status::{self, *},
    scroll_area,
    theme::{self, Colors},
};
use rune::{Cursor, Tx, el};
use std::time::UNIX_EPOCH;

const COLORS: [Status; 4] = [Warning, Accent, Accent, Neutral];

pub(super) fn urgent(s: &S) -> Option<Status> {
    s.agent_rows()
        .iter()
        .map(Entry::status)
        .min()
        .filter(|&i| i < 3)
        .map(|i| COLORS[i])
}

pub(super) fn age(n: u64) -> String {
    match n {
        0..60 => tr!("Just now"),
        60..3600 => tr!("%lldm ago", n / 60),
        3600..86400 => tr!("%lldh ago", n / 3600),
        _ => tr!("%lldd ago", n / 86400),
    }
    .into_owned()
}

fn summary(rows: &[Entry<'_>]) -> String {
    let count = |i: usize| rows.iter().map(|r| r.counts[i]).sum::<usize>();
    let (b, w) = (count(0), count(1));
    [
        (b > 0).then(|| tr!("%lld need input", b)),
        (w > 0).then(|| tr!("%lld working", w)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub(super) fn live(s: &S, k: &Kit, cx: &Cx<Desktop>) -> El {
    let a = &s.settings.appearance;
    let m = k.ext::<Metrics>();
    let rows = s.agent_rows();
    let active = s.current_agent(&rows);
    let groups = a.agents_panel_grouping == AgentsPanelGrouping::Worktrees;
    let headings = !groups && a.agents_panel_grouped;
    let compact = a.agents_panel_density == AgentsPanelDensity::Compact;
    let (height, side) = if compact {
        (m.control_medium(), m.icon_sm())
    } else {
        (m.list_detail(), m.icon_lg())
    };
    let small = |value: String| {
        Text::Caption
            .truncated(k, value)
            .font(m.popover_text(k.caption()))
            .color(k.c.text_faint)
    };
    let mut list = col()
        .role("tree")
        .focus_group()
        .gap(m.space_2())
        .pb(m.space_4());
    let mut total = m.space_2();
    let mut previous = None;
    for (i, r) in rows.iter().enumerate() {
        let p = r.project;
        let root = p.parent_id.and_then(|id| s.state.project(id)).unwrap_or(p);
        let location = if p.id == root.id {
            p.name.clone()
        } else {
            format!("{} › {}", root.name, p.name)
        };
        if headings && previous != Some(p.id) {
            list.push_child(
                row()
                    .h(m.control_medium())
                    .pl(m.space_8())
                    .center_y()
                    .child(small(location.clone()).color(k.c.text_muted)),
            );
            total += m.control_medium() + m.space_2();
        }
        previous = Some(p.id);
        let title = if groups { &location } else { r.title };
        let key = r.key.clone();
        let mut line = row()
            .key(&key)
            .role("treeitem")
            .label(title)
            .a11y_selected(active == Some(i))
            .w_full()
            .h(height)
            .gap(m.space_6())
            .center_y()
            .pl(m.space_8())
            .pr(m.space_4())
            .radius(k.radius.md)
            .hover_fill(k.c.hover)
            .focusable(true)
            .focus_highlight(k.c.hover)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                dispatch(d, Msg::Agent(Open(key.clone())), tx)
            });
        if active == Some(i) {
            line = line.fill(k.ext::<Colors>().surface)
        }
        if a.agents_panel_icon == AgentsPanelIcon::Project {
            line.push_child(sidebar::project_tile(
                root,
                k,
                side,
                s.project_image(root.id),
            ));
        } else if !groups {
            line.push_child(activity::provider(r.provider).sized(side, k.c.text_base));
        }
        if a.agents_panel_project_colors && a.agents_panel_colors_apply() {
            let color = theme::parse_hex(root.color.as_str()).unwrap_or(k.c.bg_accent);
            line.push_child(
                el().pin(
                    Some(m.space_2()),
                    Some(m.space_4()),
                    None,
                    Some(m.space_4()),
                )
                .w(m.space_3())
                .fill(color)
                .radius(m.radius_full()),
            );
        }
        let text = Text::Body
            .truncated(k, title)
            .font(m.popover_text(k.ty.body))
            .color(if r.background {
                k.c.text_muted
            } else {
                k.c.text_base
            });
        let mut label = col().grow(1.0).min_w(0.0).child(text);
        let mut tail = row().center_y().gap(m.space_4());
        let names = [
            tr!("Needs input"),
            tr!("Working"),
            tr!("Completed"),
            tr!("Idle"),
        ];
        if groups {
            let mut description = Vec::new();
            for (j, &n) in r.counts.iter().enumerate().filter(|(_, n)| **n > 0) {
                description.push(format!("{n} {}", names[j]));
                tail.push_child(COLORS[j].count(k, cx, n));
            }
            line = line.description(description.join(", "));
        } else {
            let provider = r.provider.name();
            let bg = tr!("Background tab");
            let details = [
                (!headings).then_some(location.as_str()),
                (title != provider).then_some(provider),
                r.background.then_some(bg.as_ref()),
                Some(names[r.status()].as_ref()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            line = line.description(&details);
            if !compact {
                label.push_child(small(details));
            }
            if let Some(mark) = sidebar::project_mark(r.badge, k, cx, m.icon_sm()) {
                tail.push_child(mark.size(m.icon_sm(), m.icon_sm()));
            }
            if a.agents_panel_idle_time
                && let Some(n) = r.finished
            {
                tail.push_child(small(age(UNIX_EPOCH
                    .elapsed()
                    .unwrap_or_default()
                    .as_secs()
                    .saturating_sub(n))));
            }
        }
        list.push_child(line.child(label).child(tail));
        total += height + m.space_2();
    }
    if rows.is_empty() {
        total = m.space_13() + m.space_16();
        list.push_child(
            small(tr!("No agents running").into_owned())
                .mx(m.space_8())
                .my(m.space_6()),
        );
    }
    let right = a.agents_panel_dock == Right;
    let mut header = row()
        .h(m.control_large())
        .pl(m.space_8())
        .gap(m.space_4())
        .center_y()
        .child(
            Text::Caption
                .truncated(k, tr!("Agents"))
                .font(Metrics::semibold(m.caption()))
                .color(k.c.text_muted),
        )
        .child(small(summary(&rows)).grow(1.0).min_w(0.0).shrink());
    let mut controls = row();
    for (icon, name, key, action) in [
        (
            if right {
                Icon::PanelLeft
            } else {
                Icon::PanelRight
            },
            if right {
                tr!("Move to Left Sidebar")
            } else {
                tr!("Move to Right")
            },
            "move",
            Move,
        ),
        if a.agents_panel_detached {
            (
                if right {
                    Icon::PanelRight
                } else {
                    Icon::PanelLeft
                },
                tr!("Reattach"),
                "dock",
                Detach,
            )
        } else {
            (Icon::Maximize, tr!("Detach"), "dock", Detach)
        },
        (Icon::X, tr!("Hide"), "hide", Hide),
    ] {
        controls.push_child(
            Button::toolbar(k, icon, name, m.control_small(), m.icon_xs())
                .key(format!("agents-panel-{key}"))
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    dispatch(d, Msg::Agent(action.clone()), tx)
                }),
        );
    }
    header.push_child(controls);
    let mut panel = col()
        .key("agents-panel")
        .px(m.space_6())
        .role("group")
        .label(tr!("Agents"))
        .w_full()
        .on_focus_within_change(|d: &mut Desktop, v, _| d.model.agents.focused = v)
        .on_key(|d: &mut Desktop, ev, tx| {
            if ev.key != rune::Key::Escape {
                return false;
            }
            dispatch(d, Msg::Agent(Dismiss), tx);
            true
        })
        .child(header)
        .child(scroll_area(k, "agents-panel-rows", &tr!("Agents"), list).shrink());
    if !left(a) {
        return panel.h_full();
    }
    total += m.control_large() + m.stroke();
    if !a.sidebar_expanded {
        let bottom = if a.status_bar_visible {
            m.list_detail()
        } else {
            m.space_4()
        };
        let x = if a.sidebar_auto_hide {
            0.0
        } else {
            m.sidebar_collapsed()
        } + m.space_4();
        let popup = panel
            .pin(Some(x), None, None, Some(bottom))
            .w(m.servers_width())
            .h(total.min(m.proxy_width()))
            .hit()
            .fill(k.c.layer_01)
            .radius(k.radius.xl)
            .border(m.stroke(), k.c.border_base)
            .on_any_press(|d: &mut Desktop, _, p, tx| {
                if p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h {
                    dispatch(d, Msg::Agent(Dismiss), tx)
                }
            });
        return k.elevate(popup, &k.elevation.overlay);
    }
    let max = (cx.window_height() * 0.7).max(m.agents_min());
    let h = a
        .agents_panel_docked_height
        .filter(|h| h.is_finite())
        .map_or(total.min(m.agents_max()), |h| {
            m.scaled(h).clamp(m.agents_min(), max)
        });
    panel = panel
        .h(h)
        .pt(m.stroke())
        .mb(m.space_6())
        .border_sides([m.stroke(), 0.0, 0.0, 0.0], theme::dock_separator(k.dark));
    panel
}
