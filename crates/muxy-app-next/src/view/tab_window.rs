use muxy_app_core::{AppState, TabWindow, TabWindowId};
use rune::{CloseResponse, SharedWindowSpec, Tx};

use super::{Cx, Desktop, El, Kit, Msg, OverlayStack, Tab, TabCmd, Win, dispatch};
use crate::desktop;

pub(crate) fn open(
    model: &super::S,
    id: TabWindowId,
    app: Option<rune::AppHandle<Desktop>>,
    tx: &mut Tx,
) {
    if let Some((_, tab, w)) = model.state.tab_window(id) {
        tx.open_shared_window(spec(&model.state, tab, w, &model.settings, app));
    }
}

pub(crate) fn spec(
    state: &AppState,
    tab: &Tab,
    w: &TabWindow,
    settings: &muxy_app_core::settings::Settings,
    app: Option<rune::AppHandle<Desktop>>,
) -> SharedWindowSpec<Desktop> {
    let launch = crate::launch(w.bounds, settings.window.default_size, None);
    let spec = SharedWindowSpec::new(
        w.id.to_string(),
        tab.title(state.shown_pane(tab)),
        launch.size,
        super::view,
    )
    .titlebar(super::Metrics::new(settings.appearance.interface_size.multiplier()).titlebar(1.0))
    .on_ready(crate::state::window::parent(Win::Tab(w.id), app))
    .on_focus(desktop::on_focus)
    .on_placement(desktop::on_placement)
    .on_ime(crate::state::input::ime)
    .on_open_failed(|d, _, tx| {
        let win = Win::key(tx.window_key());
        if let Some(cmd) = d.model.return_tab(win) {
            dispatch(d, Msg::Tab(win, cmd), tx);
        }
    })
    .on_close_request(|d, tx| {
        let win = Win::key(tx.window_key());
        if let Some(tab) = d.model.command_tab(win) {
            dispatch(d, Msg::Tab(win, TabCmd::Close(tab.id)), tx);
        }
        if d.model.windows.contains_key(&win) {
            CloseResponse::Defer
        } else {
            CloseResponse::Close
        }
    })
    .poll(|d, _, tx| {
        if !d.model.windows.contains_key(&Win::key(tx.window_key())) {
            tx.close_window();
        }
        #[cfg(target_os = "macos")]
        return crate::state::webview::attach(d, tx);
        #[cfg(not(target_os = "macos"))]
        false
    });
    if let Some(p) = launch.position {
        spec.logical_position(p)
    } else {
        spec.centered()
    }
}

pub(super) fn view(d: &Desktop, cx: &Cx<Desktop>, k: &Kit, id: TabWindowId, root: El) -> El {
    let win = Win::Tab(id);
    let Some(ui) = d.model.windows.get(&win) else {
        return root;
    };
    let Some((_, tab, _)) = d.model.state.tab_window(id) else {
        return root;
    };
    let mut stack = OverlayStack::new(k, cx);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    d.pages.overlays(&d.model, win, &mut stack);
    super::pane_header::menu(&d.model, win, &mut stack);
    super::dialogs(&d.model, ui, win, k, &mut stack);
    let root = crate::commands::keymap::workspace(root, &d.model, win)
        .on_mount(move |d: &mut Desktop, tx: &mut Tx| {
            tx.set_keymap(crate::commands::keymap::build(
                &d.model.settings,
                &d.model.terminal.keybindings,
            ));
            if let Some(p) = d.model.active(win) {
                tx.focus(format!("pane-{p}"), false);
            }
        })
        .child(super::pane_header::surface(d, k, cx, tab));
    stack
        .mount(super::move_drag::overlay(root, &d.model, k, cx))
        .on_paste_content(crate::state::input::paste)
}
