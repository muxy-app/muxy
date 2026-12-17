use super::super::remotes::Action::{Changed, Edit, Move, Probe, Save, Trust};
use super::*;
use crate::test_support::Headless;
use rune::Key::{Enter, Escape};
const POPUP: &str = "remote-servers-section";

fn connects(h: &Headless, id: ServerId) -> usize {
    h.requests.borrow()[&id]
        .try_iter()
        .filter(|(_, w)| matches!(w, Work::Connect))
        .count()
}
fn show(boot: crate::test_support::FakeBoot) -> Headless {
    let mut h = Harness::new(boot).into_headless((1000., 720.), rune::Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::from_millis(350));
    h
}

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
    let stopped = Update::ServerStopped {
        restart: false,
        result: Ok(()),
    };
    h.reply(id, 2, stopped);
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
    let mut h = show(remote_boot(terminal().0, vec![remote]));
    h.post(Msg::Tab(Win::Main, TabCmd::Home(id, None)));
    h.frame(Duration::from_millis(350));
    h.key(Enter.into());
    h.frame(Duration::ZERO);
    assert!(h.rt.state.model.windows[&Win::Main].modal());
    h.key(Escape.into());
    h.frame(Duration::from_millis(350));
    assert!(h.rt.state.model.pending_remote.is_none());
    assert!(h.rt.state.model.servers[&id].password_needed);
    h.post(Msg::Server(ServerCmd::Connect(id)));
    h.frame(Duration::from_millis(350));
    h.rt.paste("temporary-secret");
    h.frame(Duration::ZERO);
    let tree = h.rt.accessibility_tree();
    let mut values = tree.nodes.iter().filter_map(|(_, n)| n.value());
    assert!(!values.any(|v| v.contains("temporary-secret")));
    h.key(Enter.into());
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.servers[&id].password_needed);
    assert_eq!(connects(&h, id), 1);
}

#[test]
fn adding_a_custom_target_from_the_tour_connects_once_and_returns_to_the_tour() {
    let mut fake = stub_boot(terminal().0);
    fake.boot.show_onboarding = true;
    let mut h = show(fake);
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
    assert_eq!(connects(&h, entry.id), 1);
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
    let ended = ClientEvent::SessionEnded {
        session: session(9),
        reason: Exited(0),
    };
    h.event(id, ended);
    assert!(h.sent(id).any(|w| matches!(w, Work::RestartIfIdle)));
    h.emit(id, Update::RestartedIfIdle(Ok(true)));
    assert!(h.sent(id).any(|w| matches!(w, Work::Connect)));
    h.emit(id, Update::Connected(vec![]));
    check(&mut h);
    assert!(!h.sent(id).any(|w| matches!(w, Work::RestartIfIdle)));
}

#[test]
fn target_edits_drop_typed_and_cached_passwords_but_renaming_keeps_them() {
    use muxy_desktop_core::remote_servers::ConnectionTest::Failed;
    let id = ServerId::new();
    let mut fake = remote_boot(empty(), vec![]);
    let mut e = entry(id);
    e.password_login = true;
    let path = fake.boot.state_path.with_file_name("settings.toml");
    fake.boot.settings.add_server(e, &path).expect("fixture");
    let (tx, rx) = std::sync::mpsc::channel();
    fake.boot.workers = fake.boot.workers.with_probe(move |_| {
        tx.send(()).expect("probe");
        Err("changed key".into())
    });
    let mut h = Harness::new(fake);
    let result = |h: &mut Harness| h.desktop.model.editor().expect("form").result.clone();
    let edit = |h: &mut Harness, field: usize, value: &str| {
        h.desktop.model.editor().expect("form").fields[field].text = value.into();
        h.send(Msg::Remote(Changed(field)));
    };
    h.send(Msg::Remote(Edit(Some(id))));
    edit(&mut h, 7, "temporary-secret");
    h.send(Msg::Remote(Probe));
    assert_eq!(result(&mut h), Some(Failed("changed key".into())));
    h.send(Msg::Remote(Trust));
    assert_eq!(rx.try_iter().count(), 1);
    h.send(Msg::Remote(Save));
    let saved = std::fs::read_to_string(path).expect("settings");
    assert!(!saved.contains("temporary-secret"));
    h.send(Msg::Remote(Edit(Some(id))));
    edit(&mut h, 0, "Renamed");
    h.send(Msg::Remote(Save));
    assert!(h.desktop.runner.passwords.has(id));
    h.send(Msg::Remote(Edit(Some(id))));
    edit(&mut h, 7, "second-secret");
    edit(&mut h, 2, "other");
    h.send(Msg::Remote(Probe));
    assert!(matches!(result(&mut h), Some(Failed(_))));
    assert!(rx.try_recv().is_err());
    h.send(Msg::Remote(Save));
    assert!(!h.desktop.runner.passwords.has(id));
    assert!(h.desktop.model.servers[&id].password_needed);
    assert!(!h.sent(id).any(|w| matches!(w, Work::Connect)));
}

