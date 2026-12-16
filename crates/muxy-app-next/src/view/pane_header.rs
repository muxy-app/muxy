use super::move_drag;
use crate::state::moves::Moving;
use muxy_app_core::{Direction, Pane};
use muxy_ui_next::{Size, theme::terminal::UNFOCUSED_OPACITY};
use rune::{Color, Tx, memo, row_reverse};

use super::{
    Button, ButtonKind, Cx, Desktop, El, Icon, Kit, Metrics, Msg, PaneContent, PaneId, S, Tab,
    TabCmd, Text, Win, col, dispatch, motion, row, terminal, tr,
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
    let name = if pane.title.is_empty() || pane.title == kind {
        kind
    } else {
        tr!("%@: %@", kind.as_ref(), &pane.title)
    };
    let mut frame = col()
        .key(format!("frame-{id}"))
        .role("group")
        .label(name)
        .w_full()
        .h_full()
        .hover_group_pointer();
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
        [k.c.bg_base, k.c.text_base],
        terminal::PanePaint::header_colors,
    );
    let mut body = col().w_full().h_full().instant_changes();
    if terminal && d.model.settings.appearance.pane_headers {
        body = body.child(header(&d.model, k, cx, tab, pane, colors, focused));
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
    let bg = bg.alpha(s.terminal.options.background_opacity.unwrap_or(bg.a));
    let ink = if focused {
        ink
    } else {
        ink.alpha(UNFOCUSED_OPACITY)
    };
    let agent = s
        .provider(pane)
        .map(|p| (p, s.badge(std::slice::from_ref(pane))));
    let top = tab.detached()
        && headers_on_top(s, tab)
        && tab
            .layout
            .rects()
            .iter()
            .any(|(p, r)| *p == id && r[1] == 0.0);
    let (mut left, mut right) = (m.space_12(), m.space_8());
    if top
        && !tab.floating()
        && let Some((_, [x, _, w, _])) = tab.layout.rects().into_iter().find(|(p, _)| *p == id)
    {
        let inset = cx.chrome_insets();
        if x == 0.0 {
            left += inset.leading;
        }
        if x + w >= 1.0 - f32::EPSILON {
            right += inset.trailing;
        }
    }
    let version = (
        agent,
        &title,
        &folder,
        focused,
        bell,
        pane.proxy,
        split,
        closable,
        (zoomed, top, tab.detached()),
        [bg, ink, k.c.text_accent, k.c.text_muted],
        [m.multiplier(), left, right].map(f32::to_bits),
        muxy_core::l10n::language()
            .as_ref()
            .map(std::sync::Arc::as_ptr),
    );
    memo(format!("header-{id}"), version, || {
        let (icon, tint) = if bell {
            (Icon::Bell, k.c.text_accent)
        } else if pane.proxy {
            (Icon::Network, k.c.text_accent)
        } else {
            (Icon::TerminalWindow, ink)
        };
        let mut handle = row()
            .key(format!("header-handle-{id}"))
            .items_center()
            .shrink()
            .min_w(0.0)
            .h_full()
            .clip_rounded(0.0)
            .gap(m.space_6())
            .child(agent.map_or_else(
                || icon.build(k, Size::Compact, tint),
                |(provider, badge)| {
                    let icon = super::activity::provider(provider).build(k, Size::Compact, ink);
                    super::activity::decorate(icon, badge, k, cx)
                },
            ))
            .child(Text::Body.truncated(k, &title).color(ink).shrink())
            .on_drag(move |d: &mut Desktop, p, tx| {
                move_drag::track(d, Moving::Pane(id), p, tx);
            })
            .focusable(false);
        if let Some(folder) = &folder {
            handle = handle.child(
                Text::Label
                    .truncated(k, folder)
                    .color(ink.alpha(ink.a * k.c.text_muted.a))
                    .shrink_by(1000.0),
            );
        }
        let mut actions = actions(k, tab, id, ink);
        if !focused {
            actions = actions.group_opacity(0.0, 1.0);
        }
        row()
            .w_full()
            .h(m.control_large())
            .fill(bg)
            .pl(left)
            .pr(right)
            .items_center()
            .clip_rounded(0.0)
            .child(handle)
            .child({
                let space = row().key(format!("header-space-{id}")).grow(1.0).h_full();
                if top {
                    space.window_drag().preserve_focus_on_press(true)
                } else {
                    space
                        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                            focus(d, id, tx);
                        })
                        .press_on_down()
                        .focusable(false)
                }
            })
            .child(actions)
            .on_secondary_press(move |d: &mut Desktop, p, tx| {
                if focus(d, id, tx) {
                    d.model.terminal_menu(id, p, None);
                }
            })
    })
}

