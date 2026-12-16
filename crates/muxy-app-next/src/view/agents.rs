use super::{
    Button, Cx, Desktop, El, Icon, Kit, Metrics, Msg, OverlayStack, S, Text, col, dispatch,
    provider, row, sidebar, tr,
};
pub(super) use crate::state::agents::left;
use crate::state::agents::{
    Action::{
        self, Detach, Dismiss, Float, Hide, Move, Open, Pin, Position, Providers, Refresh, Resume,
        Save, Sessions,
    },
    Entry, SEARCH,
};
use muxy_app_core::{
    agent_sessions::{PROVIDERS, supported},
    settings::{
        AgentSessionsPosition, AgentsPanelDensity, AgentsPanelDock::Right, AgentsPanelIcon,
        Appearance,
    },
};
use muxy_ui_next::{
    FloatingPanel, ListRow, Menu, MenuEntry, MenuItem, MenuMark, Panel, PanelPlacement as Dock,
    Picker, PickerEvent as Event, PickerLayout,
    Status::{self, Accent, Neutral, Warning},
    scroll_area, theme,
};
use rune::{Cursor, Phase, Tx, el};
use std::{borrow::Cow, time::UNIX_EPOCH};

const COLORS: [Status; 4] = [Warning, Accent, Accent, Neutral];

pub(super) fn urgent(s: &S) -> Option<Status> {
    let index = s.agent_rows().iter().map(Entry::status).min()?;
    (index < 3).then_some(COLORS[index])
}

pub(crate) fn age(n: u64) -> String {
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
    let blocked = (b > 0).then(|| tr!("%lld need input", b));
    let working = (w > 0).then(|| tr!("%lld working", w));
    let parts = blocked.into_iter().chain(working);
    parts.collect::<Vec<_>>().join(" · ")
}

fn small(k: &Kit, v: String) -> El {
    let style = k.ext::<Metrics>().popover_text(k.caption());
    let text = Text::Caption.truncated(k, v);
    text.font(style).color(k.c.text_faint)
}

