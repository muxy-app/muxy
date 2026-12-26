use std::sync::{Arc, Mutex};

use super::*;

fn running(version: &str) -> Update {
    Update::ServerInfo(
        muxy_protocol::ServerInfo {
            build: muxy_protocol::BuildInfo {
                version: version.into(),
                ..muxy_protocol::BuildInfo::current()
            },
            ..muxy_protocol::ServerInfo::current()
        },
        Vec::new(),
    )
}

fn ended() -> Update {
    Update::Event(ClientEvent::SessionEnded {
        session: SessionId::new(9).expect("session"),
        reason: ExitReason::Exited(0),
    })
}

fn restarts(requests: &std::sync::mpsc::Receiver<(u64, Work)>) -> usize {
    drain_work(requests)
        .iter()
        .filter(|work| matches!(work, Work::RestartIfIdle))
        .count()
}

fn reconnects(requests: &std::sync::mpsc::Receiver<(u64, Work)>) -> bool {
    drain_work(requests)
        .iter()
        .any(|work| matches!(work, Work::Connect))
}

#[muxy_ui::test]
fn an_updated_remote_switches_servers_only_once_its_terminals_end(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let (mut boot, _, remotes) = boot_with(vec![entry(server, "box")]);
    let commands = Arc::new(Mutex::new(Vec::new()));
    let ran = commands.clone();
    boot.workers = boot.workers.with_run(move |_, command, _| {
        ran.lock().expect("commands").push(command.to_owned());
        if command.contains("install-muxy.sh") {
            Ok("Installed Muxy 2.1.0".into())
        } else {
            Ok("/home/dev/.local/bin/muxy\n.muxy/current/muxy\nmuxy 2.1.0\n".into())
        }
    });
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&server).expect("worker");
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        connect_remote(model, server, vec![], &[], cx);
        model.receive((server, model.generation(server), running("2.0.0")), cx);
        drain_work(&worker);
        model.update_server(server, "2.1.0", cx);
        model.disconnect(server, cx);
        model.connect_server(server, cx);
        let generation = model.generation(server);
        model.receive((server, generation, Update::Connected(vec![])), cx);
        model.receive((server, generation, running("2.0.0")), cx);
        drain_work(&worker);
    });
    cx.run_until_parked();
    {
        let commands = commands.lock().expect("commands");
        assert_eq!(commands.len(), 2);
        assert!(commands[0].contains("--version 2.1.0") && commands[0].contains("--replace"));
    }
    assert_eq!(restarts(&worker), 1);

    view.update(cx, |model, cx| {
        let generation = model.generation(server);
        model.receive((server, generation, Update::RestartedIfIdle(Ok(false))), cx);
        assert_eq!(model.status_of(server), ServerStatus::Connected);
        assert!(!reconnects(&worker));
        model.receive((server, generation, ended()), cx);
        assert_eq!(restarts(&worker), 1);
        model.receive((server, generation, Update::RestartedIfIdle(Ok(true))), cx);
        assert!(reconnects(&worker));
    });

    view.update(cx, |model, cx| {
        let generation = model.generation(server);
        model.receive((server, generation, Update::Connected(vec![])), cx);
        model.receive((server, generation, running("2.0.0")), cx);
        model.probe_installed(server, cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        let generation = model.generation(server);
        model.receive((server, generation, ended()), cx);
    });
    assert_eq!(restarts(&worker), 0);
}

#[muxy_ui::test]
fn recreated_runtime_ignores_the_previous_install(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let (mut boot, _, _) = boot_with(vec![entry(server, "box")]);
    boot.workers = boot.workers.with_run(|_, command, _| {
        if command.contains("2.1.0") {
            Ok(String::new())
        } else {
            Err("old failure".into())
        }
    });
    let (view, cx) = launch(boot, cx);
    for version in ["2.1.0", "2.2.0"] {
        view.update(cx, |model, cx| {
            model.install_server(server, version, cx);
            model
                .set_proxy(
                    Some(muxy_app_core::settings::ProxySettings {
                        global: true,
                        host: "127.0.0.1".into(),
                        port: 8080,
                        ..Default::default()
                    }),
                    cx,
                )
                .unwrap();
            model.set_proxy(None, cx).unwrap();
            let runtime = model.servers.get_mut(server).unwrap();
            assert!(runtime.install.is_none());
            runtime.error = Some("new failure".into());
        });
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            let runtime = model.servers.get(server).unwrap();
            assert_eq!(runtime.error.as_deref(), Some("new failure"));
            assert!(runtime.install.is_none());
        });
    }
}
