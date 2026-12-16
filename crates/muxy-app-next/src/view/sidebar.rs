mod menus;

use super::{
    Button, ButtonKind, Cx, Desktop, El, Icon, Kit, Metrics, Msg, OverlayStack, ProjectCmd,
    ProjectStatus, S, ServerId, ServerStatus, Text, Win, col, dispatch, row, tr,
};
use crate::state::{
    activity::Badge,
    sidebar::{Action, MenuTarget},
    sidebar_peek::Peek,
};
use muxy_app_core::{
    Project, ProjectId,
    settings::{HostFilter, ProjectOrder, SidebarCollapsedStyle},
};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::{
    Placement, Popover, Size, Status,
    motion::Token,
    scroll_area,
    theme::{Colors, parse_hex},
};
use rune::{Cursor, Phase, Transition, Tx, el, memo};
use std::borrow::Cow;

fn act(d: &mut Desktop, cmd: Action, tx: &mut Tx) {
    dispatch(d, Msg::Sidebar(cmd), tx);
}

fn icon(k: &Kit, icon: Icon, name: impl Into<String>) -> El {
    Button::icon_only(ButtonKind::Ghost, icon, name).build(k)
}

pub(super) fn appearance<'a>(
    s: &'a S,
    k: &Kit,
    cx: &Cx<Desktop>,
) -> impl std::hash::Hash + use<'a> {
    (
        s.settings.appearance.theme(cx.system_dark()),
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
        let margin = m.space_4();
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
            let card = panel(s, k, cx, stack, width)
                .key("sidebar")
                .absolute(margin, margin)
                .h((height - margin - margin).max(0.0))
                .clip_rounded(k.radius.lg)
                .border(m.stroke(), k.c.border_base)
                .transition(Transition::offset(-width - margin, 0.0))
                .on_background_press(|_: &mut Desktop| {});
            layer = layer.child(Token::Standard.apply(card, cx));
        }
        if peek == Peek::Pinned {
            layer = layer.on_any_press(|d: &mut Desktop, _, p, tx| {
                if p.y >= 0.0
                    && (p.x > p.w || p.y > p.h)
                    && !d.model.sidebar.menu.is_open()
                    && !d.model.sidebar.filter
                {
                    act(d, Action::Dismiss, tx);
                }
            });
        }
        return (0.0, Some(layer));
    }
    let mut dock = col()
        .absolute(0.0, top)
        .w(width)
        .h((cx.window_height() - top).max(0.0))
        .key("sidebar")
        .clip_rounded(0.0)
        .fill(k.c.layer_03);
    if width > 0.0 {
        dock = dock
            .child(panel(s, k, cx, stack, width - m.stroke()))
            .child(
                el().absolute(width - m.stroke(), 0.0)
                    .w(m.stroke())
                    .h_full()
                    .fill(k.c.border_base),
            );
        if a.sidebar_expanded {
            let hit = m.space_4();
            dock = dock.child(
                el().key("sidebar-grip")
                    .absolute(width - hit, 0.0)
                    .w(hit)
                    .h_full()
                    .cursor(Cursor::ResizeEw)
                    .hover_fill(k.c.bg_accent)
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
        }
    }
    (width, Some(Token::Standard.apply(dock, cx)))
}

fn server_name(s: &S, id: ServerId) -> Cow<'_, str> {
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
        button.push_child(dot.dot(k, cx).absolute(m.space_20(), m.space_2()));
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
            Icon::Agents,
            tr!("Agents"),
        )
        .key("agents-panel-button");
        return Some(marked(agents, s.agent_status(), k, cx));
    }
    None
}

