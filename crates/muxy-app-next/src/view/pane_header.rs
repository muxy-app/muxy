use super::{floating, move_drag};
use crate::state::floating::Action;
use crate::state::moves::Moving;
use muxy_app_core::FloatScope;
use muxy_app_core::{Direction, Pane};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::theme;
use rune::{Color, Tx, memo, row_reverse};

use super::{
    Button, Cx, Desktop, El, Icon, Kit, Metrics, Msg, PaneContent, PaneId, S, Tab, TabCmd, Text,
    Win, col, dispatch, motion, row, terminal, tr,
};
use crate::state::{input::focus, messages::SessionCmd};

pub(super) fn frame(
    d: &Desktop,
    k: &Kit,
    cx: &Cx<Desktop>,
    tab: &Tab,
    pane: &Pane,
    host: El,
    animated: bool,
) -> El {
    let id = pane.id;
    let win = Win::key(cx.window_key());
    let active = d.model.active(win);
    let focused = active == Some(id);
    let zoomed = tab.zoomed == Some(id);
    let terminal = matches!(pane.content, PaneContent::Terminal { .. });
    let kind = match pane.content {
        PaneContent::Terminal { .. } => tr!("Terminal"),
        PaneContent::Settings => tr!("Settings"),
        PaneContent::Servers => tr!("Servers"),
        PaneContent::Browser(_) => tr!("Browser"),
        PaneContent::Webview(_) => tr!("Extension"),
    };
    let title = d.model.browser_title(id).unwrap_or(&pane.title);
    let name = if title.is_empty() || title == kind {
        kind
    } else {
        tr!("%@: %@", kind.as_ref(), title)
    };
    let mut frame = col()
        .key(format!("frame-{id}"))
        .role("group")
        .label(name)
        .w_full()
        .h_full()
        .hover_group_pointer()
        .on_hover_change(move |d: &mut Desktop, inside, _| {
            let ui = d.model.windows.entry(win).or_default();
            if inside {
                ui.hovered_pane = Some(id);
            } else if ui.hovered_pane == Some(id) {
                ui.hovered_pane = None;
            }
        });
    if focused || zoomed {
        let state = match (focused, zoomed) {
            (true, true) => tr!("%@, %@", tr!("Focused").as_ref(), tr!("Zoomed").as_ref()),
            (true, false) => tr!("Focused"),
            _ => tr!("Zoomed"),
        };
        frame = frame.description(state);
    }
    if d.model
        .windows
        .get(&win)
        .is_some_and(|ui| ui.settle_pane == Some(id))
    {
        frame = motion::Token::Emphasized.apply(frame, cx).motion_snaps();
    } else if animated {
        frame = motion::Token::Standard
            .apply(frame.clip_rounded(0.0), cx)
            .motion_snaps();
    }
    let colors = d.paint.get(&(win, id)).map_or(
        [super::backdrop(&d.model, k), k.c.text_base],
        terminal::PanePaint::header_colors,
    );
    let mut body = col().w_full().h_full().instant_changes();
    if terminal && d.model.settings.appearance.pane_headers {
        let selected = focused
            || tab
                .window
                .as_ref()
                .is_some_and(|w| w.is_floating() && w.active_pane() == Some(id));
        body = body.child(header(&d.model, k, cx, tab, pane, colors, selected));
    }
    move_drag::fade(
        &d.model,
        Moving::Pane(id),
        frame.child(body.child(host.flex_basis(0.0).grow(1.0).min_h(0.0))),
    )
}

pub(super) fn headers_on_top(s: &S, tab: &Tab) -> bool {
    s.settings.appearance.pane_headers
        && tab.zoomed.is_none()
        && tab
            .layout
            .rects()
            .into_iter()
            .filter(|(_, r)| r[1] == 0.0)
            .all(|(p, _)| {
                s.state
                    .pane(p)
                    .is_some_and(|p| matches!(p.content, PaneContent::Terminal { .. }))
            })
}

