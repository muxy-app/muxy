use super::*;
use crate::state::moves::{Destination, Moving};
use muxy_app_core::TabPlace;
use muxy_protocol::Feature;

fn projects(state: &mut AppState) -> (ProjectId, ProjectId) {
    let home = state.current_project_id().expect("home");
    let other = state.add_project(LOCAL, directory()).expect("other");
    acknowledge(state);
    state.select_project(home).expect("select");
    (home, other)
}

fn enable(h: &mut Harness) {
    h.desktop
        .model
        .servers
        .get_mut(&LOCAL)
        .expect("server")
        .features
        .push(Feature::SESSION_MOVE);
}

#[test]
fn only_move_a_shared_session_together_and_once_until_confirmed() {
    let (mut s, first, second) = split();
    bind(&mut s, second, 42);
    let (home, other) = projects(&mut s);
    let tab = Moving::Tab(s.pane_tab(first).expect("tab"));
    let mut h = ready(s, &[42]);
    let place = TabPlace::end(other);
    let before = h.state().clone();
    h.tab(tab.to(place));
    assert_eq!(*h.state(), before);
    enable(&mut h);
    h.tab(Moving::Pane(second).to(place));
    assert_eq!(*h.state(), before);
    h.fail_next_save();
    h.tab(tab.to(place));
    assert_eq!(*h.state(), before);
    assert!(!sent!(h, Work::MoveSession(..)));
    h.tab(tab.to(place));
    assert_eq!(
        h.sent(LOCAL)
            .filter(|w| matches!(w, Work::MoveSession(id,p) if *id==session(42) && *p==other))
            .count(),
        1
    );
    assert_eq!(h.saved().current_project_id(), Some(other));
    h.tab(tab.to(TabPlace::end(home)));
    assert_eq!(h.current().id, other);
    h.local(Update::SessionMoved {
        session: session(42),
        result: Ok(()),
    });
    h.tab(tab.to(TabPlace::end(home)));
    assert_eq!(h.current().id, home);
    assert!(sent!(h,Work::MoveSession(_,p) if p==home));
}

#[test]
fn uncertain_moves_retry_once_then_replay_and_roll_back_on_refusal() {
    let (mut s, p) = terminal();
    let (home, other) = projects(&mut s);
    let mut h = ready(s, &[42]);
    enable(&mut h);
    h.tab(Moving::Pane(p).to(TabPlace::end(other)));
    for sent in [true, true, false] {
        assert_eq!(
            sent!(h,Work::MoveSession(_,project) if project==other),
            sent
        );
        assert!(h.saved().pending_session_move(LOCAL, session(42)).is_some());
        if sent {
            h.local(Update::SessionMoved {
                session: session(42),
                result: Err(ClientError::Timeout),
            });
        }
    }
    h.reconnect();
    enable(&mut h);
    h.identify(vec![info(home, 42)]);
    assert!(sent!(h,Work::MoveSession(_,project) if project==other));
    h.local(Update::SessionMoved {
        session: session(42),
        result: Err(rejected(ErrorCode::UnknownProject)),
    });
    let saved = h.saved();
    assert_eq!(saved.pane_project(p).expect("owner").id, home);
    assert_eq!(saved.pane_session(p), Some((LOCAL, session(42))));
    assert!(saved.pending_session_move(LOCAL, session(42)).is_none());
    assert!(saved.project(other).expect("other").tabs.is_empty());
}

#[test]
fn pending_creation_can_detach_but_cannot_change_projects() {
    let (mut s, p) = terminal();
    let (home, other) = projects(&mut s);
    let mut h = ready(s, &[42]);
    enable(&mut h);
    h.tab(TabCmd::New);
    let pane = h.active();
    h.session(SessionCmd::Attach(pane, SIZE));
    let tab = Moving::Tab(h.state().pane_tab(pane).expect("tab"));
    h.tab(tab.to(TabPlace::end(other)));
    assert_eq!(h.state().pane_project(pane).expect("original").id, home);
    h.tab(TabCmd::Drop(tab, Destination::Window(None)));
    assert!(h.saved().pane_window(pane).is_some());
    assert_eq!(h.active(), p);
}

use super::tabs::{choose, fixture, window};
use muxy_core::shortcuts::ShortcutId as Id;

#[test]
fn detached_panes_keep_their_channels_and_return_from_their_own_window() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    let (x, y) = h.rt.find(&format!("header-handle-{left}")).expect("handle");
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    h.frame(Duration::ZERO);
    h.rt.resolve_popup(Some(Id::MovePaneToNewTab.name()))
        .expect("new tab");
    h.frame(Duration::from_millis(350));
    let tab = h.rt.state.model.main_tab().expect("new tab").id;
    assert_ne!(h.rt.state.model.state.pane_tab(right), Some(tab));
    choose(&mut h, tab, "detach");
    let id = h.rt.state.model.state.pane_window(left).expect("detached");
    assert_eq!(h.rt.state.model.active(Win::Main), Some(right));
    assert_eq!(h.rt.state.model.active(Win::Tab(id)), Some(left));
    assert!(h.rt.state.paint.contains_key(&(Win::Tab(id), left)));
    h.rt.with_window(&id.to_string(), |w| {
        w.frame(0.0);
        assert!(w.find(&format!("grid-{left}")).is_some());
        w.click(&format!("header-return-{left}"));
    })
    .expect("shared window");
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    assert_eq!(h.rt.state.model.active(Win::Main), Some(left));
    assert!(h.rt.state.model.state.pane_window(left).is_none());
    assert!(h.rt.shared_window_keys().is_empty());
}

#[test]
fn restored_window_close_removes_only_its_tab() {
    let (mut h, [a, b]) = fixture();
    h.tab(TabCmd::Drop(Moving::Tab(b), Destination::Window(None)));
    let id = h.saved().tab_windows().next().expect("detached").2.id;
    let mut h = window(Harness::new(stub_boot(h.saved())));
    h.rt.request_close_window(&id.to_string());
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    let model = &h.rt.state.model;
    assert!(model.state.tab_window(id).is_none());
    assert_eq!(model.main_tab().expect("remaining").id, a);
    assert!(h.rt.shared_window_keys().is_empty());
}