fn return_button(k: &Kit, id: PaneId, ink: Color) -> El {
    Button::icon_only(
        ButtonKind::Ghost,
        Icon::AppWindow,
        tr!("Move to Main Window"),
    )
    .ink(ink)
    .size(Size::Compact)
    .build(k)
    .key(format!("header-return-{id}"))
    .on_press(|_: &mut Desktop, tx: &mut Tx| {
        tx.dispatch_action(muxy_core::shortcuts::ShortcutId::MoveTabToMainWindow.name());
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
        .key("tab-window-titlebar")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .items_center()
        .gap(m.space_6())
        .window_drag()
        .preserve_focus_on_press(true)
        .child(Text::Body.truncated(k, tab.title(Some(pane))).shrink());
    if let Some(p) = d.model.state.pane_project(pane) {
        title = title.child(
            Text::Label
                .truncated(k, &p.name)
                .color(k.c.text_muted)
                .shrink(),
        );
    }
    let bar = row()
        .w_full()
        .h(m.control_large())
        .fill(k.c.bg_base)
        .pl(inset.leading + m.space_12())
        .pr(inset.trailing + m.space_8())
        .items_center()
        .child(title)
        .child(return_button(k, pane, k.c.text_muted));
    col()
        .w_full()
        .h_full()
        .child(bar)
        .child(super::Divider::horizontal().build(k))
        .child(body.min_h(0.0).flex_basis(0.0).grow(1.0))
}

fn actions(k: &Kit, tab: &Tab, id: PaneId, ink: Color) -> El {
    let m = k.ext::<Metrics>();
    let split = tab.panes.len() > 1;
    let closable = !tab.pinned || split;
    let zoomed = tab.zoomed == Some(id);
    let mut actions = row_reverse()
        .gap(m.space_2())
        .flex_wrap()
        .shrink()
        .h(m.control_compact())
        .clip_rounded(0.0);
    let button = |action: &'static str, label, icon, message: fn(Win, PaneId) -> Msg| {
        Button::icon_only(ButtonKind::Ghost, icon, label)
            .ink(ink)
            .size(Size::Compact)
            .build(k)
            .key(format!("header-{action}-{id}"))
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                let win = Win::key(tx.window_key());
                dispatch(d, message(win, id), tx);
                if let Some(active) = d.model.active(win) {
                    tx.focus(format!("pane-{active}"), false);
                }
            })
    };
    if tab.detached() {
        actions = actions.child(return_button(k, id, ink));
    }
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
    use muxy_app_core::{ProjectStatus, TabPlace};
    use muxy_core::shortcuts::ShortcutId as Id;
    use muxy_ui_next::{Menu, MenuEntry::Item, MenuItem};
    let Some(ui) = model.windows.get(&win).filter(|ui| ui.pane_menu.is_open()) else {
        return;
    };
    let Some((id, row)) = ui.pane_context else {
        return;
    };
    let Some(tab) = model.command_tab(win) else {
        return;
    };
    let Some(owner) = model.state.pane_project(id) else {
        return;
    };
    let split = tab.panes.len() > 1;
    let closable = !tab.pinned || split || tab.detached();
    let mut entries: Vec<_> = [
        Id::Copy,
        Id::Paste,
        Id::SelectAll,
        Id::SelectCommandOutput,
        Id::SplitRight,
        Id::SplitDown,
    ]
    .into_iter()
    .chain(split.then_some(Id::ToggleZoomPane))
    .chain(split.then_some(Id::EqualizeSplits))
    .chain(split.then_some(Id::MovePaneToNewTab))
    .chain((!tab.detached() || split).then_some(Id::MovePaneToNewWindow))
    .chain(tab.detached().then_some(Id::MoveTabToMainWindow))
    .chain(closable.then_some(Id::ClosePane))
    .filter_map(|id| crate::commands::all().find(|c| c.id() == id.name()))
    .map(|c| {
        let title = match c.shortcut {
            Some(Id::MoveTabToMainWindow) => tr!("Move to Main Window"),
            Some(Id::MovePaneToNewWindow) => tr!("Move to New Window"),
            Some(Id::MovePaneToNewTab) => tr!("Move to New Tab"),
            _ => c.title(),
        };
        Item(MenuItem::new(c.id(), title))
    })
    .collect();
    let mut projects = MenuItem::new("projects", tr!("Move to Project"));
    projects.submenu = model
        .state
        .projects()
        .iter()
        .filter(|p| {
            p.id != owner.id
                && p.server_id == owner.server_id
                && p.status() == ProjectStatus::Available
        })
        .map(|p| Item(MenuItem::new(p.id.to_string(), &p.name)))
        .collect();
    if !projects.submenu.is_empty() {
        entries.push(Item(projects));
    }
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
                if action == Id::SelectCommandOutput.name() {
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
