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

#[test]
fn password_connect_redacts_input_and_cancels_the_pending_tab() {
    let id = ServerId::new();
    let mut remote = entry(id);
    remote.password_login = true;
    let mut h = Harness::new(remote_boot(terminal().0, vec![remote]))
        .into_headless((900., 600.), rune::Env::default());
    h.rt.window_focus(true);
    h.post(Msg::Tab(Win::Main, TabCmd::Home(id, None)));
    h.frame(Duration::from_millis(350));
    h.key(rune::Key::Enter.into());
    h.frame(Duration::ZERO);
    assert!(h.rt.state.model.windows[&Win::Main].modal());
    h.key(rune::Key::Escape.into());
    h.frame(Duration::from_millis(350));
    assert!(h.rt.state.model.pending_remote.is_none());
    assert!(h.rt.state.model.servers[&id].password_needed);
    h.post(Msg::Server(ServerCmd::Connect(id)));
    h.frame(Duration::from_millis(350));
    h.rt.paste("temporary-secret");
    h.frame(Duration::ZERO);
    assert!(
        !h.rt
            .accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.contains("temporary-secret")))
    );
    h.key(rune::Key::Enter.into());
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.servers[&id].password_needed);
    assert_eq!(
        h.requests.borrow()[&id]
            .try_iter()
            .filter(|(_, w)| matches!(w, Work::Connect))
            .count(),
        1
    );
}

#[test]
fn adding_a_custom_target_from_the_tour_connects_once_and_returns_to_the_tour() {
    let mut fake = stub_boot(terminal().0);
    fake.boot.show_onboarding = true;
    let mut h = Harness::new(fake).into_headless((1000., 620.), rune::Env::default());
    h.rt.window_focus(true);
    for key in [
        "onboarding-dot-6",
        "onboarding-add-server",
        "server-custom-command",
        "server-command",
    ] {
        h.frame(Duration::from_secs(1));
        h.click(key);
    }
    let command = "swiftvm ssh 'my vm'";
    h.rt.paste(command);
    h.frame(Duration::ZERO);
    h.click("server-save");
    h.frame(Duration::from_secs(1));
    let entry = &h.rt.state.model.settings.servers[0];
    assert_eq!(entry.ssh_command.as_deref(), Some(command));
    assert_eq!(
        h.requests.borrow()[&entry.id]
            .try_iter()
            .filter(|(_, w)| matches!(w, Work::Connect))
            .count(),
        1
    );
    assert!(h.rt.active_key_context().has_tag("Onboarding"));
}

#[test]
fn an_installed_upgrade_waits_for_idle_and_does_not_restart_twice() {
    use muxy_desktop_core::remote_servers::Outdated;
    let (mut h, id, _) = remote_project();
    let check = |h: &mut Harness| {
        let s = h.desktop.model.servers.get_mut(&id).expect("remote");
        s.outdated = Some(Outdated {
            running: "2.0.0".into(),
            installed: None,
        });
        let epoch = s.epoch(id);
        h.send(Msg::RemoteResult(
            epoch,
            Ok("/opt/bin/muxy\n.muxy/current/muxy\nmuxy 2.1.0".into()),
        ));
    };
    check(&mut h);
    assert!(h.sent(id).any(|w| matches!(w, Work::RestartIfIdle)));
    h.emit(id, Update::RestartedIfIdle(Ok(false)));
    assert!(h.desktop.model.servers[&id].ready());
    h.event(
        id,
        ClientEvent::SessionEnded {
            session: session(9),
            reason: Exited(0),
        },
    );
    assert!(h.sent(id).any(|w| matches!(w, Work::RestartIfIdle)));
    h.emit(id, Update::RestartedIfIdle(Ok(true)));
    assert!(h.sent(id).any(|w| matches!(w, Work::Connect)));
    h.emit(id, Update::Connected(vec![]));
    check(&mut h);
    assert!(!h.sent(id).any(|w| matches!(w, Work::RestartIfIdle)));
}
