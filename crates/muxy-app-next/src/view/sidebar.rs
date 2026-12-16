mod menus;

use super::{
    Button, Cx, Desktop, El, Icon, Kit, Metrics, Msg, OverlayStack, ProjectCmd, ProjectStatus, S,
    ServerId, ServerStatus, Text, Win, col, dispatch, row, tr,
};
use crate::state::{
    activity::Badge,
    sidebar::{Action, MenuTarget},
    sidebar_peek::Peek,
};
use muxy_app_core::{
    Project, ProjectId,
    settings::{ProjectOrder, SidebarCollapsedStyle},
};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::{
    Status,
    motion::Token,
    scroll_area,
    theme::{self, Colors, parse_hex},
};
use rune::{Cursor, Phase, Transition, Tx, el, memo};
use std::borrow::Cow;

fn act(d: &mut Desktop, cmd: Action, tx: &mut Tx) {
    dispatch(d, Msg::Sidebar(cmd), tx);
}

fn icon(k: &Kit, icon: Icon, name: impl Into<String>) -> El {
    let m = k.ext::<Metrics>();
    Button::toolbar(k, icon, name, m.control_medium(), m.icon_md()).radius(k.radius.md)
}

pub(super) fn appearance<'a>(
    s: &'a S,
    k: &Kit,
    cx: &Cx<Desktop>,
) -> impl std::hash::Hash + use<'a> {
    (
        s.theme(Win::Main, cx.system_dark()),
        k.ext::<Metrics>().multiplier().to_bits(),
        muxy_core::l10n::language()
            .as_ref()
            .map(std::sync::Arc::as_ptr),
    )
}

fn width(s: &S, m: Metrics) -> f32 {
    let a = &s.settings.appearance;
    if a.sidebar_expanded {
        s.sidebar
            .resize
            .or_else(|| {
                a.sidebar_expanded_width
                    .filter(|w| w.is_finite())
                    .map(|w| m.scaled(w))
            })
            .unwrap_or_else(|| m.sidebar_expanded())
            .clamp(m.sidebar_min(), m.sidebar_max())
    } else if a.sidebar_collapsed_style == SidebarCollapsedStyle::Icons {
        m.sidebar_collapsed()
    } else {
        0.0
    }
}

pub(super) fn build(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    stack: &mut OverlayStack<Desktop>,
) -> (f32, Option<El>) {
    let a = &s.settings.appearance;
    let m = *k.ext::<Metrics>();
    let max = (cx.window_width() - cx.chrome_insets().trailing - m.control_large()).max(0.0);
    let width = width(s, m).min(max);
    let top = m.control_large() + m.stroke();
    if a.sidebar_auto_hide {
        if width == 0.0 {
            return (0.0, None);
        }
        let margin = m.space_8();
        let bottom = if a.status_bar_visible {
            m.control()
        } else {
            0.0
        };
        let height = (cx.window_height() - top - bottom).max(0.0);
        let peek = s.sidebar.peek;
        let mut layer = col()
            .absolute(0.0, top)
            .w(width + margin + margin)
            .h(height)
            .key("peek-reach")
            .on_hover_change(|d: &mut Desktop, inside, tx| act(d, Action::Hover(false, inside), tx))
            .child(
                el().key("peek-edge")
                    .absolute(0.0, 0.0)
                    .w(m.space_20())
                    .h_full()
                    .on_hover_change(|d: &mut Desktop, inside, tx| {
                        act(d, Action::Hover(true, inside), tx);
                    }),
            );
        if peek.open() {
            let card = col()
                .w(width)
                .padding(m.stroke())
                .child(panel(s, k, cx, stack, width).pt(m.space_4()))
                .key("sidebar")
                .absolute(margin, margin)
                .h((height - margin - margin).max(0.0))
                .clip_rounded(k.radius.xl)
                .border(m.stroke(), k.c.border_base)
                .transition(Transition::offset(-width - margin, 0.0))
                .on_background_press(|_: &mut Desktop| {});
            layer = layer.child(Token::Standard.apply(k.elevate(card, &k.elevation.overlay), cx));
        }
        if peek == Peek::Pinned {
            layer = layer.on_any_press(|d: &mut Desktop, _, p, tx| {
                if p.y >= 0.0 && (p.x > p.w || p.y > p.h) && !d.model.sidebar.menu.is_open() {
                    act(d, Action::Dismiss, tx);
                }
            });
        }
        return (0.0, Some(layer));
    }
    let top = if a.sidebar_expanded {
        m.title_bar_height()
    } else {
        top
    };
    let mut dock = col()
        .absolute(0.0, top)
        .w(width)
        .h((cx.window_height() - top).max(0.0))
        .key("sidebar")
        .clip_rounded(0.0)
        .fill(if a.sidebar_expanded {
            k.c.layer_03
        } else {
            k.c.bg_base
        });
    if width > 0.0 {
        dock = dock.child(panel(s, k, cx, stack, width)).child(
            el().absolute(width - m.stroke(), 0.0)
                .w(m.stroke())
                .h_full()
                .fill(k.c.border_base),
        );
        if a.sidebar_expanded {
            dock = resize(dock, width, max, m);
        }
    }
    (width, Some(Token::Standard.apply(dock, cx)))
}