fn edges(s: &S, tab: &Tab, id: PaneId, cx: &Cx<Desktop>, m: Metrics) -> (bool, f32, f32) {
    let (mut left, mut right) = (m.space_12(), m.space_8());
    if tab.detached()
        && headers_on_top(s, tab)
        && let Some((_, [x, 0.0, width, _])) =
            tab.layout.rects().into_iter().find(|(p, _)| *p == id)
    {
        if !tab.floating() {
            let inset = cx.chrome_insets();
            if x == 0.0 {
                left += if cfg!(target_os = "macos") {
                    m.traffic_lights()
                } else {
                    inset.leading
                };
            }
            if x + width >= 1.0 - f32::EPSILON {
                right += inset.trailing;
            }
        }
        return (true, left, right);
    }
    (false, left, right)
}

fn space(top: bool, tab: &Tab, id: PaneId) -> El {
    let space = row().key(format!("header-space-{id}")).grow(1.0).h_full();
    if top {
        floating::handle(space, tab)
    } else {
        space
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                focus(d, id, tx);
            })
            .press_on_down()
            .focusable(false)
    }
}

fn header_row(bg: Color, backdrop: Color) -> El {
    if bg.alpha(backdrop.a) == backdrop {
        return row();
    }
    if backdrop.a >= 1.0 {
        return row().fill(bg);
    }
    row().child(
        rune::el()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(bg)
            .blend_mode(rune::BlendMode::SrcAtop),
    )
}

fn action_keys(s: &S) -> [Option<&str>; 5] {
    [
        ShortcutId::ClosePane,
        ShortcutId::ToggleZoomPane,
        ShortcutId::FloatPane,
        ShortcutId::SplitDown,
        ShortcutId::SplitRight,
    ]
    .map(|id| {
        s.settings
            .keymap
            .chord(id)
            .map(muxy_app_core::settings::KeyChord::as_str)
    })
}

fn header(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    tab: &Tab,
    pane: &Pane,
    [bg, ink]: [Color; 2],
    focused: bool,
) -> El {
    let id = pane.id;
    let m = k.ext::<Metrics>();
    let (title, folder) = s.header_text(pane);
    let bell = s.bells.contains(&id);
    let split = tab.panes.len() > 1;
    let closable = !tab.pinned || split;
    let zoomed = tab.zoomed == Some(id);
    let backdrop = super::backdrop(s, k);
    let ink = if focused {
        ink
    } else {
        ink.alpha(theme::terminal::UNFOCUSED_OPACITY)
    };
    let show = focused
        || s.windows
            .get(&Win::key(cx.window_key()))
            .is_some_and(|ui| ui.hovered_pane == Some(id));
    let agent = s
        .provider(pane)
        .map(|p| (p, s.badge(std::slice::from_ref(pane))));
    let (top, left, right) = edges(s, tab, id, cx, *m);
    let version = (
        (agent, action_keys(s)),
        &title,
        &folder,
        (focused, show),
        bell,
        pane.proxy,
        split,
        closable,
        (
            zoomed,
            top,
            tab.window
                .as_ref()
                .map(|w| (w.id, w.floating().map(|f| f.scope == FloatScope::Project))),
        ),
        [bg, backdrop, ink, k.c.bg_accent, k.c.text_muted],
        [m.multiplier(), left, right].map(f32::to_bits),
        muxy_core::l10n::language()
            .as_ref()
            .map(std::sync::Arc::as_ptr),
    );
    memo(format!("header-{id}"), version, || {
        let (icon, tint) = if bell {
            (Icon::Bell, k.c.bg_accent)
        } else if pane.proxy {
            (Icon::Network, k.c.bg_accent)
        } else {
            (Icon::Terminal, ink)
        };
        let glyph = agent.map_or_else(
            || icon.glyph(m.space_13(), tint),
            |(provider, badge)| {
                let icon = super::activity::provider(provider).sized(m.space_13(), ink);
                super::activity::decorate(icon, badge, k, cx)
            },
        );
        let handle = handle(k, id, ink, zoomed, glyph, &title, folder.as_deref());
        let count = 3
            + u16::from(closable)
            + u16::from(zoomed || split)
            + u16::from(tab.detached())
            + u16::from(tab.floating());
        let reserve = if show {
            f32::from(count) * m.control_medium() + m.space_4()
        } else {
            0.0
        };
        let actions =
            actions(s, k, tab, id, ink).pin(Some(left), Some(m.space_6()), Some(right), None);
        header_row(bg, backdrop)
            .w_full()
            .h(m.title_bar_height())
            .pl(left)
            .pr(right + reserve)
            .items_center()
            .clip_rounded(0.0)
            .child(handle)
            .child(space(top, tab, id))
            .child(if show {
                actions
            } else {
                actions.group_opacity(0.0, 1.0)
            })
            .on_secondary_press(move |d: &mut Desktop, p, tx| {
                if focus(d, id, tx) {
                    d.model.terminal_menu(id, p, None);
                }
            })
    })
}

