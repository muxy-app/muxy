use super::Cow;
use super::{
    Button, Cx, Desktop, El, Icon, Kit, MenuTarget, Metrics, Msg, OverlayStack, S, ServerId,
    ServerStatus, Text, Tx, col, dispatch, menus, row, tr,
};
use crate::state::{
    messages::ServerCmd, remotes::Action as A, sidebar::Scope, tabs::TabCmd, window::Win,
};
use MenuTarget::Remote;
use ServerCmd::{Connect, Disconnect, Reconnect};
use muxy_ui_next::{
    ButtonKind::Secondary, Placement, Popover, State, checkbox, checkbox_state, theme::Colors,
};
use rune::{el, text};
type Command = fn(ServerId) -> ServerCmd;

fn caption(k: &Kit, label: impl Into<String>) -> El {
    text(label.into()).font(k.caption()).color(k.c.text_muted)
}
fn line(gap: f32) -> El {
    row().center_y().gap(gap)
}
fn run(action: A) -> impl Fn(&mut Desktop, &mut Tx) {
    move |d, tx| {
        close(d, tx);
        dispatch(d, Msg::Remote(action.clone()), tx);
    }
}

fn close(d: &mut Desktop, _: &mut Tx) {
    if d.model.sidebar.target == Some(MenuTarget::Servers) {
        d.model.sidebar.menu.close();
    }
}
pub(super) fn popup(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    stack: &mut OverlayStack<Desktop>,
    trigger: El,
) -> El {
    let open = s.sidebar.target == Some(MenuTarget::Servers) && s.sidebar.menu.is_open();
    let trigger =
        trigger.on_press(move |d: &mut Desktop| menus::open(d, MenuTarget::Servers, None));
    let name = tr!("Servers");
    let content = || {
        let m = k.ext::<Metrics>();
        let mut body =
            Popover::above_status(k, cx.window_height()).child(Popover::header(k, &name));
        if s.settings.servers.is_empty() {
            let empty = caption(k, tr!("No remote servers yet."));
            body.push_child(Popover::body(k).child(empty));
        } else {
            body.push_child(s.server_rows(k, true));
        }
        body.push_child(Popover::divider(k));
        for (key, icon, label) in [
            ("remote-add-server", Icon::Plus, tr!("Add Server…")),
            ("pair", Icon::Network, tr!("Pair with Link…")),
            ("copy-pair", Icon::Overlap, tr!("Copy My Pair Link")),
            ("manage-servers", Icon::Settings, tr!("Manage Servers…")),
        ] {
            let action = popup_row(k)
                .key(key)
                .role("button")
                .label(&*label)
                .child(icon.glyph(k.ty.body.size, k.c.text_muted))
                .child(text(&*label).font(k.ty.body).color(k.c.text_base));
            body.push_child(action.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                let msg = match icon {
                    Icon::Plus => Msg::Remote(A::Edit(None)),
                    Icon::Settings => Msg::Remote(A::Manage),
                    _ => Msg::Route(label.to_string()),
                };
                close(d, tx);
                dispatch(d, msg, tx);
            }));
        }
        Popover {
            name: &name,
            body,
            width: Some(m.servers_width()),
            placement: Placement::TopStart,
            boundary: None,
        }
    };
    stack.popover("remote-servers-section", trigger, open.then(content), close)
}
fn popup_row(k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    line(m.space_6())
        .h(m.control_medium())
        .px(m.space_6())
        .radius(k.radius.sm)
        .hover_fill(k.c.hover)
        .tab_always(true)
        .press_on_return()
}
fn context(el: El, target: MenuTarget) -> El {
    el.on_secondary_press(move |d: &mut Desktop, p, _| menus::open(d, target, Some(p)))
}
fn more(target: MenuTarget) -> impl Fn(&mut Desktop, &mut Tx) {
    move |d, tx| menus::open(d, target, tx.press_point().map(|p| p.window()))
}
fn panel(k: &Kit) -> El {
    col()
        .fill(k.ext::<Colors>().surface)
        .border(k.ext::<Metrics>().stroke(), k.c.border_base)
        .radius(k.radius.lg)
}
impl S {
    fn offline(&self, ids: &[ServerId]) -> bool {
        ids.iter()
            .any(|&id| self.server_status(id) == ServerStatus::Disconnected)
    }
    pub(super) fn connect_choice(&self, ids: &[ServerId]) -> (Cow<'static, str>, Command) {
        if self.offline(ids) {
            (tr!("Connect"), Connect)
        } else {
            (tr!("Reconnect"), Reconnect)
        }
    }
    fn selection_bar(&self, k: &Kit, count: usize) -> El {
        let m = k.ext::<Metrics>();
        let ids = &self.sidebar.selection;
        let all = tr!("Select all");
        let tick = |d: &mut Desktop| d.model.tick(None, false);
        let checked = (ids.is_empty() || ids.len() == count).then_some(!ids.is_empty());
        let tick_box = checkbox_state(k, &*all, checked, State::Rest)
            .key("servers-select-all")
            .on_press(tick);
        let bar = line(m.space_6())
            .flex_wrap()
            .min_h(m.control_medium())
            .child(tick_box);
        let card = panel(k).px(m.space_12()).py(m.space_6());
        let Some(&first) = ids.first() else {
            let label = text(all).font(k.ty.body).color(k.c.text_muted);
            return card.child(bar.child(label.on_press(tick)));
        };
        let button = |label| Button::new(Secondary, label);
        let act = |label, cmd, enabled| {
            let state = if enabled {
                State::Rest
            } else {
                State::Disabled
            };
            button(label)
                .state(state)
                .build(k)
                .on_press(run(A::Batch(ids.clone(), cmd)))
        };
        let active = ids.iter().any(|&id| self.can_disconnect(id));
        let group = button(tr!("Move to Group…")).build(k);
        let remove = button(tr!("Remove…")).build(k);
        let bar = bar.children([
            text(tr!("%lld selected", ids.len()))
                .font(k.ty.body)
                .grow(1.),
            act(tr!("Connect"), Connect, self.offline(ids)),
            act(tr!("Disconnect"), Disconnect, active),
            group.on_press(more(Remote(first, Scope::Move))),
            remove.on_press(run(A::Forget(ids.clone()))),
        ]);
        let fill = k.ext::<Colors>().accent_soft;
        card.fill(fill).border(m.stroke(), fill).child(bar)
    }
    pub(crate) fn server_rows(&self, k: &Kit, popup: bool) -> El {
        let m = k.ext::<Metrics>();
        let entries = self.listed(popup);
        let mut list = col().gap(if popup { m.space_1() } else { m.space_12() });
        if !popup {
            list.push_child(self.selection_bar(k, entries.len()));
        }
        for group in entries.chunk_by(|a, b| a.group == b.group) {
            let first = group[0];
            let title = first
                .group
                .as_deref()
                .map_or_else(|| tr!("Ungrouped"), Into::into);
            let target = Remote(first.id, Scope::Group);
            let mut rows = col();
            for (i, e) in group.iter().enumerate() {
                if i > 0 && !popup {
                    rows.push_child(el().h(m.stroke()).fill(k.c.border_base));
                }
                rows.push_child(self.server_row(k, e, popup));
            }
            if popup {
                if entries[0].group.is_some() {
                    list.push_child(context(Popover::header(k, &title).pt(m.space_6()), target));
                }
                list.push_child(rows.gap(m.space_1()));
            } else {
                let all: Vec<_> = self.members(first.group.as_deref()).map(|e| e.id).collect();
                let (label, cmd) = self.connect_choice(&all);
                let connect = Button::new(Secondary, label)
                    .build(k)
                    .on_press(run(A::Batch(all, cmd)));
                let actions = super::icon(k, Icon::Ellipsis, tr!("Group Actions for %@", &title));
                let title = Text::Body
                    .truncated(k, title)
                    .font(Metrics::semibold(k.ty.body))
                    .shrink();
                let count = caption(k, group.len().to_string()).grow(1.);
                let head = line(m.space_8()).children([
                    title,
                    count,
                    connect,
                    actions.on_press(more(target)),
                ]);
                let section = col().gap(m.space_8());
                list.push_child(section.children([context(head, target), panel(k).child(rows)]));
            }
        }
        list
    }
    fn server_row(&self, k: &Kit, e: &muxy_app_core::settings::ServerEntry, popup: bool) -> El {
        let (id, name) = (e.id, e.name.as_str());
        let m = k.ext::<Metrics>();
        let status = self.server_status(id);
        let ink = match status {
            ServerStatus::Connected => k.c.bg_accent,
            ServerStatus::Disconnected if self.server_error(id).is_some() => k.c.danger.icon,
            ServerStatus::Disconnected => k.c.text_muted,
            _ => k.c.warning.icon,
        };
        let dot = el()
            .size(m.space_6(), m.space_6())
            .radius(m.radius_full())
            .fill(ink);
        let title = Text::Body.truncated(k, name).shrink();
        let badge = caption(k, self.remote_label(id));
        let icon = |i, label| super::icon(k, i, label);
        let edit = icon(Icon::Pencil, tr!("Edit %@", name)).on_press(run(A::Edit(Some(id))));
        let (key, scope) = if popup {
            ("remote", Scope::Single)
        } else {
            ("servers-row", Scope::Selected)
        };
        let target = Remote(id, scope);
        let edit = edit.key(format!("{key}-edit-{id}"));
        let header = if popup {
            let pencil = edit
                .group_opacity(0., 1.)
                .pin(None, Some(0.), Some(0.), None);
            popup_row(k)
                .on_press(more(target))
                .role("treeitem")
                .children([dot, title.grow(1.), badge.group_opacity(1., 0.), pencil])
        } else {
            let selected = self.sidebar.selection.contains(&id);
            let check = checkbox(k, tr!("Select %@", name), selected, State::Rest)
                .key(format!("tick-{id}"))
                .on_press(move |d: &mut Desktop| d.model.tick(Some(id), false))
                .on_press_with(rune::Mods::SHIFT, move |d: &mut Desktop| {
                    d.model.tick(Some(id), true);
                });
            let (fill, color) = if status == ServerStatus::Connected {
                (k.ext::<Colors>().accent_soft, k.c.text_accent)
            } else {
                (k.c.hover, k.c.text_muted)
            };
            let badge = badge.color(color).px(m.space_6()).py(m.space_2());
            let badge = badge.fill(fill).radius(k.radius.sm);
            let title = title.font(Metrics::semibold(k.ty.body));
            let tab = icon(Icon::Terminal, tr!("New Tab on %@", name));
            let tab = tab.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                dispatch(d, Msg::Tab(Win::Main, TabCmd::Home(id, None)), tx);
            });
            let actions =
                icon(Icon::Ellipsis, tr!("More Actions for %@", name)).on_press(more(target));
            let tools = line(m.space_2())
                .group_opacity(0., 1.)
                .children([tab, edit, actions]);
            line(m.space_10()).h(m.control_small()).children([
                check,
                dot,
                title,
                badge,
                el().grow(1.),
                tools,
            ])
        };
        let line = header
            .key(format!("{key}-{id}"))
            .hover_group()
            .label(name)
            .description(self.remote_label(id));
        let mut item = col().child(line);
        let indent = m.icon_lg() + m.space_10() + m.space_6() + m.space_10();
        if !popup {
            let dest = Text::Caption
                .truncated(k, e.destination())
                .color(k.c.text_muted);
            item = item.role("group").px(m.space_12()).py(m.space_10());
            item = item.gap(m.space_2()).child(dest.ml(indent));
        }
        for (msg, color) in [
            (self.server_error(id).map(String::from), k.c.danger.icon),
            (self.update_note(id), k.c.warning.icon),
        ] {
            if let Some(msg) = msg {
                let pad = if popup { m.space_18() } else { indent };
                item.push_child(caption(k, msg).wrap_anywhere().color(color).ml(pad));
            }
        }
        context(item, target)
    }
}
