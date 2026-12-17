use super::{
    Button, Cx, Desktop, El, Icon, Kit, MenuTarget, Metrics, Msg, OverlayStack, S, ServerId,
    ServerStatus, Text, Tx, col, dispatch, menus, row, tr,
};
use crate::state::{remotes::Action as A, tabs::TabCmd, window::Win};
use muxy_ui_next::{
    ButtonKind::{Ghost, Secondary},
    Placement, Popover, State, checkbox,
};
use rune::{el, text};
fn close(d: &mut Desktop, _: &mut Tx) {
    d.model.sidebar.menu.close();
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
            body.push_child(
                Popover::body(k).child(
                    text(tr!("No remote servers yet."))
                        .font(k.caption())
                        .color(k.c.text_muted),
                ),
            );
        } else {
            body.push_child(s.server_rows(k, true));
        }
        body.push_child(Popover::divider(k));
        for (key, icon, label) in [
            ("remote-add-server", Icon::Plus, tr!("Add Server…")),
            ("pair", Icon::Globe, tr!("Pair with Link…")),
            ("copy-pair", Icon::Overlap, tr!("Copy My Pair Link")),
            ("manage-servers", Icon::Settings, tr!("Manage Servers…")),
        ] {
            let action = Button::new(Ghost, label.clone())
                .icon(icon)
                .build(k)
                .key(key);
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
fn context(el: El, id: ServerId, group: bool) -> El {
    el.on_secondary_press(move |d: &mut Desktop, p, _| {
        menus::open(d, MenuTarget::Remote(id, group), Some(p));
    })
}
fn more(id: ServerId, group: bool) -> impl Fn(&mut Desktop, &mut Tx) {
    move |d, tx| {
        menus::open(
            d,
            MenuTarget::Remote(id, group),
            tx.press_point().map(|p| p.window()),
        );
    }
}
impl S {
    pub(crate) fn server_rows(&self, k: &Kit, popup: bool) -> El {
        let m = k.ext::<Metrics>();
        let ids = self.remote_ids(popup);
        let mut list = col().gap(if popup { m.space_1() } else { m.space_12() });
        let selected = &self.sidebar.selection;
        if !popup {
            let all = tr!("Select all");
            let check = checkbox(k, &*all, ids.len() == selected.len(), State::Rest)
                .key("servers-select-all")
                .on_press(|d: &mut Desktop| d.model.tick(None, false));
            let label = if selected.is_empty() {
                all
            } else {
                tr!("%lld selected", selected.len())
            };
            let mut bar = row()
                .gap(m.space_6())
                .center_y()
                .child(check)
                .child(text(label).grow(1.).font(k.ty.body).color(k.c.text_muted));
            if let Some(&first) = selected.first() {
                let button = |label| Button::new(Secondary, label).build(k);
                let act = |label, batch: Option<bool>| {
                    button(label).on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        let ids = d.model.sidebar.selection.clone();
                        let a = match batch {
                            Some(on) => A::Batch(ids, on),
                            None => A::Forget(ids),
                        };
                        dispatch(d, Msg::Remote(a), tx);
                    })
                };
                bar = bar
                    .child(act(tr!("Connect"), Some(true)))
                    .child(act(tr!("Disconnect"), Some(false)))
                    .child(button(tr!("Move to Group…")).on_press(more(first, false)))
                    .child(act(tr!("Remove…"), None));
            }
            list.push_child(muxy_ui_next::card(k, &tr!("Servers"), bar));
        }
        let mut previous_group = None;
        for entry in ids.iter().filter_map(|&id| self.settings.server(id)) {
            let id = entry.id;
            let group = entry.group.as_deref();
            if previous_group != group {
                let label = group.map_or_else(|| tr!("Ungrouped"), Into::into);
                let heading = Popover::header(k, &label)
                    .pt(m.space_6())
                    .on_press(more(id, true));
                list.push_child(context(heading, id, true));
                previous_group = group;
            }
            let item = self.server_row(k, id, &entry.name, entry.destination(), popup);
            list.push_child(if popup {
                item
            } else {
                muxy_ui_next::card(k, &entry.name, item)
            });
        }
        list
    }
    fn server_row(&self, k: &Kit, id: ServerId, name: &str, dest: &str, popup: bool) -> El {
        let m = k.ext::<Metrics>();
        let ink = match self.server_status(id) {
            ServerStatus::Connected => k.c.bg_accent,
            ServerStatus::Disconnected if self.server_error(id).is_some() => k.c.danger.icon,
            ServerStatus::Disconnected => k.c.text_muted,
            _ => k.c.warning.icon,
        };
        let mut line = row()
            .center_y()
            .gap(m.space_8())
            .hover_group()
            .key(format!("remote-{id}"));
        if !popup {
            line.push_child(
                checkbox(
                    k,
                    tr!("Select %@", name),
                    self.sidebar.selection.contains(&id),
                    State::Rest,
                )
                .key(format!("tick-{id}"))
                .on_press(move |d: &mut Desktop| d.model.tick(Some(id), false))
                .on_press_with(rune::Mods::SHIFT, move |d: &mut Desktop| {
                    d.model.tick(Some(id), true);
                }),
            );
        }
        line.push_child(
            el().size(m.space_6(), m.space_6())
                .radius(m.radius_full())
                .fill(ink),
        );
        let title = Text::Body
            .truncated(k, name)
            .font(Metrics::semibold(k.ty.body))
            .shrink();
        let badge = text(self.remote_label(id)).font(k.caption()).color(ink);
        let mut info = col()
            .min_w(0.)
            .grow(1.)
            .flex_basis(0.)
            .gap(m.space_2())
            .child(row().center_y().gap(m.space_8()).child(title).child(badge));
        if !popup {
            info.push_child(Text::Caption.truncated(k, dest).color(k.c.text_muted));
        }
        for (message, color) in [
            (self.server_error(id).map(String::from), k.c.danger.icon),
            (self.update_note(id), k.c.warning.icon),
        ] {
            if let Some(msg) = message {
                info.push_child(text(msg).wrap_anywhere().font(k.caption()).color(color));
            }
        }
        let btn = |icon, label| Button::icon_only(Ghost, icon, label).build(k);
        let edit = btn(Icon::Pencil, tr!("Edit %@", name))
            .key(format!("edit-{id}"))
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                close(d, tx);
                dispatch(d, Msg::Remote(A::Edit(Some(id))), tx);
            });
        if popup {
            line = line
                .px(m.space_6())
                .hover_fill(k.c.hover)
                .child(info.on_press(more(id, false)))
                .child(edit);
        } else {
            let tab = btn(Icon::Terminal, tr!("New Tab on %@", name)).on_press(
                move |d: &mut Desktop, tx: &mut Tx| {
                    dispatch(d, Msg::Tab(Win::Main, TabCmd::Home(id, None)), tx);
                },
            );
            let actions =
                btn(Icon::Ellipsis, tr!("More Actions for %@", name)).on_press(more(id, false));
            line = line.child(info).child(
                row()
                    .group_opacity(0., 1.)
                    .child(tab)
                    .child(edit)
                    .child(actions),
            );
        }
        context(line, id, false)
    }
}
