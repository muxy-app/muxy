use super::{
    Button, Cx, Desktop, El, Icon, Kit, Metrics, OverlayStack, S, ServerId, ServerStatus, Text,
    Win, col, dialogs, dispatch, help_look, motion, pane_header, pending_terminal, row, terminal,
    tr,
};
use crate::{commands::keymap, state::quick::action};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::Tx;
pub(crate) fn view(d: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let win = Win::Quick;
    let s = &d.model;
    let m = Metrics::new(s.settings.appearance.interface_size.multiplier());
    let dark = cx.system_dark();
    let scheme = s.scheme(s.theme(win, dark), dark);
    let k = &scheme.kit(m);
    let root = motion::root(col(), cx, false)
        .key("quick")
        .w_full()
        .h_full()
        .clip_rounded(m.space_20());
    let root = root.fill(k.c.surface_base.alpha(s.quick_alpha()));
    let (Some(id), Some(ui)) = (s.active(win), s.windows.get(&win)) else {
        return root;
    };
    cx.help_look(help_look(k));
    let mut stack = OverlayStack::new(k, cx);
    pane_header::menu(s, win, &mut stack);
    dialogs(s, ui, win, k, &mut stack);
    let host = col()
        .key(format!("pane-{id}"))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center()
        .clip_rounded(0.);
    let host = keymap::terminal(host, id, win, &s.terminal.keybindings);
    let mut host = terminal::pane(d, win, id, host, cx.env(), k);
    if !d.paint.contains_key(&(win, id)) {
        host = pending_terminal(host, s, k, id, &tr!("Quick Terminal"));
    }
    let commands = crate::commands::all().filter(|c| {
        matches!(
            c.shortcut,
            Some(
                Id::CloseTab
                    | Id::ClosePane
                    | Id::Find
                    | Id::InsertPath
                    | Id::FindNext
                    | Id::FindPrevious
                    | Id::PreviousPrompt
                    | Id::NextPrompt
                    | Id::SelectCommandOutput
                    | Id::IncreaseFontSize
                    | Id::DecreaseFontSize
                    | Id::OpenSettings
                    | Id::Quit
                    | Id::EndAllSessionsAndQuit
                    | Id::Copy
                    | Id::Paste
                    | Id::SelectAll
            )
        )
    });
    let root = keymap::bind_commands(root, win, commands)
        .key_context("QuickTerminal")
        .on_mount(move |d: &mut Desktop, tx: &mut Tx| {
            tx.set_keymap(keymap::active(&d.model));
            tx.focus(format!("pane-{id}"), false);
        })
        .child(header(s, k))
        .child(host);
    stack
        .mount(root)
        .on_paste_content(crate::state::input::paste)
}
fn header(s: &S, k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    let q = &s.settings.quick_terminal;
    let status = match s.server_status(ServerId::local()) {
        ServerStatus::Connected => tr!("Ready"),
        ServerStatus::Connecting => tr!("Connecting…"),
        _ => tr!("Disconnected"),
    };
    let shortcut = q.shortcut.key_combo().map_or_else(
        || tr!("Unassigned").to_string(),
        muxy_core::quick_terminal::keys::KeyCombo::display,
    );
    let muted = k.c.text_base.alpha(muxy_ui_next::theme::BRIDGE_MUTED);
    let control = k.c.text_base.alpha(muxy_ui_next::theme::BRIDGE_CONTROL);
    let button = |icon: Icon, name: std::borrow::Cow<'_, str>, key, verb| {
        let selected = icon == Icon::Pin && q.pinned;
        let glyph = icon.sized(m.icon_sm(), if selected { k.c.text_base } else { muted });
        let tool = Button::tool(k, name, m.control_medium(), glyph);
        let tool = if selected { tool.fill(control) } else { tool };
        tool.key(key)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| dispatch(d, action(verb), tx))
    };
    row()
        .w_full()
        .h(m.sidebar_item())
        .px(m.space_10())
        .gap(m.space_8())
        .items_center()
        .child(
            col()
                .w(m.space_6())
                .h(m.space_6())
                .clip_rounded(m.space_3())
                .fill(k.c.success.icon),
        )
        .child(
            Text::Label
                .truncated(k, tr!("Quick Terminal"))
                .font(Metrics::semibold(k.ty.body)),
        )
        .child(
            Text::Caption
                .truncated(k, status)
                .font(m.bridge_status())
                .color(muted)
                .grow(1.)
                .min_w(0.),
        )
        .child(
            row()
                .key("quick-terminal-shortcut")
                .label(tr!("Quick Terminal shortcut"))
                .h(m.control_small())
                .px(m.space_8())
                .items_center()
                .fill(control)
                .clip_rounded(k.radius.sm)
                .child(
                    Text::Caption
                        .truncated(k, shortcut)
                        .font(m.bridge_shortcut())
                        .color(muted),
                )
                .on_press(|d: &mut Desktop, tx: &mut Tx| dispatch(d, action("settings"), tx)),
        )
        .child(button(
            Icon::Settings,
            tr!("Open Quick Terminal settings"),
            "quick-terminal-settings",
            "settings",
        ))
        .child(button(
            Icon::Pin,
            if q.pinned {
                tr!("Unpin Quick Terminal")
            } else {
                tr!("Pin Quick Terminal")
            },
            "quick-terminal-pin",
            "pin",
        ))
        .child(button(
            Icon::X,
            tr!("Close Quick Terminal"),
            "quick-terminal-close",
            "hide",
        ))
}