fn details(s: &S, k: &Kit, cx: &Cx<Desktop>, entry: &Entry<'_>, location: &str) -> (String, El) {
    let m = k.ext::<Metrics>();
    let waiting = tr!("Needs input");
    let names = [waiting, tr!("Working"), tr!("Completed"), tr!("Idle")];
    let mut tail = row().center_y().gap(m.space_4());
    let mut parts = vec![];
    if s.group_worktrees() {
        let counts = entry.counts.iter().enumerate();
        for (j, &n) in counts.filter(|(_, count)| **count > 0) {
            parts.push(format!("{n} {}", names[j]));
            tail.push_child(COLORS[j].count(k, cx, n));
        }
    } else {
        if !s.settings.appearance.agents_panel_grouped {
            parts.push(location.to_owned());
        }
        let name = entry.provider.name();
        if entry.title != name {
            parts.push(name.into());
        }
        if entry.background {
            parts.push(tr!("Background tab").into_owned());
        }
        parts.push(names[entry.status()].to_string());
        let side = m.icon_sm();
        if let Some(mark) = entry.badge.mark(k, cx, side, m.space_7()) {
            tail.push_child(row().size(side, side).center().child(mark));
        }
        let idle = s.settings.appearance.agents_panel_idle_time;
        if let Some(time) = entry.finished.filter(|_| idle) {
            let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
            tail.push_child(small(k, age(now.saturating_sub(time))));
        }
    }
    let description = parts.join(" · ");
    (description, tail)
}
fn entries(s: &S, k: &Kit, cx: &Cx<Desktop>, rows: &[Entry<'_>]) -> (El, f32) {
    let settings = &s.settings.appearance;
    let m = k.ext::<Metrics>();
    let active = s.current_agent(rows);
    let mut foreground = k.clone();
    foreground.c.text_muted = k.c.text_base;
    let groups = s.group_worktrees();
    let headings = !groups && settings.agents_panel_grouped;
    let compact = settings.agents_panel_density == AgentsPanelDensity::Compact;
    let (height, side) = if compact {
        (m.control_medium(), m.icon_sm())
    } else {
        (m.list_detail(), m.icon_lg())
    };
    let list = col().role("list").focus_group();
    let mut list = list.gap(m.space_2()).pb(m.space_4());
    let mut previous = None;
    let mut total = m.space_2();
    for (index, entry) in rows.iter().enumerate() {
        let project = entry.project;
        let parent = project.parent_id.and_then(|id| s.state.project(id));
        let root = parent.unwrap_or(project);
        let location = parent.map_or_else(
            || project.name.clone(),
            |p| format!("{} › {}", p.name, project.name),
        );
        if headings && previous != Some(project.id) {
            let heading = row().h(m.control_medium()).pl(m.space_8()).center_y();
            let name = small(k, location.clone()).color(k.c.text_muted);
            list.push_child(heading.child(name));
            total += m.control_medium() + m.space_2();
        }
        previous = Some(project.id);
        let label = if groups { &location } else { entry.title };
        let selected = active == Some(index);
        let id = entry.key.as_str();
        let card = ListRow {
            id,
            label,
            selected,
            actions: None,
        };
        let (description, tail) = details(s, k, cx, entry, &location);
        let detail = (!compact && !groups).then_some(description.as_str());
        let project_icon = settings.agents_panel_icon == AgentsPanelIcon::Project;
        let colors = if entry.background { k } else { &foreground };
        let mut line = card.build_with(colors, detail, |row| {
            let style = m.popover_text(k.caption());
            let row = row
                .trailing(tail)
                .height(height)
                .title_style(m.popover_text(k.ty.body))
                .subtitle_style(style);
            if project_icon {
                let image = s.project_image(root.id);
                row.avatar(sidebar::project_tile(root, k, side, image))
            } else if groups {
                row
            } else {
                let icon = provider(entry.provider);
                let glyph = icon.sized(side, icon.brand(k.c.text_base));
                row.avatar(if detail.is_some() {
                    glyph.mt(m.space_14())
                } else {
                    glyph
                })
            }
        });
        line = line.focus_within_flat();
        if selected && s.agents.focused {
            line = line.fill(k.c.hover).focus_highlight(k.c.hover.alpha(0.0));
        }
        if settings.agents_panel_project_colors && settings.agents_panel_colors_apply() {
            let color = theme::parse_hex(root.color.as_str()).unwrap_or(k.c.bg_accent);
            let y = Some(m.space_4());
            let stripe = el().pin(Some(m.space_2()), y, None, y).w(m.space_3());
            line.push_child(stripe.fill(color).radius(m.radius_full()));
        }
        let choose = act(Open(id.to_owned()));
        list.push_child(line.description(description).on_press(choose));
        total += height + m.space_2();
    }
    if rows.is_empty() {
        total = m.space_13() + m.space_16();
        let empty = small(k, tr!("No agents running").into_owned());
        list.push_child(empty.mx(m.space_8()).my(m.space_6()));
    }
    (list, total)
}

pub(super) fn live(s: &S, k: &Kit, cx: &Cx<Desktop>) -> El {
    let a = &s.settings.appearance;
    let m = k.ext::<Metrics>();
    let rows = s.agent_rows();
    let (list, total) = entries(s, k, cx, &rows);
    let right = a.agents_panel_dock == Right;
    let text = Text::Caption.truncated(k, tr!("Agents"));
    let font = Metrics::semibold(m.caption());
    let title = text.font(font).color(k.c.text_muted);
    let header = row().h(m.control_large()).pl(m.space_8());
    let header = header.gap(m.space_4()).center_y().child(title);
    let status = small(k, summary(&rows)).grow(1.0).min_w(0.0).shrink();
    let header = header.child(status);
    let mut buttons = row().center_y();
    let mut add = |icon, name, key, action| {
        buttons.push_child(button(k, icon, name, key, action));
    };
    let move_key = "agents-panel-move";
    let dock = if right {
        add(Icon::PanelLeft, tr!("Move to Left Sidebar"), move_key, Move);
        Icon::PanelRight
    } else {
        add(Icon::PanelRight, tr!("Move to Right"), move_key, Move);
        Icon::PanelLeft
    };
    if a.agents_panel_detached {
        add(dock, tr!("Reattach"), "agents-panel-dock", Detach);
    } else {
        add(Icon::Maximize, tr!("Detach"), "agents-panel-dock", Detach);
    }
    add(Icon::X, tr!("Hide"), "agents-panel-hide", Hide);
    let mut header = header.child(buttons);
    if a.agents_panel_detached {
        header = handle(header, s, cx, false);
    }
    let panel = col().key("agents-panel").px(m.space_6()).w_full();
    let panel = panel.role("group").label(tr!("Agents"));
    let panel = panel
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
    dock_left(panel, total + m.control_large() + m.stroke(), a, k, cx)
}
fn dock_left(mut panel: El, total: f32, a: &Appearance, k: &Kit, cx: &Cx<Desktop>) -> El {
    let m = k.ext::<Metrics>();
    if !a.sidebar_expanded {
        let bottom = if a.status_bar_visible {
            m.list_detail()
        } else {
            m.space_8()
        };
        let rail = m.sidebar_collapsed() * f32::from(!a.sidebar_auto_hide);
        let popup = panel.pin(Some(rail + m.space_8()), None, None, Some(bottom));
        let height = (total + m.stroke()).min(m.proxy_width());
        let popup = popup
            .size(m.servers_width(), height)
            .px(m.space_6() + m.stroke())
            .py(m.stroke())
            .hit()
            .fill(k.c.layer_01);
        let popup = popup
            .radius(k.radius.xl)
            .border(m.stroke(), k.c.border_base)
            .on_any_press(|d: &mut Desktop, _, p, tx| {
                if p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h {
                    dispatch(d, Msg::Agent(Dismiss), tx);
                }
            });
        return k.elevate(popup, &k.elevation.overlay);
    }
    let min = m.agents_min();
    let max = (cx.window_height() * 0.7).max(min);
    let saved = a.agents_panel_docked_height.filter(|h| h.is_finite());
    let auto = total.min(m.agents_max());
    let height = saved.map_or(auto, |v| m.scaled(v).clamp(min, max));
    let rule = [m.stroke(), 0., 0., 0.];
    panel = panel.h(height).pt(m.stroke()).mb(m.space_6());
    panel = panel.border_sides(rule, theme::dock_separator(k.dark));
    let scale = m.multiplier();
    let grip = el().absolute(0., -m.space_3()).w_full().h(m.space_6());
    let grip = grip.cursor(Cursor::ResizeNs).on_drag(move |d, p, tx| {
        if p.phase == Phase::Down {
            p.data = height;
        }
        let h = Some((p.data - p.dy).clamp(min, max) / scale);
        resize(d, tx, p.phase == Phase::Up, |a| {
            a.agents_panel_docked_height = h;
        });
    });
    panel.child(grip)
}

pub(super) fn act(action: Action) -> impl Fn(&mut Desktop, &mut Tx) + Clone {
    move |d, tx| dispatch(d, Msg::Agent(action.clone()), tx)
}
fn button(k: &Kit, icon: Icon, name: Cow<'static, str>, key: &str, action: Action) -> El {
    let m = k.ext::<Metrics>();
    Button::toolbar(k, icon, name, m.control_small(), m.icon_xs())
        .key(key)
        .on_press(act(action))
}

fn resize(d: &mut Desktop, tx: &mut Tx, done: bool, change: impl FnOnce(&mut Appearance)) {
    let a = &mut d.model.settings.appearance;
    let drag = &mut d.model.agents.drag;
    drag.get_or_insert_with(|| Box::new(a.clone()));
    change(a);
    tx.instant();
    if done {
        dispatch(d, Msg::Agent(Save), tx);
    }
}

fn frame(s: &S, cx: &Cx<Desktop>, saved: bool) -> FloatingPanel {
    let a = &s.settings.appearance;
    let scale = a.interface_size.multiplier();
    let (frame, default, minimum) = if saved {
        let f = Metrics::SESSIONS_FRAME;
        (a.agent_sessions_frame, f, Metrics::SESSIONS_MIN)
    } else {
        let f = Metrics::AGENTS_FRAME;
        (a.agents_panel_frame, f, Metrics::AGENTS_MIN)
    };
    let frame = frame
        .filter(|r| r.iter().all(|v| v.is_finite()))
        .unwrap_or(default);
    FloatingPanel {
        frame,
        area: [cx.window_width() / scale, cx.window_height() / scale],
        minimum,
    }
    .bounded()
}

fn drag(
    panel: FloatingPanel,
    saved: bool,
) -> impl Fn(&mut Desktop, &mut rune::Drag, [i8; 2], &mut Tx) + Copy {
    move |d, p, e, tx| {
        let scale = d.model.settings.appearance.interface_size.multiplier();
        let f = panel.drag(p, e, scale);
        d.model.agents.front_saved = saved;
        resize(d, tx, p.phase == Phase::Up, |a| {
            if saved {
                a.agent_sessions_frame = Some(f);
            } else {
                a.agents_panel_frame = Some(f);
            }
        });
    }
}

fn handle(header: El, s: &S, cx: &Cx<Desktop>, saved: bool) -> El {
    let drag = drag(frame(s, cx, saved), saved);
    header
        .cursor(Cursor::Grab)
        .on_drag(move |d, p, tx| drag(d, p, [0, 0], tx))
}

pub(super) fn panels(
    content: El,
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    width: f32,
    stack: &mut OverlayStack<Desktop>,
) -> (El, Vec<El>) {
    let prefs = &s.settings.appearance;
    let m = *k.ext::<Metrics>();
    let scale = m.multiplier();
    let mut floats = vec![];
    let bottom = prefs.agent_sessions_visible
        && !prefs.agent_sessions_detached
        && prefs.agent_sessions_position == AgentSessionsPosition::Bottom;
    let host = if bottom { col() } else { row() };
    let host = host.grow(1.0).flex_basis(0.0).min_h(0.);
    let mut host = host.child(content.min_w(0.));
    let front = s.agents.front_saved;
    for saved in [!front, front] {
        let (body, key, title, panel_w, detached);
        if saved {
            if !prefs.agent_sessions_visible {
                continue;
            }
            body = sessions(s, k, cx, stack);
            (key, title) = ("saved-panel", tr!("Agent Sessions"));
            (panel_w, detached) = (prefs.agent_sessions_width, prefs.agent_sessions_detached);
        } else {
            if !prefs.agents_panel_visible || left(prefs) {
                continue;
            }
            body = live(s, k, cx);
            (key, title) = ("live-panel", tr!("Agents"));
            (panel_w, detached) = (prefs.agents_panel_right_width, prefs.agents_panel_detached);
        }
        if detached {
            let floating = frame(s, cx, saved);
            let body = body.fill(k.c.layer_01);
            let card = floating
                .build(k, key, body, drag(floating, saved))
                .on_focus_within_change(move |d: &mut Desktop, on, _| {
                    if on {
                        d.model.agents.front_saved = saved;
                    }
                });
            floats.push(card);
            continue;
        }

        let panel_w = panel_w.map_or(m.panel_width(), |v| v * scale);
        let height = prefs.agent_sessions_height;
        let panel_h = height.map_or(m.panel_height(), |v| v * scale);
        let min = if saved {
            m.panel_min_width()
        } else {
            m.panel_height()
        };
        let max = [
            (cx.window_width() - width - m.panel_margin()).min(m.panel_max_width()),
            (cx.window_height() - m.floating_min_height()).min(m.panel_max_height()),
        ];

        let placement = if bottom { Dock::Bottom } else { Dock::Right };
        let layout = Panel {
            placement,
            size: [panel_w, panel_h],
            min: [min, m.panel_min_height()],
            max,
        };
        let update = move |d: &mut Desktop, [w, h]: [f32; 2], done, tx: &mut Tx| {
            resize(d, tx, done, |prefs| {
                if bottom {
                    prefs.agent_sessions_height = Some(h / scale);
                } else if saved {
                    prefs.agent_sessions_width = Some(w / scale);
                } else {
                    prefs.agents_panel_right_width = Some(w / scale);
                }
            });
        };
        let panel = layout.wrap(k, &title, body, update).key(key);
        host = if saved && !prefs.agent_sessions_pinned {
            let overlay = panel.pin(None, None, Some(0.0), Some(0.0));
            host.child(overlay.on_any_press(move |d: &mut Desktop, _, p, tx| {
                let outside = p.x < 0.0 || p.y < 0.0 || p.y > p.h || p.x > p.w;
                let menu = d.model.agents.saved.menu.is_open();
                if outside && p.window_y >= m.title_bar_height() && !menu {
                    dispatch(d, Msg::Agent(Sessions), tx);
                }
            }))
        } else {
            host.child(panel)
        };
    }
    if s.agents.popup && prefs.agents_panel_visible && !prefs.sidebar_expanded && left(prefs) {
        floats.push(live(s, k, cx));
    }
    (host, floats)
}
fn sessions(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>) -> El {
    fn access(d: &mut Desktop) -> &mut muxy_ui_next::PickerState {
        &mut d.model.agents.saved.picker
    }
    let h = &s.agents.saved;
    let a = &s.settings.appearance;
    let mut bar = Panel::header(k, &tr!("Agent Sessions"), Some(Icon::History));
    let mut add = |icon, name, key, act| {
        bar.push_child(button(k, icon, name, key, act));
    };
    add(Icon::Refresh, tr!("Refresh sessions"), "refresh", Refresh);
    if a.agent_sessions_detached {
        add(Icon::PanelRight, tr!("Dock Panel"), "redock", Float);
    } else {
        if a.agent_sessions_position == AgentSessionsPosition::Bottom {
            add(Icon::PanelRight, tr!("Move to Right"), "right", Position);
        } else {
            add(Icon::PanelBottom, tr!("Move to Bottom"), "bottom", Position);
        }
        if a.agent_sessions_pinned {
            add(Icon::PinOff, tr!("Float Panel"), "float", Pin);
        } else {
            add(Icon::Pin, tr!("Dock Panel"), "pin", Pin);
        }
        add(Icon::Maximize, tr!("Pop Out Panel"), "pop-out", Float);
    }
    add(Icon::X, tr!("Close"), "sessions-close", Sessions);
    if a.agent_sessions_detached {
        bar = handle(bar, s, cx, true);
    }
    let selection = &a.agent_sessions_providers;
    let tools = providers(s, k, stack);
    let empty = if h.scope.is_none() {
        tr!("Select a local project to browse its saved agent sessions.")
    } else if h.scanning {
        tr!("Loading session history…")
    } else if h.listing.sessions.is_empty() {
        tr!("No agent sessions in this project")
    } else if selection.is_empty() {
        tr!("No providers selected")
    } else {
        tr!("No matching sessions")
    };
    let picker = Picker {
        key: "agent-session",
        name: &tr!("Search sessions…"),
        empty: Some(empty),
        ..Default::default()
    };
    let layout = PickerLayout {
        panel_height: Some(cx.window_height()),
        ..Default::default()
    };
    let notify = |d: &mut Desktop, event, tx: &mut Tx| match event {
        Event::Confirm | Event::Clicked => act(Resume)(d, tx),
        Event::Complete => d.model.agents.saved.menu.open(None),
        _ => {}
    };
    let search = picker.build_with(layout, Some(tools), k, &h.picker, access, notify);
    let search = search.on_action_id("popover.dismiss", |d: &mut Desktop, tx| {
        let picker = &mut d.model.agents.saved.picker;
        if picker.query().is_empty() {
            dispatch(d, Msg::Agent(Dismiss), tx);
        } else {
            picker.set_query("");
            tx.focus(SEARCH, false);
        }
        true
    });
    let mut body = col().h_full().child(bar).child(search);
    if h.listing.limited {
        body.push_child(small(
            k,
            tr!("Some history exceeds the scan limit.").into_owned(),
        ));
    }
    for (provider, _) in &h.listing.warnings {
        let msg = tr!("Could not read some %@ sessions.", provider.name());
        body.push_child(small(k, msg.into_owned()));
    }
    body
}

fn providers(s: &S, k: &Kit, stack: &mut OverlayStack<Desktop>) -> El {
    let history = &s.agents.saved;
    let selection = &s.settings.appearance.agent_sessions_providers;
    let m = k.ext::<Metrics>();
    let name = tr!("Include providers");
    let mut entries = vec![MenuEntry::Header(name.to_string())];
    let mut unavailable = MenuItem::new("unsupported", tr!("Unavailable providers"));
    for p in PROVIDERS {
        let mut item = MenuItem::new(p.name(), p.name());
        item.icon = Some(provider(p));
        if supported(p) {
            item.mark = Some(MenuMark::Check(selection.contains(&p)));
            let count = |v: &&muxy_app_core::agent_sessions::Session| {
                v.provider == p && v.matches(history.picker.query())
            };
            let n = history.listing.sessions.iter().filter(count).count();
            item.shortcut = Some(n.to_string());
            entries.push(MenuEntry::Item(item));
        } else {
            item.disabled = true;
            unavailable.submenu.push(MenuEntry::Item(item));
        }
    }
    entries.extend([
        MenuEntry::Separator,
        MenuEntry::Item(unavailable),
        MenuEntry::Item(MenuItem::new("clear", tr!("Clear"))),
        MenuEntry::Item(MenuItem::new("all", tr!("Select all"))),
    ]);
    let menu = Menu {
        key: "providers",
        context: false,
        name: &name,
        entries,
    };
    let filter = tr!("Filter providers");
    let trigger = Button::toolbar(k, Icon::Filter, filter, m.control_small(), m.icon_xs());
    stack.menu_with_minimum(
        menu,
        Metrics::panel_min_width,
        trigger,
        &history.menu,
        |d| &mut d.model.agents.saved.menu,
        |d, id, tx| dispatch(d, Msg::Agent(Providers(id.into())), tx),
    )
}