#[test]
fn settings_selection_never_extends_a_popover_forget_to_other_servers() {
    let (remote, other) = (ServerId::new(), ServerId::new());
    let (catalog, id) = remote_catalog();
    let mut state = terminal().0;
    state.apply_catalog(remote, &catalog).expect("catalog");
    state.open_terminal_tab(id).expect("remote tab");
    let mut boot = stub_boot(state);
    let path = boot.boot.state_path.with_file_name("settings.toml");
    let settings = &mut boot.boot.settings;
    for server in [remote, other] {
        settings.add_server(entry(server), &path).expect("fixture");
    }
    let mut h = show(boot);
    let wait = Duration::from_millis(350);
    for key in [POPUP, "manage-servers", "servers-select-all"] {
        h.click(key);
        h.frame(wait);
    }
    let ids = h.rt.state.model.sidebar.selection.clone();
    assert_eq!(ids, [remote, other]);
    h.post(Msg::Remote(Move(ids, "Work".into())));
    h.frame(wait);
    let disk = muxy_app_core::settings::Settings::load(&path).expect("group");
    let groups: Vec<_> = disk.servers.iter().map(|e| e.group.as_deref()).collect();
    assert_eq!(groups, [Some("Work"); 2]);
    for popup in [false, true] {
        if popup {
            h.click(POPUP);
            h.frame(wait);
        }
        let key = if popup { "remote" } else { "servers-row" };
        let (x, y) = h.rt.find(&format!("{key}-{remote}")).expect("row");
        h.rt.secondary_down(x, y);
        h.rt.secondary_up(x, y);
        h.frame(wait);
        h.click("forget-servers");
        h.frame(wait);
        assert_eq!(h.rt.state.model.sidebar.selection, [remote, other]);
        let answer = if popup { Enter } else { Escape };
        h.key(answer.into());
        h.frame(wait);
    }
    let s = &h.rt.state.model;
    assert!(s.state.project(id).is_none());
    assert_eq!(s.settings.servers, disk.servers[1..]);
    let work = h.requests.borrow();
    let mut sent = work[&remote].try_iter();
    assert!(!sent.any(|(_, w)| matches!(w, Work::StopServer { .. })));
}

#[test]
fn only_plain_ssh_prefixes_connect_without_a_user_action() {
    for prefix in ["ssh box", "/usr/bin/ssh box", "other ssh box"] {
        let id = ServerId::new();
        let mut e = entry(id);
        e.ssh.clear();
        e.ssh_command = Some(prefix.into());
        let mut h = Harness::new(remote_boot(empty(), vec![e]));
        let work = h.take_work(id);
        if prefix.starts_with("other") {
            assert!(work.is_empty());
        } else {
            assert!(matches!(work.as_slice(), [(_, Work::ConnectWithSsh(_))]));
        }
        assert!(h.desktop.model.state.window().active_pane.is_none());
    }
}

#[test]
fn pairing_cannot_take_another_computers_certificate_or_lose_its_token_on_forget()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::remotes::Action::Forget;
    use muxy_app_core::settings::{PairedServer, PairingTokens, Settings};
    use muxy_protocol::{DeviceId, PairingInvite};

    let mut fake = stub_boot(empty());
    let path = fake.profile.path().join("settings.toml");
    let tokens = path.with_file_name("paired-servers.toml");
    let mut add = |name: &str, fingerprint: &str, token| {
        let entry = ServerEntry::paired(
            name.into(),
            PairedServer {
                hosts: vec![format!("{name}.local")],
                port: 7419,
                fingerprint: fingerprint.repeat(32),
                device: DeviceId::new(),
            },
        );
        let id = entry.id;
        fake.boot
            .settings
            .add_server(entry, &path)
            .expect("paired server");
        PairingTokens::set(&tokens, id, &[token; 32]).expect("token");
        id
    };
    let studio = add("studio", "AB", 3);
    let laptop = add("laptop", "cd", 4);
    let mut h = Harness::new(fake);
    let invite = PairingInvite {
        hosts: vec!["studio.local".into()],
        port: 7419,
        fingerprint: [0xab; 32],
        secret: [1; 16],
    };
    h.send(Msg::Remote(Edit(Some(laptop))));
    let s = &mut h.desktop.model;
    s.editor().expect("form").fields[2].text = invite.to_link();
    let effects = crate::state::update(s, Msg::Remote(Save));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, crate::state::Effect::Background(_)))
    );
    assert!(matches!(
        s.editor().expect("form").result,
        Some(muxy_desktop_core::remote_servers::ConnectionTest::Failed(_))
    ));
    h.send(Msg::Remote(crate::state::remotes::Action::Cancel));
    let forget = |h: &mut Harness| {
        h.send(Msg::Remote(Forget(vec![studio])));
        h.answer(Answer::Confirm);
    };
    let before = h.desktop.model.settings.servers.clone();
    for file in [&tokens, &path] {
        let saved = std::fs::read(file)?;
        std::fs::write(file, "damaged = [")?;
        forget(&mut h);
        std::fs::write(file, saved)?;
        assert_eq!(h.desktop.model.settings.servers, before);
        assert_eq!(Settings::load(&path)?.servers, before);
        assert_eq!(PairingTokens::load(&tokens)?.token(studio), Some([3; 32]));
    }
    forget(&mut h);
    assert!(Settings::load(&path)?.server(studio).is_none());
    let saved = PairingTokens::load(&tokens)?;
    assert!(saved.token(studio).is_none());
    assert_eq!(saved.token(laptop), Some([4; 32]));
    Ok(())
}