fn handle(
    k: &Kit,
    id: PaneId,
    ink: Color,
    zoomed: bool,
    icon: El,
    title: &str,
    folder: Option<&str>,
) -> El {
    let m = k.ext::<Metrics>();
    let mut handle = row()
        .key(format!("header-handle-{id}"))
        .items_center()
        .shrink()
        .min_w(0.0)
        .h(m.control_medium())
        .ml(-m.space_6())
        .px(m.space_6())
        .clip_rounded(k.radius.md)
        .gap(m.space_6())
        .child(handle_icon(k, ink, zoomed, icon))
        .child(Text::Field.truncated(k, title).color(ink).shrink())
        .on_drag(move |d: &mut Desktop, p, tx| {
            move_drag::track(d, Moving::Pane(id), p, tx);
        })
        .focusable(false);
    if let Some(folder) = folder {
        handle = handle.child(
            Text::Field
                .truncated(k, folder)
                .color(ink.alpha(ink.a * theme::PATH_OPACITY))
                .shrink_by(1000.0),
        );
    }
    if !zoomed {
        handle = handle
            .hover_group_pointer()
            .hover_fill(ink.alpha(theme::HANDLE_HOVER));
    }
    handle
}

fn handle_icon(k: &Kit, ink: Color, zoomed: bool, icon: El) -> El {
    let side = k.ext::<Metrics>().space_13();
    let slot = row().size(side, side).center();
    if zoomed {
        return slot.child(icon);
    }
    slot.child(icon.group_opacity(1.0, 0.0)).child(
        Icon::Move
            .sized(side, ink)
            .absolute(0.0, 0.0)
            .group_opacity(0.0, 1.0),
    )
}

fn action_button(k: &Kit, icon: Icon, name: impl Into<String>, ink: Option<Color>) -> El {
    let m = k.ext::<Metrics>();
    let Some(ink) = ink else {
        return Button::toolbar(k, icon, name, m.control_medium(), m.icon_md());
    };
    let name = name.into();
    row()
        .size(m.control_small(), m.control_small())
        .center()
        .role("button")
        .label(&name)
        .help(name)
        .cursor(rune::Cursor::Pointer)
        .tab_always(true)
        .press_on_return()
        .radius(k.radius.sm)
        .hover_fill(ink.alpha(ink.a * theme::ACTION_HOVER))
        .child(icon.sized(m.icon_md(), ink.alpha(ink.a * theme::PATH_OPACITY)))
}

fn return_button(k: &Kit, id: PaneId, ink: Option<Color>) -> El {
    action_button(k, Icon::AppWindow, tr!("Move to Main Window"), ink)
        .key(format!("header-return-{id}"))
        .on_press(|_: &mut Desktop, tx: &mut Tx| {
            tx.dispatch_action(ShortcutId::MoveTabToMainWindow.name());
        })
}