fn resize(mut dock: El, width: f32, max: f32, m: Metrics) -> El {
    let hit = m.resize_handle_hit_area();
    dock = dock.child(
        el().key("sidebar-grip")
            .absolute(width - hit, 0.0)
            .w(hit)
            .h_full()
            .cursor(Cursor::ResizeEw)
            .on_drag(move |d: &mut Desktop, drag, tx| match drag.phase {
                Phase::Down => drag.data = width,
                Phase::Move => d.model.sidebar.resize = Some(drag.data + drag.dx),
                Phase::Up => {
                    d.model.sidebar.resize = None;
                    if !drag.cancelled() {
                        let resized = (drag.data + drag.dx)
                            .min(max)
                            .clamp(m.sidebar_min(), m.sidebar_max());
                        act(d, Action::Resize(resized / m.multiplier()), tx);
                    }
                }
            }),
    );
    dock
}

pub(super) fn server_name(s: &S, id: ServerId) -> Cow<'_, str> {
    s.settings
        .server(id)
        .map_or_else(|| tr!("Local Server"), |entry| Cow::Borrowed(&entry.name))
}

fn updates(s: &S, label: Cow<'_, str>) -> String {
    match s.extension_updates {
        0 => label.into_owned(),
        1 => format!("{label} · {}", tr!("1 update available")),
        n => format!("{label} · {}", tr!("%lld updates available", n)),
    }
}

fn marked(mut button: El, dot: Option<Status>, k: &Kit, cx: &Cx<Desktop>) -> El {
    let m = k.ext::<Metrics>();
    if let Some(dot) = dot {
        button.push_child(dot.dot_sized(k, cx, m.space_6()).pin(
            None,
            Some(m.space_7()),
            Some(m.space_7()),
            None,
        ));
    }
    button
}

fn agents_button(s: &S, k: &Kit, cx: &Cx<Desktop>) -> Option<El> {
    let a = &s.settings.appearance;
    if !a.sidebar_expanded
        && a.agents_panel_visible
        && !a.agents_panel_detached
        && a.agents_panel_dock == muxy_app_core::settings::AgentsPanelDock::Left
    {
        let agents = super::titlebar::button(
            s,
            k,
            ShortcutId::ToggleAgentsPanel,
            Icon::TerminalStack,
            tr!("Agents"),
        )
        .key("agents-panel-button")
        .radius(k.radius.xl)
        .mb(k.ext::<Metrics>().space_4());
        return Some(marked(agents, s.agent_status(), k, cx));
    }
    None
}

