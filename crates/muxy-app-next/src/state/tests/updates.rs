use super::*;
use muxy_desktop_core::{
    server::{
        ServerUpdate,
        UpdateMode::{EndSessions, Preserve, WhenIdle},
    },
    updater::PreparedUpdate,
};
use muxy_protocol::ServerInfo;
fn review(h: &mut Harness, answer: Answer) {
    h.send(Msg::ReviewUpdate(false));
    h.answer(answer);
}
#[test]
fn update_flushes_pending_attaches_and_preserves_sessions_across_failures() {
    let (mut h, p) = new_tab();
    h.local(Update::ServerInfo(ServerInfo::current(), vec![]));
    h.desktop.model.updates.ready = Some(PreparedUpdate::fixture());
    review(&mut h, Answer::Cancel);
    assert!(!sent!(h, Work::Flush));
    review(&mut h, Answer::Update(0, false));
    assert!(sent!(h, Work::Flush));
    h.local(Update::Flushed);
    assert!(!sent!(h, Work::PrepareUpdate { .. }));
    h.attached(LOCAL, p, session(42), true);
    h.fail_next_save();
    h.local(Update::Flushed);
    assert!(!sent!(h, Work::PrepareUpdate { .. }));
    for _ in 0..2 {
        review(&mut h, Answer::Update(0, false));
        h.local(Update::Flushed);
        assert!(sent!(h, Work::PrepareUpdate { mode: Preserve, .. }));
        h.local(Update::PreparedForInstall(Err(ClientError::Timeout)));
        assert_eq!(h.saved().pane_session(p), Some((LOCAL, session(42))));
        h.desktop.model.updates.error = None;
    }
}
#[test]
fn restarting_the_server_with_a_compatible_update_requires_explicit_opt_in() {
    let mut h = ready(terminal().0, &[42]);
    h.local(Update::ServerInfo(ServerInfo::current(), vec![]));
    h.desktop.model.updates.ready = Some(PreparedUpdate::fixture());
    review(&mut h, Answer::Update(0, true));
    assert!(sent!(h, Work::Flush));
    h.local(Update::Flushed);
    assert!(sent!(
        h,
        Work::PrepareUpdate {
            mode: EndSessions,
            ..
        }
    ));
}

#[test]
fn a_new_download_keeps_the_schedule_and_rechecks_idle_before_install() {
    let mut h = ready(empty(), &[]);
    let server = ServerInfo::current();
    h.local(Update::ServerInfo(server.clone(), vec![]));
    let mut update = PreparedUpdate::fixture();
    update.build = None;
    h.desktop.model.updates.ready = Some(update.clone());
    review(&mut h, Answer::Update(0, false));
    update.version.push('5');
    h.desktop
        .model
        .updates
        .save(update, &mut vec![])
        .expect("persist");
    let path = h.profile.path().join("pending-update.json");
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("record")).expect("json");
    assert_eq!(record["scheduled"], true);
    for sessions in [1, 0] {
        h.local(Update::ServerChecked(Ok(ServerUpdate {
            server: server.clone(),
            sessions,
            replaced: false,
        })));
        assert_eq!(sent!(h, Work::Flush), sessions == 0);
    }
    h.local(Update::Flushed);
    assert!(sent!(h, Work::PrepareUpdate { mode: WhenIdle, .. }));
    h.local(Update::PreparedForInstall(Ok(None)));
    assert!(h.desktop.model.updates.scheduled);
    review(&mut h, Answer::Update(2, false));
    assert!(!h.desktop.model.updates.scheduled);
    review(&mut h, Answer::Update(1, false));
    h.answer(Answer::Cancel);
    assert!(!sent!(h, Work::Flush));
    review(&mut h, Answer::Update(1, false));
    h.answer(Answer::Confirm);
    h.local(Update::Flushed);
    assert!(sent!(
        h,
        Work::PrepareUpdate {
            mode: EndSessions,
            ..
        }
    ));
}
#[test]
fn only_an_announced_upgrade_reconnects_unless_stopped() {
    for (notify, stop) in [(true, true), (false, false), (true, false)] {
        let (state, pane) = terminal();
        let mut h = ready(state, &[42]);
        h.take_work(LOCAL);
        if stop {
            h.send(Msg::Server(ServerCmd::Stop(LOCAL)));
        }
        if notify {
            h.event(LOCAL, ClientEvent::ServerRestarting);
            h.session(viewport(pane));
            assert!(!sent!(h, Work::Attach { .. }));
        }
        h.event(LOCAL, ClientEvent::Disconnected);
        assert_eq!(sent!(h, Work::ReconnectAfterUpdate(_)), notify && !stop);
    }
}
