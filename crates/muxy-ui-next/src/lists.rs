use std::borrow::Cow;

use rune::{Cursor, El, GrowthSpec, Key, Tx, col};
use rune_kit::{
    Kit, ScrollBar,
    shell::{Reorder, SidebarRow},
};

use crate::{
    Icon, Size,
    motion::QUICK,
    theme::{Colors, Metrics},
};

pub fn drag_handle(k: &Kit) -> El {
    Icon::ArrowUpDown
        .build(k, Size::Default, k.c.icon_muted)
        .cursor(Cursor::Grab)
}

fn row_actions(actions: El) -> El {
    actions
        .no_focus_follows()
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
}

pub struct ListRow<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub selected: bool,
    pub actions: Option<El>,
}

impl ListRow<'_> {
    pub fn build(self, k: &Kit) -> El {
        self.build_with(k, None, std::convert::identity)
    }

    pub fn with_detail(self, k: &Kit, detail: &str) -> El {
        self.build_with(k, Some(detail), std::convert::identity)
    }

    pub fn build_with(
        self,
        k: &Kit,
        detail: Option<&str>,
        configure: impl FnOnce(SidebarRow) -> SidebarRow,
    ) -> El {
        let m = k.ext::<Metrics>();
        let mut row = SidebarRow::new(self.label)
            .height(if detail.is_some() {
                m.list_detail()
            } else {
                m.control_medium()
            })
            .title_style(k.ty.body)
            .selected(self.selected);
        if let Some(detail) = detail {
            row = row.subtitle(detail);
        }
        if let Some(actions) = self.actions {
            row = row.trailing(row_actions(actions));
        }
        let row = configure(row).build(k);
        let row = if self.selected {
            row.fill(k.ext::<Colors>().surface)
        } else {
            row
        };
        row.key(self.id)
            .pl(m.space_8())
            .pr(m.space_4())
            .gap(m.space_6())
            .tab_always(true)
            .press_on_return()
            .focus_highlight(k.c.hover)
            .hover_motion(QUICK, QUICK)
            .help_when_descendant_truncated("label", self.label, None)
    }
}

fn group(name: &str) -> El {
    col()
        .role("list")
        .label(name)
        .focus_group()
        .focus_follows()
        .w_full()
}

pub fn list(k: &Kit, name: &str, rows: impl IntoIterator<Item = El>) -> El {
    let m = k.ext::<Metrics>();
    group(name)
        .gap(m.space_2())
        .pb(m.space_4())
        .animated_changes()
        .motion(k.motion.control)
        .children(rows)
}

impl std::fmt::Debug for ListRow<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListRow")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

pub fn tree_row(k: &Kit, label: &str, actions: impl IntoIterator<Item = El>) -> rune_kit::TreeItem {
    let m = k.ext::<Metrics>();
    let mut actions = actions.into_iter().peekable();
    let mut item = rune_kit::TreeItem::new(label);
    if actions.peek().is_none() {
        return item;
    }
    let edge = Some(0.0);
    let mut bar = rune::row()
        .pin(edge, edge, edge, edge)
        .pr(m.space_4())
        .center_y()
        .justify_end()
        .hover_group();
    for action in actions {
        item = item.trailing(rune::el().w(m.control_compact()).a11y_hidden());
        bar.push_child(row_actions(action));
    }
    item.trailing(bar)
}

pub fn tree<S: 'static, T: 'static>(k: &Kit, s: &S, name: &str, tree: rune_kit::Tree<S, T>) -> El {
    let m = k.ext::<Metrics>();
    let mut style = rune_kit::TreeStyle::from_kit(k)
        .chevron(Icon::ChevronDown.svg())
        .gap(m.space_6())
        .radius(k.radius.md)
        .label(k.ty.body_medium, k.c.text_base, k.c.text_base);
    style.row_height = m.tree_row();
    style.indent = m.space_10();
    style.padding = m.space_4();
    style.guides = false;
    style.selected = k.ext::<Colors>().surface;
    tree.name(name)
        .style(style)
        .build(s, k)
        .pt(m.space_10())
        .px(m.space_6())
        .pb(m.space_6())
        .grow(1.0)
        .min_h(0.0)
        .tab_always(true)
        .focus_ring(m.focus_width(), -m.focus_width(), k.c.border_focus)
}

pub fn virtual_list<S: 'static>(
    k: &Kit,
    key: &str,
    name: &str,
    count: usize,
    selected: Option<&str>,
    id: impl Fn(&S, usize) -> Cow<'_, str> + 'static,
    build: impl Fn(&S, usize) -> El + 'static,
) -> El {
    let rows = group(name)
        .key("rows")
        .growth(GrowthSpec::default())
        .virtual_rows(count, k.ext::<Metrics>().control_medium(), id, build)
        .virtual_overscan(0.0, 0.0)
        .virtual_selected_row(selected)
        .reveal_selected(true);
    crate::containers::viewport(key, name, rows).scroll_bar_styled(crate::scrollbar(k))
}

pub fn reorderable_list<'a, S: 'static>(
    k: &Kit,
    name: &str,
    rows: impl ExactSizeIterator<Item = ListRow<'a>>,
    state: &Reorder,
    access: impl Fn(&mut S) -> &mut Reorder + Copy + 'static,
    select: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    reorder: impl Fn(&mut S, &str, usize, &mut Tx) + Clone + 'static,
) -> El {
    let count = rows.len();
    let rows = rows.enumerate().map(|(i, item)| {
        let id = item.id.to_owned();
        let select = select.clone();
        let reorder = reorder.clone();
        let commit = move |s: &mut S, to, tx: &mut Tx| {
            reorder(s, &id, to, tx);
            tx.animated();
            tx.scroll_into_view(&id);
        };
        let drop = commit.clone();
        let key = item.id.to_owned();
        item.build_with(k, None, |row| {
            row.avatar(drag_handle(k))
                .on_select(move |s, tx| select(s, &key, tx))
                .reorder_tx(state, i, count, access, move |s, _, to, tx| drop(s, to, tx))
        })
        .description(crate::tr!("Move with Alt+Up or Alt+Down"))
        .on_key(move |s, ev, tx| {
            if !ev.mods.alt || ev.mods.cmd || ev.mods.ctrl || ev.mods.shift || ev.mods.logo {
                return false;
            }
            let to = match ev.key {
                Key::Up => i.saturating_sub(1),
                Key::Down => (i + 1).min(count - 1),
                _ => return false,
            };
            if to != i && access(s).dragging().is_none() {
                commit(s, to, tx);
            }
            true
        })
    });
    list(k, name, rows)
}

#[cfg(test)]
mod tests;
