use muxy_app_core::{TabGroup, TabId, TabSide};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::{
    Size, Tooltip,
    theme::{parse_hex, tinted_surface},
};
use rune::{Color, Cursor, Tx, el, memo};

use super::{
    Button, ButtonKind, Cx, Desktop, El, Icon, Kit, Metrics, Msg, PaneContent, ProjectStatus, S,
    Tab, TabCmd, Text, Win, activity, dispatch, row, tr,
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
    let count = f32::from(u16::try_from(tabs.len()).unwrap_or(u16::MAX).max(1));
    let width = cx.layout_size(&key).map_or(cx.window_width(), |r| r[0]);
    let available = (width - m.control() - m.space_8()).max(0.0);
    let cell = (available / count).clamp(m.tab_min(), m.tab_max());
    let selected = group
        .map(TabGroup::selected)
        .or_else(|| s.main_tab().map(|t| t.id));
    let mut list = row()
        .key(format!("{key}-scroll"))
        .role("tablist")
        .label(tr!("Tabs"))
        .h_full()
        .min_w(0.0)
        .shrink()
        .scroll_x()
        .scroll_x_wheel(true);
    for tab in tabs {
        let slot =
            row()
                .w(cell)
                .h_full()
                .child(cell_view(s, k, cx, tab, cell, Some(tab.id) == selected));
        list.push_child(super::tab_menu::attach(s, project, tab, slot, stack));
    }
    let anchor = group.and_then(|g| g.tabs().last()).copied();
    let mut help = Tooltip::new(tr!("New Tab"));
    if let Some(chord) = s.settings.keymap.chord(ShortcutId::NewTab) {
        help = help.shortcut(chord.as_str());
    }
    let plus = Button::icon_only(ButtonKind::Ghost, Icon::Plus, tr!("New Tab"))
        .build(k)
        .key(format!("{key}-new"))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            let cmd = anchor.map_or(TabCmd::New, |t| TabCmd::Beside(t, TabSide::Right));
            act(d, cmd, tx);
        });
    if available < m.tab_min() * count {
        list = list.grow(1.0).flex_basis(0.0);
    }
    root = root.child(list);
    root.child(help.build(plus).mx(m.space_4()))
}

pub(super) fn act(d: &mut Desktop, cmd: TabCmd, tx: &mut Tx) {
    dispatch(d, Msg::Tab(Win::Main, cmd), tx);
    if let Some(pane) = d.model.windows[&Win::Main].focused_pane() {
        tx.focus(format!("pane-{pane}"), false);
    }
}

fn cell_view(s: &S, k: &Kit, cx: &Cx<Desktop>, tab: &Tab, width: f32, selected: bool) -> El {
    let m = k.ext::<Metrics>();
    let id = tab.id;
    let shown = s.state.shown_pane(tab);
    let pane = tab.displayed_pane(shown);
    let title = tab.title(shown);
    let bell = tab.panes.iter().any(|p| s.bells.contains(&p.id));
    let agent = pane.and_then(|p| s.provider(p));
    let focused = selected
        && s.active(Win::Main)
            .is_some_and(|id| tab.layout.contains(id));
    let badge = s.badge(&tab.panes);
    let settings = pane.is_some_and(|p| p.content == PaneContent::Settings);
    let color = tab.color.as_ref().map(muxy_app_core::Color::as_str);
    let kcolors = [
        k.c.bg_base,
        k.c.text_base,
        k.c.text_muted,
        k.c.text_accent,
        k.c.danger.fg,
        k.c.warning.fg,
    ];
    let version = (
        title,
        color,
        width.to_bits(),
        m.multiplier().to_bits(),
        (agent, badge, bell),
        (selected, focused, tab.pinned, settings, tab.uses_proxy()),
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
        let icon = if let Some(agent) = agent.filter(|_| !tab.pinned) {
            activity::provider(agent)
        } else if bell {
            Icon::Bell
        } else if tab.pinned {
            Icon::Pin
        } else if settings {
            Icon::Settings
        } else if tab.uses_proxy() {
            Icon::Network
        } else {
            Icon::Terminal
        };
        let tint = if matches!(icon, Icon::Bell | Icon::Network) {
            k.c.text_accent
        } else {
            ink
        };
        let mut glyph = badge.glyph(icon.build(k, Size::Default, tint), k, cx);
        if compact && !tab.pinned {
            glyph = glyph.group_opacity(1.0, 0.0);
        }
        let mut cell = row()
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
            .on_press(move |d: &mut Desktop, tx: &mut Tx| act(d, TabCmd::Select(id), tx))
            .press_on_down()
            .on_middle_press(move |d: &mut Desktop, tx: &mut Tx| act(d, TabCmd::Close(id), tx));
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
            cell = cell.pl(m.space_12()).gap(m.space_6()).child(glyph).child(
                Text::Label
                    .truncated(k, title)
                    .color(ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .shrink(),
            );
        }
        if !tab.pinned {
            cell = cell.child(close(k, id, title, ink, selected, compact, width));
        }
        cell = cell.child(
            el().absolute(width - m.stroke(), 0.0)
                .w(m.stroke())
                .h_full()
                .fill(k.c.border_muted)
                .inert(),
        );
        if focused {
            cell = cell.child(
                el().absolute(0.0, m.control_large() - m.focus_width())
                    .w_full()
                    .h(m.focus_width())
                    .fill(k.c.bg_accent)
                    .inert(),
            );
        }
        cell
    })
}

fn close(
    k: &Kit,
    id: TabId,
    title: &str,
    ink: Color,
    selected: bool,
    compact: bool,
    width: f32,
) -> El {
    let m = k.ext::<Metrics>();
    let mut close = Button::icon_only(ButtonKind::Ghost, Icon::X, tr!("Close %@", title))
        .size(Size::Compact)
        .ink(ink)
        .build(k)
        .key(format!("close-tab-{id}"))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| act(d, TabCmd::Close(id), tx));
    if compact {
        close = close.absolute((width - m.control_compact()) * 0.5, m.space_4());
    } else {
        close = close.mr(m.space_4());
    }
    if !selected || compact {
        close = close.group_opacity(0.0, 1.0);
    }
    close
}