fn panel(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>, width: f32) -> El {
    let m = *k.ext::<Metrics>();
    let a = &s.settings.appearance;
    let wide = a.sidebar_expanded;
    let focus = s.current_parent().filter(|_| a.sidebar_focus);
    let mut panel = col()
        .instant_changes()
        .w(width)
        .h_full()
        .fill(k.c.layer_03)
        .items_center()
        .py(m.space_4())
        .gap(m.space_4());
    if a.sidebar_header_visible || focus.is_some() {
        let label = if focus.is_some() {
            tr!("Focused Project")
        } else {
            s.state
                .active_workspace()
                .map_or_else(|| tr!("All Projects"), |w| Cow::Borrowed(w.name.as_str()))
        };
        let trigger = if wide {
            row()
                .items_center()
                .grow(1.0)
                .min_w(0.0)
                .gap(m.space_4())
                .h(m.control())
                .hover_fill(k.c.hover)
                .radius(k.radius.sm)
                .child(Text::Body.truncated(k, label.as_ref()).shrink())
                .child(Icon::ChevronDown.build(k, Size::Compact, k.c.icon_muted))
                .label(label)
                .role("button")
        } else {
            icon(k, Icon::Filter, label)
        };
        let mut header = if wide { row() } else { col() }
            .items_center()
            .px(m.space_6())
            .w_full()
            .child(menus::attach(s, stack, trigger, MenuTarget::Workspace));
        if a.sidebar_header_visible {
            header = header
                .child(menus::attach(
                    s,
                    stack,
                    icon(k, Icon::ArrowUpDown, tr!("Sort Projects")),
                    MenuTarget::Sort,
                ))
                .child(super::titlebar::button(
                    s,
                    k,
                    ShortcutId::ToggleAgentsPanel,
                    Icon::Activity,
                    tr!("Show agents panel"),
                ));
        }
        panel = panel.child(header);
    }
    panel = panel.child(projects(s, k, cx, stack));
    if let Some(agents) = agents_button(s, k, cx) {
        panel.push_child(agents);
    }
    if a.sidebar_footer_visible {
        let status = remote_status(s);
        let mut build = || footer(s, k, cx, stack, status);
        let menu = s.sidebar.target == Some(MenuTarget::Extensions) && s.sidebar.menu.is_open();
        let footer = if s.sidebar.filter || menu {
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
    let mut footer = if wide {
        row().w_full().px(m.space_6()).gap(m.space_2())
    } else {
        col().gap(m.space_12()).pb(m.space_6())
    }
    .items_center();
    if !s.settings.servers.is_empty() {
        footer.push_child(filter(s, k, stack));
    }
    if wide {
        footer.push_child(el().grow(1.0));
    }
    let extensions = Button::icon_only(
        ButtonKind::Ghost,
        Icon::Extensions,
        updates(s, tr!("Extensions")),
    )
    .ink(k.c.icon_muted)
    .build(k);
    let extensions = marked(
        extensions,
        (s.extension_updates > 0).then_some(Status::Accent),
        k,
        cx,
    );
    footer.push_child(menus::attach(s, stack, extensions, MenuTarget::Extensions));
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
        let button = super::titlebar::button(s, k, ShortcutId::ShowServers, Icon::Globe, name)
            .key("remote-servers-section");
        footer.push_child(marked(button, dot, k, cx));
    }
    footer.child(
        super::titlebar::button(
            s,
            k,
            ShortcutId::OpenSettings,
            Icon::Settings,
            tr!("Settings"),
        )
        .key("settings-button"),
    )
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
    for id in servers {
        if headings {
            let name = server_name(s, id);
            let error = s.server_error(id);
            let state = s.server_status(id);
            let status = match state {
                ServerStatus::Connected => Status::Accent,
                ServerStatus::Disconnected if error.is_some() => Status::Danger,
                ServerStatus::Disconnected => Status::Neutral,
                _ => Status::Warning,
            };
            let heading = row()
                .w_full()
                .items_center()
                .h(m.control())
                .gap(m.space_8())
                .px(m.space_8())
                .hover_fill(k.c.hover)
                .radius(k.radius.md)
                .role("button")
                .label(name.as_ref())
                .description(error.map_or_else(|| state.label(), Cow::Borrowed))
                .child(status.dot(k, cx))
                .child(Text::Label.truncated(k, name).min_w(0.0).grow(1.0))
                .child(Icon::Ellipsis.build(k, Size::Default, k.c.icon_muted));
            rows.push(menus::attach(s, stack, heading, MenuTarget::Server(id)));
        }
        for p in s
            .parents(id)
            .into_iter()
            .filter(|p| focus.is_none_or(|id| p.id == id))
        {
            let children = || {
                s.state
                    .projects()
                    .iter()
                    .filter(|c| c.parent_id == Some(p.id))
            };
            let trees = p.status() == ProjectStatus::Available
                && s.trees_visible(p.id)
                && children().next().is_some();
            let open = trees && wide && s.sidebar.expanded.contains(&p.id);
            rows.push(project(s, k, cx, stack, p, Some((trees, open))));
            if open {
                for child in std::iter::once(p).chain(children()) {
                    rows.push(project(s, k, cx, stack, child, None));
                }
                rows.push(
                    Button::new(ButtonKind::Ghost, tr!("New Worktree"))
                        .icon(Icon::Plus)
                        .state(muxy_ui_next::State::Disabled)
                        .build(k),
                );
            }
        }
        if focus.is_none() {
            let add = memo(format!("add-{id}"), (wide, appearance(s, k, cx)), || {
                add_project(k, wide)
            });
            rows.push(menus::attach(s, stack, add, MenuTarget::Add(id)));
        }
    }
    let height = f32::from(u16::try_from(rows.len()).unwrap_or(u16::MAX))
        * (m.control_large() + m.space_8());
    let list = col()
        .w_full()
        .gap(m.space_4())
        .px(m.space_4())
        .children(rows);
    let name = tr!("Projects");
    let fits = cx
        .layout_size("project-list")
        .is_some_and(|[_, available]| height <= available);
    let body = if fits {
        list.key("projects").label(name)
    } else {
        scroll_area(k, "projects", &name, list)
            .w_full()
            .flex_basis(0.0)
    };
    col()
        .key("project-list")
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .flex_basis(0.0)
        .child(body.role("tree"))
}

fn add_project(k: &Kit, wide: bool) -> El {
    let m = *k.ext::<Metrics>();
    if wide {
        row()
            .w_full()
            .items_center()
            .px(m.space_6())
            .h(m.control_large())
            .gap(m.space_8())
            .radius(k.radius.md)
            .hover_fill(k.c.hover)
            .role("button")
            .label(tr!("Add Project"))
            .child(
                row()
                    .size(m.control_compact(), m.control_compact())
                    .center()
                    .child(Icon::Plus.build(k, Size::Default, k.c.icon_muted)),
            )
            .child(
                Text::Body
                    .truncated(k, tr!("Add Project"))
                    .color(k.c.text_muted)
                    .shrink(),
            )
    } else {
        icon(k, Icon::Plus, tr!("Add Project"))
            .fill(k.c.hover)
            .radius(k.radius.md)
            .mx(m.space_4())
    }
}

fn filter(s: &S, k: &Kit, stack: &mut OverlayStack<Desktop>) -> El {
    let m = *k.ext::<Metrics>();
    let current = s.settings.appearance.sidebar_hosts;
    let name = tr!("Servers");
    let popup = s.sidebar.filter.then(|| {
        let mut body = col().gap(m.space_2()).w_full();
        let option = |name: Cow<'_, str>, checked, cmd| {
            let mut item = Button::new(ButtonKind::Ghost, name);
            if checked {
                item = item.icon(Icon::Check);
            }
            item.build(k)
                .w_full()
                .on_press(move |d: &mut Desktop, tx: &mut Tx| act(d, cmd, tx))
        };
        for (f, n) in [
            (HostFilter::All, tr!("All Servers")),
            (HostFilter::Online, tr!("Online Servers")),
        ] {
            body = body.child(option(n, current == f, Action::Filter(f)));
        }
        body = body.child(super::Divider::horizontal().build(k));
        for id in s.known_servers() {
            body = body.child(
                option(server_name(s, id), s.server_shown(id), Action::Server(id))
                    .key(format!("host-{id}")),
            );
        }
        Popover {
            name: &name,
            placement: Placement::TopStart,
            width: Some(m.menu_width()),
            boundary: None,
            body,
        }
    });
    let trigger = icon(k, Icon::Filter, name.as_ref())
        .on_press(|d: &mut Desktop| d.model.sidebar.filter = !d.model.sidebar.filter);
    stack.popover("server-filter", trigger, popup, |d, _| {
        d.model.sidebar.filter = false;
    })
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
        s.current_parent() == Some(id) && !open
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
            .h(m.control_large() + m.space_4())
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
        if active && wide {
            item = item.fill(k.ext::<Colors>().accent_soft);
        }
        if marker || (active && !wide) {
            item = item.border(m.focus_width(), k.c.border_focus);
        }
        let tile = if child {
            Icon::GitBranch.build(k, Size::Compact, k.c.icon_muted)
        } else {
            tile(p, k, wide, missing, image)
        };
        if wide {
            item = details(item.child(tile), p, k, cx, group, badge);
        } else {
            item = item.center().help(&p.name).child(badge.glyph(tile, k, cx));
        }
        if manual {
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
    item = item
        .pl(if child { m.space_24() } else { m.space_6() })
        .gap(m.space_8())
        .child(
            Text::Body
                .truncated(k, &p.name)
                .color(if p.status() == ProjectStatus::Missing {
                    k.c.text_muted
                } else {
                    k.c.text_base
                })
                .min_w(0.0)
                .grow(1.0),
        );
    if child && p.parent_id.is_none() {
        item = item.child(
            Text::Caption
                .truncated(k, tr!("PRIMARY"))
                .color(k.c.text_muted),
        );
    }
    if badge != Badge::None {
        item = item.child(badge.glyph(
            Icon::Activity.build(k, Size::Default, k.c.icon_muted),
            k,
            cx,
        ));
    }
    if let Some((true, open)) = group {
        item = item.child(
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            }
            .build(k, Size::Compact, k.c.icon_muted),
        );
    }
    item = item.child(
        icon(k, Icon::Ellipsis, tr!("Actions for %@", &p.name))
            .group_opacity(0.0, 1.0)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                menus::open(d, target, tx.press_point().map(|p| p.window()));
            }),
    );
    item
}