pub(super) fn surface(d: &Desktop, k: &Kit, cx: &Cx<Desktop>, tab: &Tab) -> El {
    let body = super::tab_view(d, k, tab, cx);
    let Some(pane) = d.model.state.shown_pane(tab) else {
        return body;
    };
    if headers_on_top(&d.model, tab) {
        return body;
    }
    let m = k.ext::<Metrics>();
    let inset = cx.chrome_insets();
    let mut title = row()
        .key(format!("tab-window-titlebar-{pane}"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .items_center()
        .gap(m.space_6());
    if let Some(color) = tab
        .color
        .as_ref()
        .and_then(|c| theme::parse_hex(c.as_str()))
    {
        title.push_child(
            rune::el()
                .size(m.space_8(), m.space_8())
                .radius(m.radius_full())
                .fill(color),
        );
    }
    title.push_child(
        Text::Body
            .truncated(k, tab.title(Some(pane)))
            .font(Metrics::semibold(k.ty.body))
            .shrink(),
    );
    if let Some(p) = d.model.state.pane_project(pane) {
        title = title.child(
            Text::Caption
                .truncated(k, &p.name)
                .color(k.c.text_muted)
                .shrink(),
        );
    }
    let (leading, trailing) = if tab.floating() {
        (m.space_10(), m.space_4())
    } else {
        (
            if cfg!(target_os = "macos") {
                m.traffic_lights()
            } else {
                m.space_10()
            },
            inset.trailing + m.space_6(),
        )
    };
    let controls = if tab.floating() {
        let close = action_button(k, Icon::X, tr!("Close"), None);
        let id = tab.id;
        float_actions(
            row_reverse().gap(m.space_4()).child(close.on_press(
                move |d: &mut Desktop, tx: &mut Tx| {
                    super::tab_strip::act(d, TabCmd::Close(id), tx);
                },
            )),
            k,
            tab,
            pane,
            None,
        )
    } else {
        return_button(k, pane, None).key(format!("bar-return-{pane}"))
    };
    let bar = row()
        .w_full()
        .h(m.control_large())
        .fill(k.c.bg_base)
        .pl(leading)
        .pr(trailing)
        .gap(m.space_4())
        .items_center()
        .child(floating::handle(title, tab))
        .child(controls);
    col()
        .w_full()
        .h_full()
        .child(bar)
        .child(super::Divider::horizontal().build(k))
        .child(body.min_h(0.0).flex_basis(0.0).grow(1.0))
}

fn float_actions(actions: El, k: &Kit, tab: &Tab, pane: PaneId, ink: Option<Color>) -> El {
    let Some(w) = tab.window.as_ref() else {
        return actions;
    };
    let id = w.id;
    let global = w
        .floating()
        .is_some_and(|f| f.scope == FloatScope::AllProjects);
    let button = |action: &str, icon, label| {
        action_button(k, icon, label, ink).key(format!("header-{action}-{pane}"))
    };
    let (scope, label, icon) = if global {
        (
            FloatScope::Project,
            tr!("Show Only in This Project"),
            Icon::Globe,
        )
    } else {
        (
            FloatScope::AllProjects,
            tr!("Show in All Projects"),
            Icon::Folder,
        )
    };
    actions
        .child(
            button("dock", Icon::AppWindow, tr!("Dock as Tab")).on_press(
                move |d: &mut Desktop, tx: &mut Tx| {
                    if let Some(cmd) = d.model.return_tab(Win::Tab(id)) {
                        super::tab_strip::act(d, cmd, tx);
                    }
                },
            ),
        )
        .child(
            button("minimize", Icon::Minimize, tr!("Minimize")).on_press(
                move |d: &mut Desktop, tx: &mut Tx| floating::act(d, Action::Minimize(id), tx),
            ),
        )
        .child(
            button("scope", icon, label).on_press(move |d: &mut Desktop, tx: &mut Tx| {
                floating::act(d, Action::Scope(id, scope), tx);
            }),
        )
}

fn actions(s: &S, k: &Kit, tab: &Tab, id: PaneId, ink: Color) -> El {
    let m = k.ext::<Metrics>();
    let split = tab.panes.len() > 1;
    let closable = !tab.pinned || split;
    let zoomed = tab.zoomed == Some(id);
    let mut actions = row_reverse()
        .gap(m.space_4())
        .flex_wrap()
        .shrink()
        .h(m.control_small())
        .clip_rounded(0.0);
    let button = |action: &'static str,
                  label: std::borrow::Cow<'static, str>,
                  icon,
                  message: fn(Win, PaneId) -> Msg| {
        let cmd = match action {
            "close" => ShortcutId::ClosePane,
            "float" => ShortcutId::FloatPane,
            "split-right" => ShortcutId::SplitRight,
            "split-down" => ShortcutId::SplitDown,
            _ => ShortcutId::ToggleZoomPane,
        };
        super::titlebar::help(
            s,
            cmd,
            &label,
            action_button(k, icon, label.as_ref(), Some(ink)),
        )
        .key(format!("header-{action}-{id}"))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            let win = Win::key(tx.window_key());
            dispatch(d, message(win, id), tx);
            if let Some(active) = d.model.active(win) {
                tx.focus(format!("pane-{active}"), false);
            }
        })
    };
    if closable {
        actions = actions.child(button("close", tr!("Close Pane"), Icon::X, |win, id| {
            Msg::Session(win, SessionCmd::Close(id))
        }));
    }
    let zoom = |win, id| Msg::Tab(win, TabCmd::Zoom(id));
    if zoomed {
        actions = actions.child(button("restore", tr!("Restore Pane"), Icon::Restore, zoom));
    } else if split {
        actions = actions.child(button(
            "maximize",
            tr!("Maximize Pane"),
            Icon::Maximize,
            zoom,
        ));
    }
    if tab.detached() && !tab.floating() {
        actions = actions.child(return_button(k, id, Some(ink)));
    }
    actions = if tab.floating() {
        float_actions(actions, k, tab, id, Some(ink))
    } else {
        actions.child(button(
            "float",
            tr!("Float Pane"),
            Icon::Overlap,
            |win, id| Msg::Tab(win, TabCmd::Float(Action::Float(id))),
        ))
    };
    actions = actions
        .child(button(
            "split-down",
            tr!("Split Down"),
            Icon::Rows,
            |win, id| Msg::Tab(win, TabCmd::Split(id, Direction::Down)),
        ))
        .child(button(
            "split-right",
            tr!("Split Right"),
            Icon::Columns,
            |win, id| Msg::Tab(win, TabCmd::Split(id, Direction::Right)),
        ));
    actions
}

