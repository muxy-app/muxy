use muxy_app_core::{Direction::Down, Layout, Tab};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, KeyEvent};

use super::*;
use crate::{commands::keymap::menu_shortcut, test_support::Headless};

fn window(h: Harness) -> Headless {
    let mut h = h.into_headless((960.0, 620.0), Env::new(true, 2.0));
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    h
}

fn tab(h: &Headless) -> &Tab {
    h.rt.state.model.main_tab().expect("visible tab")
}

fn key(h: &mut Headless, id: Id, key: Key) {
    let mods = menu_shortcut(id.definition().keys[0])
        .expect("binding")
        .modifiers();
    h.key(KeyEvent { key, mods });
    h.frame(Duration::ZERO);
}

#[test]
fn nested_drag_tracks_the_press_without_drift_and_persists_only_the_target() {
    let (mut state, left, right) = split();
    state.split_pane(right, Down).expect("nested");
    let h = Harness::new(stub_boot(state));
    let path = h.desktop.runner.state_path.clone();
    let mut h = window(h);
    let id = tab(&h).id;
    let sibling = h.rt.state.model.frame(left);
    let handle = format!("divider-tab-{id}-[Second]");
    let (x, y) = h.rt.find(&handle).expect("inner divider");
    h.rt.pointer_down(x, y + 2.0);
    for delta in [17.5, 41.0, -89.0] {
        h.rt.pointer_move(x + 24.0, y + delta + 2.0);
        h.frame(Duration::ZERO);
        let point = h.rt.find(&handle).expect("moved divider");
        assert!((point.1 - y - delta).abs() <= 0.5);
        assert_eq!(h.rt.state.model.frame(left), sibling);
    }
    h.rt.pointer_move(x, y + 900.0);
    h.rt.pointer_up(x, y + 900.0);
    h.frame(Duration::ZERO);
    let mut clamped = tab(&h).layout.clone();
    clamped
        .set_ratio(&[muxy_app_core::Branch::Second], 1.0)
        .expect("limit");
    assert_eq!(tab(&h).layout, clamped);
    let saved = muxy_app_core::store::load(path).expect("saved on release");
    assert_eq!(
        saved.current_project().expect("project").tabs[0].layout,
        clamped
    );
    h.click(&handle);
    h.click(&handle);
    h.frame(Duration::ZERO);
    assert_eq!(tab(&h).layout, clamped);
    key(&mut h, Id::ResizePaneLeft, Key::Left);
    let Layout::Split { ratio, .. } = tab(&h).layout else {
        unreachable!()
    };
    assert!(ratio < 0.5);
    key(&mut h, Id::EqualizeSplits, Key::Command('='));
    assert_eq!(tab(&h).layout, clamped.equalized().expect("balanced"));
}

#[test]
fn focus_routes_input_and_cycles_the_zoomed_layout() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    key(&mut h, Id::FocusPaneLeft, Key::Left);
    h.key(KeyEvent::from(Key::Text("p".into())));
    h.frame(Duration::ZERO);
    let input = h.requests.borrow()[&LOCAL]
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::Input(channel, bytes) => Some((channel, bytes)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(input, [(ChannelId(1), b"p".to_vec())]);
    key(&mut h, Id::ToggleZoomPane, Key::Enter);
    for (id, target) in [(Id::FocusNextPane, right), (Id::FocusPreviousPane, left)] {
        assert!(h.rt.dispatch_action(id.name()));
        h.frame(Duration::ZERO);
        assert_eq!(tab(&h).zoomed, Some(target));
        assert_eq!(h.rt.state.model.visible_panes(), [target]);
    }
    key(&mut h, Id::ToggleZoomPane, Key::Enter);
    assert_eq!(h.rt.state.model.visible_panes(), [left, right]);
}

#[test]
fn zoom_releases_only_hidden_channels_and_reattaches_the_same_sessions() {
    let (mut h, left, right) = attached_split();
    let tab = h.current().tabs[0].id;
    h.tab(TabCmd::Zoom(right));
    let detached = h.sent(LOCAL).filter_map(|w| {
        if let Work::Detach(c) = w {
            Some(c)
        } else {
            None
        }
    });
    assert!(detached.eq([ChannelId(1)]));
    assert!(h.runtime(right).live().is_some());
    h.tab(TabCmd::Zoom(right));
    h.session(viewport(left));
    assert!(
        sent!(h, Work::Attach {pane, session: Some(s), ..} if pane == left && s == session(42))
    );
    h.local(attached(left, session(42), 3, false));
    h.tab(TabCmd::New);
    for id in [left, right] {
        assert!(h.runtime(id).live().is_none());
    }
    h.tab(TabCmd::Select(tab));
    assert_eq!(h.active(), right);
    assert_eq!(h.desktop.model.visible_panes(), [left, right]);
}

#[test]
fn closing_a_zoomed_tab_checks_hidden_processes_before_removing_any_session() {
    let (mut h, left, right) = attached_split();
    h.tab(TabCmd::Zoom(left));
    h.tab(TabCmd::Close(h.current().tabs[0].id));
    let (check, id) = h.close_check();
    assert_eq!(id, session(42));
    h.local(Update::CloseChecked {
        check,
        session: id,
        result: Ok(None),
    });
    h.check_running();
    h.answer(Answer::Cancel);
    assert_eq!(h.saved().pane_session(right), Some((LOCAL, session(43))));
    assert_eq!(h.saved().pane_session(left), Some((LOCAL, session(42))));
    assert!(!sent!(h, Work::Discard(..)));
}

#[test]
fn close_discards_only_its_session_then_removes_the_empty_tab() {
    let (mut h, left, right) = attached_split();
    h.desktop.model.settings.window.confirm_running_process = false;
    h.session(Close(right));
    assert_eq!(h.active(), left);
    assert!(discarded(&mut h, session(43)));
    assert_eq!(h.saved().pending_discards(LOCAL), [session(43)]);
    assert!(!h.desktop.model.pane_runtime.contains_key(&right));
    h.session(Close(left));
    assert_eq!(h.current().tabs.len(), 0);
    assert!(discarded(&mut h, session(42)));
}