fn filter(s: &S, k: &Kit, stack: &mut OverlayStack<Desktop>, focused: bool) -> El {
    let a = &s.settings.appearance;
    let m = k.ext::<Metrics>();
    let label = if focused {
        tr!("Focused Project")
    } else {
        s.state
            .active_workspace()
            .map_or_else(|| tr!("All Projects"), |w| Cow::Borrowed(w.name.as_str()))
    };
    let surface = k.ext::<Colors>().surface;
    let trigger = row()
        .items_center()
        .w_full()
        .min_w(0.0)
        .h(m.control_medium())
        .px(m.space_8())
        .fill(surface)
        .hover_fill(k.c.hover)
        .radius(k.radius.md)
        .child(
            Text::Caption
                .truncated(k, label.as_ref())
                .font(Metrics::semibold(m.caption()))
                .color(k.c.text_muted)
                .grow(1.0)
                .shrink(),
        )
        .child(Icon::ChevronDown.glyph(m.icon_xs(), k.c.icon_muted))
        .label(tr!("Workspace Filter: %@", label.as_ref()))
        .role("button");
    let control = |icon, name| {
        Button::toolbar(k, icon, name, m.control_medium(), m.icon_sm())
            .radius(k.radius.md)
            .fill(surface)
    };
    let agents = if a.agents_panel_visible {
        tr!("Hide agents panel")
    } else {
        tr!("Show agents panel")
    };
    row()
        .items_center()
        .pt(m.space_4())
        .px(m.space_6())
        .gap(m.space_4())
        .w_full()
        .child(
            menus::attach(s, stack, trigger, MenuTarget::Workspace)
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
        .child(menus::attach(
            s,
            stack,
            control(Icon::ArrowUpDown, tr!("Sort Projects")),
            MenuTarget::Sort,
        ))
        .child(
            control(Icon::Grid, agents)
                .key("agents-panel-toggle")
                .on_press(|d: &mut Desktop, tx: &mut Tx| {
                    super::titlebar::command(d, ShortcutId::ToggleAgentsPanel, tx);
                }),
        )
}

fn panel(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>, width: f32) -> El {
    let a = &s.settings.appearance;
    let wide = a.sidebar_expanded;
    let focus = s.current_parent().filter(|_| a.sidebar_focus);
    let mut panel = col()
        .instant_changes()
        .w(width)
        .h_full()
        .fill(if a.sidebar_auto_hide {
            k.c.layer_01
        } else if wide {
            k.c.layer_03
        } else {
            k.c.bg_base
        })
        .items_center();
    if wide && a.sidebar_header_visible {
        let header = filter(s, k, stack, focus.is_some());
        panel = panel.child(header);
    }
    panel = panel.child(projects(s, k, cx, stack));
    if let Some(agents) = agents_button(s, k, cx) {
        panel.push_child(agents);
    } else if wide
        && a.agents_panel_visible
        && !a.agents_panel_detached
        && a.agents_panel_dock == muxy_app_core::settings::AgentsPanelDock::Left
    {
        panel.push_child(agents_dock(s, k, cx));
    }
    if a.sidebar_footer_visible {
        let status = remote_status(s);
        let mut build = || footer(s, k, cx, stack, status);
        let menu = matches!(
            s.sidebar.target,
            Some(MenuTarget::Extensions | MenuTarget::Hosts | MenuTarget::Servers)
        ) && s.sidebar.menu.is_open();
        let footer = if menu {
            build()
        } else {
            memo(
                "sidebar-footer",
                (
                    appearance(s, k, cx),
                    wide,
                    s.settings.servers.is_empty(),
                    status,
                    s.extension_updates,
                    s.settings.keymap.chord(ShortcutId::OpenSettings),
                    s.capabilities
                        .supports(muxy_core::capability::Feature::SshRemotes),
                ),
                build,
            )
        };
        panel.push_child(footer);
    }
    panel
}

fn agent_text(
    k: &Kit,
    name: &str,
    provider: &str,
    state: muxy_protocol::AgentState,
    location: Option<&str>,
    compact: bool,
) -> El {
    use muxy_protocol::AgentState;
    let m = k.ext::<Metrics>();
    let title = Text::Body
        .truncated(k, name)
        .font(m.popover_text(k.ty.body));
    let mut text = col().grow(1.0).min_w(0.0).child(title);
    if !compact {
        let status = match state {
            AgentState::Working => tr!("Working"),
            AgentState::Blocked => tr!("Needs input"),
            _ => tr!("Idle"),
        };
        let details = [
            location,
            (name != provider).then_some(provider),
            Some(status.as_ref()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        text.push_child(
            Text::Button
                .truncated(k, details)
                .font(m.popover_text(k.caption()))
                .color(k.c.text_faint),
        );
    }
    text
}

fn agent_row(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    pane: &muxy_app_core::Pane,
    agent: &muxy_protocol::AgentActivity,
    name: &str,
    location: Option<&str>,
) -> (El, f32) {
    let m = k.ext::<Metrics>();
    let provider = agent.provider.name();
    let id = pane.id;
    let compact = s.settings.appearance.agents_panel_density
        == muxy_app_core::settings::AgentsPanelDensity::Compact;
    let text = agent_text(k, name, provider, agent.state, location, compact);
    let (height, side) = if compact {
        (m.control_medium(), m.icon_sm())
    } else {
        (m.control_large() + m.space_4(), m.icon_lg())
    };

    let mut entry = row()
        .w_full()
        .h(height)
        .gap(m.space_6())
        .items_center()
        .pl(m.space_8())
        .pr(m.space_4())
        .role("treeitem")
        .label(name)
        .cursor(Cursor::Pointer)
        .radius(k.radius.md)
        .hover_fill(k.c.hover)
        .child(super::activity::provider(agent.provider).sized(side, k.c.text_base))
        .child(text)
        .children(project_mark(
            s.badge(std::slice::from_ref(pane)),
            k,
            cx,
            m.icon_sm(),
        ))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            crate::state::input::focus(d, id, tx);
        });
    if s.active(Win::Main) == Some(id) {
        entry = entry.fill(k.ext::<Colors>().surface);
    }
    (entry, height)
}

fn agents_dock(s: &S, k: &Kit, cx: &Cx<Desktop>) -> El {
    use muxy_protocol::AgentState;
    let m = k.ext::<Metrics>();
    let settings = &s.settings.appearance;
    let mut list = col().w_full().gap(m.space_2()).pb(m.space_4());
    let (mut blocked, mut working, mut list_height) = (0, 0, m.space_2());
    let headings = settings.agents_panel_grouped
        && settings.agents_panel_grouping == muxy_app_core::settings::AgentsPanelGrouping::Agents;
    let mut previous = None;
    let mut agents = s.dock_agents().collect::<Vec<_>>();
    if headings {
        agents.sort_by_key(|a| a.project);
    }
    for agent in agents {
        let Some(project) = s.state.project(agent.project) else {
            continue;
        };
        let Some(id) = s
            .state
            .session_panes(project.server_id, agent.session)
            .next()
        else {
            continue;
        };
        let Some(pane) = s.state.pane(id) else {
            continue;
        };
        let location = project
            .parent_id
            .and_then(|id| s.state.project(id))
            .map_or_else(
                || project.name.clone(),
                |p| format!("{} › {}", p.name, project.name),
            );
        if headings && previous != Some(project.id) {
            list.push_child(
                row()
                    .h(m.control_medium())
                    .pl(m.space_8())
                    .items_center()
                    .child(
                        Text::Button
                            .truncated(k, &location)
                            .font(m.popover_text(k.caption()))
                            .color(k.c.text_muted),
                    ),
            );
            list_height += m.control_medium() + m.space_2();
        }
        previous = Some(project.id);
        blocked += i32::from(agent.state == AgentState::Blocked);
        working += i32::from(agent.state == AgentState::Working);
        let custom = project
            .tabs
            .iter()
            .find(|t| t.layout.contains(id))
            .and_then(|t| t.custom_title.as_deref());
        let provider = agent.provider.name();
        let name = custom
            .or(agent.title.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(provider);
        let (entry, height) = agent_row(
            s,
            k,
            cx,
            pane,
            agent,
            name,
            (!headings).then_some(location.as_str()),
        );
        list_height += height + m.space_2();
        list.push_child(entry);
    }
    if previous.is_none() {
        list_height = m.space_13() + m.space_16();
        list.push_child(
            Text::Caption
                .truncated(k, tr!("No agents running"))
                .font(m.popover_text(k.caption()))
                .color(k.c.text_faint)
                .mx(m.space_8())
                .my(m.space_6()),
        );
    }
    let header = agents_header(k, blocked, working);
    dock_frame(s, k, cx, header, list, list_height)
}

fn dock_frame(s: &S, k: &Kit, cx: &Cx<Desktop>, header: El, list: El, list_height: f32) -> El {
    let m = k.ext::<Metrics>();
    let mut dock = col()
        .w_full()
        .px(m.space_6())
        .pt(m.stroke())
        .mb(m.space_6())
        .border_sides([m.stroke(), 0.0, 0.0, 0.0], theme::dock_separator(k.dark))
        .child(header)
        .child(
            scroll_area(k, "agents-panel-rows", &tr!("Agents"), list)
                .role("tree")
                .shrink(),
        );
    if let Some(h) = s
        .settings
        .appearance
        .agents_panel_docked_height
        .filter(|h| h.is_finite())
    {
        let limit = (cx.window_height() * 0.7).max(m.agents_min());
        dock = dock.h(m.scaled(h).clamp(m.agents_min(), limit));
    } else {
        dock = dock.h((m.control_large() + list_height).min(m.agents_max()) + m.stroke());
    }
    dock
}

fn agents_header(k: &Kit, blocked: i32, working: i32) -> El {
    let m = k.ext::<Metrics>();
    let summary = [
        (blocked > 0).then(|| tr!("%lld need input", blocked)),
        (working > 0).then(|| tr!("%lld working", working)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let header = row()
        .w_full()
        .h(m.control_large())
        .items_center()
        .pl(m.space_8())
        .gap(m.space_4())
        .child(
            Text::Caption
                .truncated(k, tr!("Agents"))
                .font(Metrics::semibold(m.caption()))
                .color(k.c.text_muted),
        )
        .child(
            Text::Caption
                .truncated(k, summary)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .color(k.c.text_faint),
        );
    let mut controls = row();
    for (icon, name) in [
        (Icon::PanelRight, tr!("Move to Right")),
        (Icon::Maximize, tr!("Detach")),
        (Icon::X, tr!("Hide")),
    ] {
        controls.push_child(
            Button::toolbar(k, icon, name.clone(), m.control_small(), m.icon_xs()).on_press(
                move |d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::Route(name.to_string()), tx),
            ),
        );
    }
    header.child(controls)
}

fn remote_status(s: &S) -> (usize, usize, bool) {
    let mut offline = 0_usize;
    let mut connecting = 0_usize;
    let mut error = false;
    for server in &s.settings.servers {
        match s.server_status(server.id) {
            ServerStatus::Disconnected => {
                offline += 1;
                error |= s.server_error(server.id).is_some();
            }
            ServerStatus::Connecting | ServerStatus::Restarting | ServerStatus::Stopping => {
                connecting += 1;
            }
            ServerStatus::Connected => {}
        }
    }
    (offline, connecting, error)
}

fn footer(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    stack: &mut OverlayStack<Desktop>,
    (offline, connecting, error): (usize, usize, bool),
) -> El {
    let m = k.ext::<Metrics>();
    let wide = s.settings.appearance.sidebar_expanded;
    let size = if wide {
        m.control_large()
    } else {
        m.sidebar_item()
    };
    let mut footer = if wide {
        row().w_full().px(m.space_6()).gap(m.space_2())
    } else {
        col().gap(m.space_6())
    }
    .pb(m.space_6())
    .items_center();
    if !s.settings.servers.is_empty() {
        footer.push_child(menus::attach(
            s,
            stack,
            icon(k, Icon::Filter, tr!("Servers")).size(size, size),
            MenuTarget::Hosts,
        ));
    }
    if wide {
        footer.push_child(el().grow(1.0));
    }
    let extensions = icon(k, Icon::Puzzle, updates(s, tr!("Extensions")));
    let extensions = marked(
        extensions,
        (s.extension_updates > 0).then_some(Status::Accent),
        k,
        cx,
    );
    footer.push_child(menus::attach(
        s,
        stack,
        extensions.size(size, size),
        MenuTarget::Extensions,
    ));
    if s.capabilities
        .supports(muxy_core::capability::Feature::SshRemotes)
    {
        let mut name = tr!("Servers").into_owned();
        if offline > 0 {
            name = format!("{name} · {}", tr!("%lld offline", offline));
        }
        if connecting > 0 {
            name = format!("{name} · {}", tr!("%lld connecting", connecting));
        }
        let dot = if error {
            Some(Status::Danger)
        } else {
            (connecting > 0).then_some(Status::Warning)
        };
        let servers = marked(icon(k, Icon::Network, name), dot, k, cx);
        footer.push_child(menus::attach(
            s,
            stack,
            servers.size(size, size),
            MenuTarget::Servers,
        ));
    }
    footer.child(
        super::titlebar::button(
            s,
            k,
            ShortcutId::OpenSettings,
            Icon::Settings,
            tr!("Settings"),
        )
        .key("settings-button")
        .radius(k.radius.md)
        .size(size, size),
    )
}

fn server_heading(s: &S, k: &Kit, stack: &mut OverlayStack<Desktop>, id: ServerId) -> El {
    let m = k.ext::<Metrics>();
    let name = server_name(s, id);
    let heading = row()
        .w_full()
        .items_center()
        .h(m.control_small())
        .gap(m.space_4())
        .pl(m.space_4())
        .hover_group_pointer()
        .role("heading")
        .label(name.as_ref())
        .description(s.remote_label(id))
        .child(Icon::Server.glyph(m.icon_sm(), k.c.icon_muted))
        .child(
            Text::Caption
                .truncated(k, name)
                .font(Metrics::semibold(k.caption()))
                .color(k.c.text_muted)
                .group_color(k.c.text_base)
                .min_w(0.0)
                .grow(1.0),
        )
        .child(
            row()
                .size(m.control_small(), m.control_small())
                .center()
                .child(Icon::Ellipsis.glyph(m.icon_sm(), k.c.icon_muted))
                .group_opacity(0.0, 1.0),
        );
    menus::attach(s, stack, heading, MenuTarget::Server(id))
}

fn new_worktree(k: &Kit, id: ProjectId) -> El {
    let m = k.ext::<Metrics>();
    let label = tr!("New Worktree");
    row()
        .items_center()
        .px(m.space_4())
        .h(m.control())
        .gap(m.space_6())
        .role("button")
        .label(label.clone())
        .cursor(Cursor::Pointer)
        .press_on_return()
        .tab_always(true)
        .hover_group_pointer()
        .child(
            row()
                .w(m.control_small())
                .center()
                .child(Icon::Plus.glyph(m.icon_xs(), k.c.text_base)),
        )
        .child(Text::Button.truncated(k, label).group_color(k.c.bg_accent))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            dispatch(d, Msg::Worktree(Win::Main, id, ShortcutId::NewWorktree), tx);
        })
}

fn projects(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>) -> El {
    let m = *k.ext::<Metrics>();
    let wide = s.settings.appearance.sidebar_expanded;
    let focus = s
        .current_parent()
        .filter(|_| s.settings.appearance.sidebar_focus);
    let mut rows = Vec::new();
    let servers: Vec<_> = s
        .known_servers()
        .into_iter()
        .filter(|&id| s.server_shown(id))
        .collect();
    let headings = wide && focus.is_none() && servers.iter().any(|id| !id.is_local());
    for (index, id) in servers.into_iter().enumerate() {
        if focus.is_some_and(|p| s.state.project_server(p) != Some(id)) {
            continue;
        }
        if headings {
            let heading = server_heading(s, k, stack, id);
            rows.push(if index > 0 {
                heading.mt(m.space_6())
            } else {
                heading
            });
        }
        for p in s
            .parents(id)
            .into_iter()
            .filter(|p| focus.is_none_or(|id| p.id == id))
        {
            let children = || s.children_of(p.id);
            let trees = p.status() == ProjectStatus::Available
                && s.trees_visible(p.id)
                && children().next().is_some();
            let open = trees && wide && s.sidebar.expanded.contains(&p.id);
            let mut parent = project(s, k, cx, stack, p, Some((trees, open)));
            if open {
                let mut nested = col()
                    .w_full()
                    .pt(m.space_2())
                    .pb(m.space_4())
                    .gap(m.space_1());
                for child in std::iter::once(p).chain(children()) {
                    nested.push_child(project(s, k, cx, stack, child, None));
                }
                let new = new_worktree(k, p.id);
                parent = col().w_full().child(parent).child(nested.child(new));
            }
            rows.push(parent);
        }
        if headings && !id.is_local() && s.state.server_identity(id).is_none() {
            rows.push(
                Text::Caption
                    .truncated(k, s.remote_label(id))
                    .font(m.popover_text(k.caption()).lh(m.space_13()))
                    .h(m.space_13())
                    .color(k.c.text_faint)
                    .mx(m.space_4()),
            );
        }
        if !s.settings.appearance.sidebar_focus || !wide {
            let add = memo(format!("add-{id}"), (wide, appearance(s, k, cx)), || {
                add_project(k, wide)
            });
            rows.push(menus::attach(s, stack, add, MenuTarget::Add(id)));
        }
    }
    let top = if wide && s.settings.appearance.sidebar_header_visible {
        m.space_10()
    } else if wide {
        m.space_4()
    } else {
        m.space_3()
    };
    let list =
        col()
            .w_full()
            .pt(top)
            .pb(m.space_6())
            .gap(if wide { m.space_4() } else { m.space_6() });
    let list = if wide {
        list.px(m.space_6())
    } else {
        list.items_center()
    };
    scroll_area(k, "projects", &tr!("Projects"), list.children(rows))
        .role("tree")
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .flex_basis(0.0)
}

fn add_project(k: &Kit, wide: bool) -> El {
    let m = k.ext::<Metrics>();
    let side = if wide {
        m.control_small()
    } else {
        m.icon_xxl()
    };
    let tile = row()
        .size(side, side)
        .center()
        .radius(k.radius.md)
        .fill(k.ext::<Colors>().surface)
        .child(Icon::Plus.glyph(m.icon_sm(), k.c.icon_muted));
    let name = tr!("Add Project");
    let row = row()
        .items_center()
        .radius(k.radius.md)
        .hover_fill(k.c.hover)
        .role("button")
        .label(name.clone())
        .child(tile);
    if wide {
        row.w_full()
            .px(m.space_4())
            .h(m.control())
            .gap(m.space_6())
            .child(
                Text::Label
                    .truncated(k, name)
                    .color(k.c.text_muted)
                    .shrink(),
            )
    } else {
        row.center()
            .size(m.sidebar_item(), m.sidebar_item())
            .help(name)
    }
}

fn collapsed(
    mut item: El,
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    p: &Project,
    active: bool,
    badge: Badge,
) -> El {
    let m = k.ext::<Metrics>();
    item = item
        .size(m.sidebar_item(), m.sidebar_item())
        .center()
        .help(&p.name)
        .child(tile(p, k, false, s.project_image(p.id)));
    if active {
        item = item
            .radius(m.space_9())
            .border(m.menu_check_border(), k.c.bg_accent);
    }
    if let Some(progress) = badge.progress(k, m.icon_lg()) {
        item.push_child(
            row()
                .absolute(m.space_3(), m.space_3())
                .size(m.icon_xxl(), m.icon_xxl())
                .radius(k.radius.md)
                .fill(k.c.bg_base.alpha(theme::BUSY_TILE))
                .center()
                .child(progress),
        );
    } else if let Some(dot) = project_mark(badge, k, cx, m.icon_sm()) {
        item.push_child(dot.pin(None, Some(-m.space_3()), Some(-m.space_3()), None));
    }
    item
}

fn highlight(mut item: El, k: &Kit, selected: bool, child: bool, marker: bool) -> El {
    let m = k.ext::<Metrics>();
    if selected {
        let fill = if child {
            k.c.hover
        } else {
            k.ext::<Colors>().surface
        };
        item = item.fill(fill).hover_fill(fill);
    }
    if marker {
        item = item.border(m.focus_width(), k.c.border_focus);
    }
    item
}

fn project(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    stack: &mut OverlayStack<Desktop>,
    p: &Project,
    group: Option<(bool, bool)>,
) -> El {
    let m = *k.ext::<Metrics>();
    let id = p.id;
    let child = group.is_none();
    let (trees, open) = group.unwrap_or_default();
    let active = if child {
        s.state.current_project_id() == Some(id)
    } else {
        s.current_parent() == Some(id)
    };
    let missing = p.status() == ProjectStatus::Missing;
    let wide = s.settings.appearance.sidebar_expanded;
    let badge = if open {
        Badge::None
    } else {
        s.project_badge(id, !child)
    };
    let remote = (!p.server_id.is_local()).then(|| server_name(s, p.server_id));
    let target = MenuTarget::Project(id, child);
    let manual = !child && s.settings.appearance.sidebar_project_order == ProjectOrder::Manual;
    let marker = s.sidebar.drop_target == Some(id) && !child;
    let image = s.project_image(id);
    let version = (
        (
            &p.name,
            p.color.as_str(),
            &p.icon,
            remote.as_deref(),
            image.map(rune::Pixels::signature),
        ),
        group,
        active,
        missing,
        wide,
        badge,
        manual,
        marker,
        appearance(s, k, cx),
    );
    let item = memo(format!("project-cell-{id}-{child}"), version, || {
        let mut item = row()
            .role("treeitem")
            .label(&p.name)
            .description(description(p, child, missing, remote.as_deref(), badge))
            .a11y_selected(active)
            .hover_group_pointer()
            .w_full()
            .items_center()
            .h(m.control())
            .radius(k.radius.md)
            .hover_fill(k.c.hover)
            .cursor(Cursor::Pointer)
            .press_on_return()
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                if missing {
                    return;
                }
                if trees {
                    act(d, Action::Expand(id), tx);
                } else {
                    dispatch(d, Msg::Project(Win::Main, ProjectCmd::Select(id)), tx);
                }
            });
        if trees {
            item = item.expanded(open);
        }
        item = highlight(item, k, active && wide, child, marker);
        if wide {
            item = item.px(m.space_4()).gap(m.space_6());
            if child {
                item = item.child(row().w(m.control_small()).center().children(project_mark(
                    badge,
                    k,
                    cx,
                    m.icon_sm(),
                )));
            } else {
                item = item.child(tile(p, k, wide, image));
            }
            item = details(item, p, k, cx, group, badge);
        } else {
            item = collapsed(item, s, k, cx, p, active, badge);
        }
        if missing {
            item = item.layer_opacity(theme::MISSING_OPACITY).child(
                Icon::TriangleAlert
                    .glyph(m.icon_xs(), k.c.warning.icon)
                    .pin(None, Some(0.0), Some(0.0), None),
            );
        }
        if manual && !missing {
            item = reorder(item, id);
        }
        item
    });
    menus::attach(s, stack, item, target)
}

