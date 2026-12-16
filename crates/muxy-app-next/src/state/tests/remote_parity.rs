use super::*;

#[test]
fn remotes_stopped_by_the_user_or_needing_a_password_wait_for_connect() {
    let id = ServerId::new();
    let mut h = Harness::new(remote_boot(empty(), vec![entry(id)]));
    let connects = |h: &mut Harness| {
        h.take_work(id)
            .into_iter()
            .filter_map(|(g, w)| matches!(w, Work::Connect).then_some(g))
            .collect::<Vec<_>>()
    };
    assert_eq!(connects(&mut h), [1]);
    let reason = Some(muxy_client::RemoteReason::Unreachable);
    h.reply(id, 1, Update::ConnectFailed("offline".into(), reason));
    h.advance(Duration::from_secs(2));
    assert_eq!(connects(&mut h), [2]);
    h.reply(id, 2, Update::Connected(vec![]));
    h.send(Msg::Server(ServerCmd::Stop(id)));
    h.reply(
        id,
        2,
        Update::ServerStopped {
            restart: false,
            result: Ok(()),
        },
    );
    h.reply(id, 2, Update::Event(ClientEvent::Disconnected));
    h.advance(Duration::from_secs(600));
    assert_eq!(connects(&mut h), [] as [u64; 0]);
    h.send(Msg::Server(ServerCmd::Connect(id)));
    assert_eq!(connects(&mut h), [3]);
    h.reply(id, 3, Update::Connected(vec![]));
    h.desktop.model.settings.servers[0].password_login = true;
    let reason = Some(muxy_client::RemoteReason::AuthenticationFailed);
    h.reply(id, 3, Update::ConnectFailed("denied".into(), reason));
    h.reply(id, 3, Update::Event(ClientEvent::Disconnected));
    h.advance(Duration::from_secs(600));
    assert_eq!(connects(&mut h), [] as [u64; 0]);
}