fn tile(p: &Project, k: &Kit, wide: bool, missing: bool, image: Option<&rune::Pixels>) -> El {
    let m = *k.ext::<Metrics>();
    let size = if wide {
        m.control_compact()
    } else {
        m.control()
    };
    let color = parse_hex(p.color.as_str()).unwrap_or(k.c.bg_accent);
    let tile = row()
        .size(size, size)
        .center()
        .clip_rounded(k.radius.md)
        .fill(color);
    if missing {
        return tile.child(Icon::CircleAlert.build(k, Size::Default, k.c.text_base));
    }
    if let Some(image) = image {
        if p.logo.is_some() {
            return el()
                .size(size, size)
                .clip_rounded(k.radius.md)
                .pixels_fit(image, rune::SurfaceFit::Fit);
        }
        return tile.child(
            el().size(m.icon_md(), m.icon_md())
                .pixels_fit(image, rune::SurfaceFit::Fit),
        );
    }
    #[cfg(target_os = "macos")]
    if let Some(name) = p.icon.as_deref().and_then(|v| v.strip_prefix("sf:"))
        && let Some(symbol) = muxy_ui_next::system_symbol(name, m.icon_md())
    {
        return tile.child(
            el().size(m.icon_md(), m.icon_md())
                .pixels_fit(&symbol, rune::SurfaceFit::Fit)
                .pixels_tint(muxy_ui_next::theme::tile_ink(color)),
        );
    }
    let label = p
        .icon
        .as_ref()
        .filter(|v| !v.starts_with("sf:"))
        .cloned()
        .unwrap_or_else(|| muxy_app_core::initial(&p.name).to_uppercase());
    tile.child(
        Text::Title
            .truncated(k, label)
            .color(muxy_ui_next::theme::tile_ink(color)),
    )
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