pub(super) fn menu(model: &S, win: Win, stack: &mut super::OverlayStack<Desktop>) {
    use muxy_app_core::TabPlace;
    use muxy_core::shortcuts::ShortcutId as Id;
    use muxy_ui_next::Menu;
    let Some(ui) = model.windows.get(&win).filter(|ui| ui.pane_menu.is_open()) else {
        return;
    };
    let Some((id, row)) = ui.pane_context else {
        return;
    };
    let (entries, restart, floating) = if win == Win::Quick {
        let items = [
            (Id::Copy, tr!("Copy")),
            (Id::Paste, tr!("Paste")),
            (Id::SelectAll, tr!("Select All")),
            (Id::SelectCommandOutput, tr!("Select Command Output")),
        ]
        .into_iter()
        .map(|(action, title)| {
            let mut item = muxy_ui_next::MenuItem::new(action.name(), title);
            item.disabled = !model.pane_action(id, action);
            item.shortcut = model.pane_shortcut(action);
            muxy_ui_next::MenuEntry::Item(item)
        })
        .collect();
        (items, None, false)
    } else {
        let Some((tab, owner)) = model.command_tab(win).zip(model.state.pane_project(id)) else {
            return;
        };
        let (items, restart) = pane_items(model, owner, tab, id);
        (items, restart, tab.floating())
    };
    let menu = Menu {
        key: "pane-menu",
        name: &tr!("Terminal"),
        context: true,
        entries,
    };
    stack.menu(
        menu,
        rune::el(),
        &ui.pane_menu,
        move |d| &mut d.model.windows.entry(win).or_default().pane_menu,
        move |d, action, tx| {
            if d.model.active(win) == Some(id) {
                tx.focus(format!("pane-{id}"), false);
                if action == "proxy" {
                    let msg = match restart {
                        Some(on) => Msg::Session(win, SessionCmd::Restart(id, on)),
                        None => return crate::state::proxy::open(d, tx),
                    };
                    dispatch(d, msg, tx);
                } else if floating && action == Id::MoveTabToMainWindow.name() {
                    tx.dispatch_action(Id::DockFloatingTerminal.name());
                } else if action == Id::SelectCommandOutput.name() {
                    let cmd = SessionCmd::SelectOutput(id, row);
                    dispatch(d, Msg::Session(win, cmd), tx);
                } else if let Ok(p) = action.parse() {
                    dispatch(d, Msg::Tab(win, Moving::Pane(id).to(TabPlace::end(p))), tx);
                } else {
                    tx.dispatch_action(action);
                }
            }
        },
    );
}