fn description(
    p: &Project,
    child: bool,
    missing: bool,
    remote: Option<&str>,
    badge: Badge,
) -> String {
    let primary = child && p.parent_id.is_none();
    [
        primary.then(|| tr!("PRIMARY")),
        missing.then(|| {
            if child {
                tr!("Folder missing")
            } else {
                tr!("Project folder is missing")
            }
        }),
        remote.map(|name| tr!("Remote project on %@", name)),
        badge.description(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn details(
    mut item: El,
    p: &Project,
    k: &Kit,
    cx: &Cx<Desktop>,
    group: Option<(bool, bool)>,
    badge: Badge,
) -> El {
    let m = *k.ext::<Metrics>();
    let child = group.is_none();
    let target = MenuTarget::Project(p.id, child);
    let style = if child { Text::Body } else { Text::Label };
    let mut title = row()
        .items_center()
        .gap(m.space_4())
        .min_w(0.0)
        .grow(1.0)
        .child(style.truncated(k, &p.name).min_w(0.0).shrink());
    if child && p.parent_id.is_none() {
        title.push_child(
            row()
                .px(m.space_4())
                .py(m.space_1())
                .radius(m.radius_full())
                .fill(k.ext::<Colors>().surface)
                .child(Text::Caption.truncated(k, tr!("PRIMARY")).font(m.micro())),
        );
    }
    item.push_child(title);
    if !child {
        item.extend_children(project_mark(badge, k, cx, m.icon_sm()));
    }
    if let Some((true, open)) = group {
        let id = p.id;
        let (arrow, label) = if open {
            (Icon::ChevronDown, tr!("Collapse Worktrees"))
        } else {
            (Icon::ChevronRight, tr!("Expand Worktrees"))
        };
        item.push_child(
            Button::toolbar(k, arrow, label, m.control_small(), m.icon_xs())
                .expanded(open)
                .on_press(move |d: &mut Desktop, tx: &mut Tx| act(d, Action::Expand(id), tx)),
        );
    }
    item.child(
        icon(k, Icon::Ellipsis, tr!("Actions for %@", &p.name))
            .size(m.control_small(), m.control_small())
            .pin(
                None,
                Some(m.space_4()),
                Some(if group.is_some_and(|g| g.0) {
                    m.space_24()
                } else {
                    m.space_4()
                }),
                None,
            )
            .group_opacity(0.0, 1.0)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                menus::open(d, target, tx.press_point().map(|p| p.window()));
            }),
    )
}

fn project_mark(badge: Badge, k: &Kit, cx: &Cx<Desktop>, side: f32) -> Option<El> {
    let m = k.ext::<Metrics>();
    let mark = match badge {
        Badge::Waiting => Status::Warning.dot_sized(k, cx, m.space_8()),
        Badge::Done => Status::Accent.dot_sized(k, cx, m.space_8()),
        _ => badge.progress(k, side)?,
    };
    Some(row().size(m.space_18(), m.space_18()).center().child(mark))
}

fn tile(p: &Project, k: &Kit, wide: bool, image: Option<&rune::Pixels>) -> El {
    let m = *k.ext::<Metrics>();
    let size = if wide {
        m.control_small()
    } else {
        m.icon_xxl()
    };
    let scale = size / m.icon_xxl();
    let radius = k.radius.md * scale;
    let m = m.times(scale);
    let color = parse_hex(p.color.as_str()).unwrap_or(k.c.bg_accent);
    let (background, foreground) = theme::project_tile(color, k.dark);
    let tile = row()
        .size(size, size)
        .center()
        .clip_rounded(radius)
        .group_opacity(1.0, theme::TILE_HOVER);
    if let Some(image) = image {
        return if p.logo.is_some() {
            tile.pixels_fit(image, rune::SurfaceFit::Fill)
        } else {
            tile.fill(background).child(
                el().size(size, size)
                    .pixels_fit(image, rune::SurfaceFit::Fit),
            )
        };
    }
    let tile = tile.fill(background);
    #[cfg(target_os = "macos")]
    if let Some(name) = p.icon.as_deref().and_then(|v| v.strip_prefix("sf:"))
        && let Some(symbol) = muxy_ui_next::system_symbol(name, m.icon_lg())
    {
        return tile.child(
            el().size(m.icon_lg(), m.icon_lg())
                .pixels_fit(&symbol, rune::SurfaceFit::Fit)
                .pixels_tint(foreground),
        );
    }
    let (label, font) = p
        .icon
        .as_ref()
        .filter(|v| !v.starts_with("sf:"))
        .map_or_else(
            || (muxy_app_core::initial(&p.name).to_uppercase(), m.mark()),
            |v| (v.clone(), m.emoji()),
        );
    tile.child(rune::text(label).font(font).color(foreground))
}

fn reorder(item: El, id: ProjectId) -> El {
    item.drag_payload(id)
        .on_payload_drag_start(|d: &mut Desktop, _, _| d.model.sidebar.dragging = true)
        .on_payload_drag_end(|d: &mut Desktop, _, _| {
            d.model.sidebar.dragging = false;
            d.model.sidebar.drop_target = None;
        })
        .accepts_payload(move |d: &Desktop, p| {
            p.downcast_ref::<ProjectId>().is_some_and(|&from| {
                from != id && d.model.state.project_server(from) == d.model.state.project_server(id)
            })
        })
        .on_payload_hover(move |d: &mut Desktop, event, tx| {
            let next = (event.phase() != rune::PayloadHoverPhase::Leave).then_some(id);
            if d.model.sidebar.drop_target == next {
                tx.live_only();
            } else {
                d.model.sidebar.drop_target = next;
            }
        })
        .on_payload_drop_as(move |d: &mut Desktop, from: &ProjectId, _, tx| {
            if d.model.settings.appearance.sidebar_project_order == ProjectOrder::Manual
                && d.model.state.project_server(*from) == d.model.state.project_server(id)
            {
                dispatch(d, Msg::Project(Win::Main, ProjectCmd::Move(*from, id)), tx);
            }
        })
}
