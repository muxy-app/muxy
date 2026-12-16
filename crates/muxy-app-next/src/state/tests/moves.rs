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