fn pane_items(
    model: &S,
    owner: &muxy_app_core::Project,
    tab: &Tab,
    id: PaneId,
) -> (Vec<muxy_ui_next::MenuEntry>, Option<bool>) {
    use muxy_app_core::ProjectStatus;
    use muxy_core::shortcuts::ShortcutId as Id;
    use muxy_ui_next::{
        MenuEntry::{Item, Separator},
        MenuItem,
    };
    let split = tab.panes.len() > 1;
    let missing = owner.status() == ProjectStatus::Missing;
    let item = |action: Id, title: std::borrow::Cow<'_, str>, enabled: bool| {
        let mut item = MenuItem::new(action.name(), title);
        item.disabled = !enabled || !model.pane_action(id, action);
        if action != Id::SelectAll {
            item.shortcut = model.pane_shortcut(action);
        }
        Item(item)
    };
    let can_equalize = !missing && split;
    let zoom = if tab.zoomed == Some(id) {
        tr!("Restore Pane")
    } else {
        tr!("Maximize Pane")
    };
    let mut entries = vec![
        item(Id::Copy, tr!("Copy"), true),
        item(Id::Paste, tr!("Paste"), true),
        item(Id::SelectAll, tr!("Select All"), true),
        item(Id::SelectCommandOutput, tr!("Select Command Output"), true),
        Separator,
        item(Id::SplitRight, tr!("Split Right"), !missing),
        item(Id::SplitDown, tr!("Split Down"), !missing),
        item(Id::ToggleZoomPane, zoom, split || tab.zoomed.is_some()),
        item(Id::EqualizeSplits, tr!("Equalize Splits"), can_equalize),
        Separator,
    ];
    let float = tab.window.as_ref().and_then(|w| w.floating());
    if tab.detached() {
        entries.push(item(
            Id::MoveTabToMainWindow,
            if float.is_some() {
                tr!("Dock as Tab")
            } else {
                tr!("Move to Main Window")
            },
            true,
        ));
        entries.push(Separator);
    }
    entries.push(item(
        Id::MovePaneToNewTab,
        tr!("Move to New Tab"),
        !missing && (split || tab.detached()),
    ));
    entries.push(item(
        Id::MovePaneToNewWindow,
        tr!("Move to New Window"),
        !missing && (split || !tab.detached() || float.is_some()),
    ));
    entries.push(match float.map(|f| f.scope) {
        None => item(Id::FloatPane, tr!("Float Pane"), !missing),
        Some(FloatScope::Project) => item(
            Id::ShowFloatingTerminalInAllProjects,
            tr!("Show in All Projects"),
            true,
        ),
        Some(FloatScope::AllProjects) => item(
            Id::ShowFloatingTerminalInItsProject,
            tr!("Show Only in %@", &owner.name),
            true,
        ),
    });
    if !missing {
        entries.extend(super::tab_menu::destinations(model, owner));
    }
    let proxy = model.state.pane(id).is_some_and(|p| p.proxy);
    let setup = !proxy && model.proxy.is_none();
    let mut restart = MenuItem::new(
        "proxy",
        if setup {
            tr!("Set Up Proxy…")
        } else if proxy {
            tr!("Remove Proxy")
        } else {
            tr!("Apply Proxy")
        },
    );
    restart.disabled = !setup && !model.can_detach(id, Some(!proxy));
    entries.extend([
        Separator,
        Item(restart),
        item(Id::DetachTerminal, tr!("Detach Terminal"), true),
        item(
            Id::ClosePane,
            tr!("Close Pane"),
            !missing && (!tab.pinned || split),
        ),
    ]);
    (entries, (!setup).then_some(!proxy))
}
