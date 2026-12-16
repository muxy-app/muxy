use muxy_app_core::{TabWindow, TabWindowId};
use muxy_ui_next::{FloatingPanel, Size};
use rune::{Drag, Phase, Tx};

use super::{
    Cx, Desktop, El, Icon, Kit, Metrics, Msg, S, Tab, TabCmd, Text, Win, dispatch, row, tr,
};
use crate::state::{floating::Action, input::focus};

fn panel(s: &S, w: &TabWindow, area: [f32; 2], scale: f32) -> FloatingPanel {
    let m = Metrics::new(1.0);
    let [width, height] = area.map(|x| x / scale);
    let frame = w
        .floating()
        .and_then(|f| f.frame)
        .filter(|r| r.iter().all(|v| v.is_finite()))
        .unwrap_or_else(|| {
            let step = s
                .floats
                .stack
                .iter()
                .position(|&id| id == w.id)
                .unwrap_or_default();
            let offset = f32::from(u8::try_from(step % 6).unwrap_or_default()) * m.control();
            let panel_w = m.floating_width().min(width * 0.7);
            let panel_h = m.floating_height().min(height * 0.6);
            [
                (width - panel_w) * 0.5 + offset,
                (height - panel_h) / 3.0 + offset,
                panel_w,
                panel_h,
            ]
        });
    FloatingPanel {
        frame,
        area: [width, height],
        minimum: [m.floating_min_width(), m.floating_min_height()],
    }
    .bounded()
}

pub(super) fn act(d: &mut Desktop, action: Action, tx: &mut Tx) {
    dispatch(d, Msg::Tab(Win::Main, TabCmd::Float(action)), tx);
}

fn drag(d: &mut Desktop, id: TabWindowId, p: &mut Drag, edges: [i8; 2], tx: &mut Tx) {
    let s = &d.model;
    let Some((_, _, w)) = s.state.tab_window(id) else {
        return;
    };
    let [_, _, width, height] = s.windows[&Win::Main].screen;
    let scale = s.settings.appearance.interface_size.multiplier();
    let frame = panel(s, w, [width, height], scale).drag(p, edges, scale);
    tx.instant();
    if p.phase == Phase::Down {
        if let Some(pane) = w.active_pane() {
            focus(d, pane, tx);
        }
    } else {
        act(d, Action::Frame(id, frame), tx);
        if p.phase == Phase::Up {
            dispatch(d, Msg::Tab(Win::Main, TabCmd::EndResize), tx);
        }
    }
}

pub(super) fn handle(el: El, tab: &Tab) -> El {
    if let Some(w) = tab.window.as_ref().filter(|w| w.is_floating()) {
        let id = w.id;
        el.cursor(rune::Cursor::Grab)
            .focusable(false)
            .on_drag(move |d, p, tx| drag(d, id, p, [0, 0], tx))
    } else {
        el.window_drag().preserve_focus_on_press(true)
    }
}

pub(super) fn mount(mut root: El, d: &Desktop, k: &Kit, cx: &Cx<Desktop>) -> El {
    let s = &d.model;
    if s.floats.stack.is_empty() || s.state.floats_hidden() {
        return root;
    }
    let m = k.ext::<Metrics>();
    let (width, height) = cx.window_size();
    let mut pills = Vec::new();
    for &id in &s.floats.stack {
        let Some((_, tab, window)) = s.state.tab_window(id) else {
            continue;
        };
        if s.shown_float(id, true) {
            let title = tab.title(window.active_pane());
            let provider = tab
                .displayed_pane(window.active_pane())
                .and_then(|p| s.provider(p));
            let icon = provider.map_or(Icon::TerminalWindow, super::activity::provider);
            let pill = row()
                .key(format!("restore-{id}"))
                .role("button")
                .focusable(true)
                .on_key(move |d: &mut Desktop, ev, tx| {
                    if ev.mods.is_empty()
                        && (ev.key == rune::Key::Enter
                            || matches!(&ev.key,rune::Key::Text(text) if text==" "))
                    {
                        act(d, Action::Restore(id), tx);
                        return true;
                    }
                    false
                })
                .label(tr!("Restore Pane: %@", title))
                .h(m.control_large())
                .w(m.floating_pill())
                .px(m.space_12())
                .gap(m.space_8())
                .items_center()
                .fill(k.c.layer_02)
                .hover(k.c.layer_03)
                .border(m.stroke(), k.c.border_strong)
                .radius(m.radius_full())
                .focus_ring(m.focus_width(), -m.focus_width(), k.c.border_focus)
                .child(icon.build(k, Size::Default, k.c.text_base))
                .child(Text::Body.truncated(k, title).shrink())
                .on_press(move |d: &mut Desktop, tx: &mut Tx| act(d, Action::Restore(id), tx));
            pills.push(pill);
        } else if s.shown_float(id, false) {
            let frame = panel(s, window, [width, height], m.multiplier());
            let body = super::pane_header::surface(d, k, cx, tab);
            let mut card = frame.build(k, &format!("float-{id}"), body, move |d, p, e, tx| {
                drag(d, id, p, e, tx);
            });
            if window.floating().is_some_and(|f| f.frame.is_none()) {
                card = card.on_mount(move |d: &mut Desktop, tx: &mut Tx| {
                    act(d, Action::Frame(id, frame.frame), tx);
                });
            }
            root.push_child(card);
        }
    }
    if !pills.is_empty() {
        let bottom = m.space_16()
            + if s.settings.appearance.status_bar_visible {
                m.control()
            } else {
                0.0
            };
        root.push_child(
            row()
                .key("minimized")
                .pin(None, None, Some(m.space_16()), Some(bottom))
                .gap(m.space_8())
                .max_w((width - m.space_32()).max(0.0))
                .scroll_x()
                .scroll_x_wheel(true)
                .children(pills),
        );
    }
    root
}
