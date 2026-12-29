use super::*;
use std::sync::{Arc, Mutex};

fn custom(command: &str) -> ServerFields {
    ServerFields {
        ssh_command: Some(command.into()),
        ..ServerFields::default()
    }
}

#[muxy_ui::test]
fn custom_probes_and_installation_use_the_same_target_without_app_credentials(
    cx: &mut TestAppContext,
) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let probing = calls.clone();
    let installing = calls.clone();
    let (mut boot, _, _) = boot_with(vec![]);
    boot.workers = boot
        .workers
        .with_probe(move |target| {
            assert!(target.is_custom_command());
            assert!(target.askpass().is_none());
            let mut calls = probing.lock().expect("calls");
            calls.push(target.clone());
            if calls.len() == 1 {
                Err(crate::boot::ProbeFailure::NotInstalled(
                    "not installed".into(),
                ))
            } else {
                Ok("2.1.0".into())
            }
        })
        .with_run(move |target, command, archive| {
            let mut calls = installing.lock().expect("calls");
            assert_eq!(calls.first(), Some(target));
            assert!(command.contains("--version 2.1.0"));
            assert!(archive.is_none());
            calls.push(target.clone());
            Ok(String::new())
        });
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let form = ServerFields {
        host: "ignored".into(),
        user: "ignored".into(),
        port: "invalid".into(),
        identity_file: "/private/ignored".into(),
        password_login: true,
        password: "never forwarded".into(),
        ..custom("vm ssh 'dev box' --")
    };
    view.update(cx, |model, cx| model.test_remote_server(None, &form, cx));
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(matches!(
            model.server_probe("vm ssh 'dev box' --"),
            Some(ConnectionTest::NotInstalled(_))
        ));
        model.install_test_server(
            None,
            &form,
            crate::remote_install::Source::Release("2.1.0".into()),
            cx,
        );
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert_eq!(
            model.server_probe("vm ssh 'dev box' --"),
            Some(&ConnectionTest::Succeeded("2.1.0".into()))
        );
        let server = model.save_remote_server(None, &form, cx).expect("saved");
        let runtime = model.servers.get(server).expect("runtime");
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 3);
        assert_eq!(
            runtime.target.as_ref(),
            calls
                .first()
                .cloned()
                .map(crate::boot::Target::Ssh)
                .as_ref()
        );
        assert!(!runtime.password_login);
        assert!(!model.servers.passwords.has(server));
    });
    let saved = listed(&path).pop().expect("entry");
    assert_eq!(saved.ssh, "");
    assert!(saved.identity_file.is_none());
    assert!(!saved.password_login);
    assert_eq!(saved.ssh_command, form.ssh_command);
    assert!(
        !std::fs::read_to_string(path)
            .expect("settings")
            .contains("never forwarded")
    );
}

fn global_proxy() -> muxy_app_core::settings::ProxySettings {
    muxy_app_core::settings::ProxySettings {
        global: true,
        host: "127.0.0.1".into(),
        port: 8080,
        ..Default::default()
    }
}

#[muxy_ui::test]
fn a_saved_plain_ssh_command_connects_without_opening_a_tab(cx: &mut TestAppContext) {
    let mut entry = ServerEntry::new("devbox".into(), String::new());
    entry.ssh_command = Some("ssh dev@box".into());
    let server = entry.id;
    let (boot, _, remotes) = boot_with(vec![entry]);
    let proxy = global_proxy();
    proxy
        .save(&boot.state_path.with_file_name("proxy.toml"))
        .expect("saved proxy");
    let proxy = crate::proxy::ssh_command(&proxy).expect("SSH proxy");
    let direct = muxy_client::SshTarget::new("dev@box")
        .expect("destination")
        .with_program("ssh");
    let proxied = direct.clone().with_proxy(proxy);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&server).expect("worker");
    let batch_connection = |expected: &muxy_client::SshTarget| {
        let (generation, request) = worker.try_recv().expect("automatic connection request");
        let Work::ConnectWithSsh(target) = request else {
            panic!("expected a non-interactive SSH connection");
        };
        assert_eq!(target.as_ref(), expected);
        generation
    };
    let generation = batch_connection(&proxied);
    view.update(cx, |model, cx| {
        let unreachable = Some(muxy_client::RemoteReason::Unreachable);
        let failed = Update::ConnectFailed("offline".into(), unreachable);
        model.receive((server, generation, failed), cx);
    });
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let generation = batch_connection(&proxied);
    view.update(cx, |model, cx| {
        model.receive((server, generation, Update::Connected(vec![])), cx);
        assert_eq!(model.status_of(server), ServerStatus::Connected);
        assert!(model.active_tab().is_none());
    });
    drain_work(&worker);
    view.update(cx, |model, cx| {
        model.set_proxy(None, cx).expect("removed proxy");
    });
    assert!(batch_connection(&direct) > generation);
}

#[muxy_ui::test]
fn changing_the_proxy_does_not_interrupt_a_remote_stop(cx: &mut TestAppContext) {
    let mut entry = ServerEntry::new("devbox".into(), String::new());
    entry.ssh_command = Some("ssh dev@box".into());
    let server = entry.id;
    let (boot, _, remotes) = boot_with(vec![entry]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&server).expect("worker");
    let (generation, Work::ConnectWithSsh(_)) = worker.try_recv().expect("startup connection")
    else {
        panic!("expected a non-interactive SSH connection");
    };
    view.update(cx, |model, cx| {
        model.receive((server, generation, Update::Connected(vec![])), cx);
        model.confirm_server_control(server, false, model.window, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Stop");
    cx.run_until_parked();
    assert!(
        drain_work(&worker)
            .iter()
            .any(|work| matches!(work, Work::StopServer { restart: false }))
    );
    view.update(cx, |model, cx| {
        model
            .set_proxy(Some(global_proxy()), cx)
            .expect("saved proxy");
        assert_eq!(model.status_of(server), ServerStatus::Stopping);
        let stopped = Update::ServerStopped {
            restart: false,
            result: Ok(()),
        };
        model.receive((server, generation, stopped), cx);
        assert_eq!(model.status_of(server), ServerStatus::Disconnected);
    });
}

#[muxy_ui::test]
fn a_version_probe_reuses_the_ssh_target_that_reached_the_server(cx: &mut TestAppContext) {
    let saved = "ssh dev@box";
    let mut entry = ServerEntry::new("devbox".into(), String::new());
    entry.ssh_command = Some(saved.into());
    let server = entry.id;
    let (mut boot, _, remotes) = boot_with(vec![entry]);
    let (runs, probes) = std::sync::mpsc::channel();
    boot.workers = boot.workers.with_run(move |target, _, _| {
        runs.send(target.clone()).expect("probe listener");
        Ok("muxy 1.8.4".into())
    });
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&server).expect("worker");
    let failed = || {
        Update::ConnectFailed(
            "incompatible".into(),
            Some(muxy_client::RemoteReason::Incompatible),
        )
    };
    let (generation, Work::ConnectWithSsh(batch)) = worker.try_recv().expect("launch connection")
    else {
        panic!("expected a non-interactive SSH connection");
    };
    view.update(cx, |model, cx| {
        model.receive((server, generation, failed()), cx);
    });
    cx.run_until_parked();
    assert_eq!(probes.try_recv().expect("automatic version probe"), *batch);

    view.update(cx, |model, cx| model.connect_remote_server(server, cx));
    let (generation, work) = worker.try_recv().expect("manual connection");
    assert!(matches!(work, Work::Connect));
    view.update(cx, |model, cx| {
        model.receive((server, generation, failed()), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        probes.try_recv().expect("manual version probe"),
        muxy_client::SshTarget::custom_command(saved).expect("saved command")
    );
}

#[muxy_ui::test]
fn editing_a_custom_command_restarts_only_its_worker_and_keeps_its_projects(
    cx: &mut TestAppContext,
) {
    let mut entry = ServerEntry::new("VM".into(), String::new());
    entry.ssh_command = Some("vm ssh one".into());
    let server = entry.id;
    let (boot, _, remotes) = boot_with(vec![entry]);
    let (view, cx) = launch(boot, cx);
    let first = remotes.borrow_mut().remove(&server).expect("worker");
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        assert!(
            drain_work(&first).is_empty(),
            "a custom command waits for Connect"
        );
        let api = ProjectId::new();
        connect_remote(model, server, vec![], &[(api, "api")], cx);
        assert!(
            drain_work(&first)
                .iter()
                .any(|work| matches!(work, Work::Connect))
        );
        let renamed = ServerFields {
            name: "Renamed VM".into(),
            ..custom("vm ssh one")
        };
        model
            .save_remote_server(Some(server), &renamed, cx)
            .expect("renamed");
        assert!(model.ready(server));
        assert!(drain_work(&first).is_empty());
        model
            .save_remote_server(Some(server), &custom("vm ssh two"), cx)
            .expect("edited");
        assert_eq!(model.state.project_server(api), Some(server));
        assert_eq!(model.connection(server), ConnectionState::Connecting);
        model.receive((server, 1, Update::Connected(vec![])), cx);
        assert_eq!(
            model.connection(server),
            ConnectionState::Connecting,
            "old worker cannot reconnect the new target"
        );
    });
    assert!(
        drain_work(&first)
            .iter()
            .any(|work| matches!(work, Work::Stop))
    );
    let next = remotes.borrow_mut().remove(&server).expect("new worker");
    assert!(
        next.try_iter()
            .any(|(generation, work)| generation == 3 && matches!(work, Work::Connect))
    );
}

#[muxy_ui::test]
fn the_custom_command_form_saves_and_reopens_without_requiring_a_host(cx: &mut TestAppContext) {
    let (boot, _, _) = boot_with(vec![]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.open_server_form(None, cx));
    click(cx, "settings-toggle-server-custom-command");
    cx.simulate_input("vm ssh 'dev box' --");
    click(cx, "server-save");
    let entry = listed(&path).pop().expect("saved command");
    assert_eq!(entry.ssh_command.as_deref(), Some("vm ssh 'dev box' --"));
    assert_eq!(entry.ssh, "");
    view.update(cx, |model, cx| model.open_server_form(Some(entry.id), cx));
    click(cx, "settings-field-server-command");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("vm ssh 'other box' --");
    click(cx, "server-save");
    let edited = listed(&path).pop().expect("edited command");
    assert_eq!(edited.id, entry.id);
    assert_eq!(edited.ssh_command.as_deref(), Some("vm ssh 'other box' --"));
    assert_eq!(edited.ssh, "");
}

#[muxy_ui::test]
fn palette_matches_server_menu_and_connect_preserves_a_retry(cx: &mut TestAppContext) {
    use crate::views::menu::Command;
    use crate::views::remote_servers::server_commands;
    use crate::views::server_menu::{Action, single_server_items};

    let id = ServerId::new();
    let (boot, _, _remotes) = boot_with(vec![entry(id, "box")]);
    let (view, cx) = launch(boot, cx);
    let compare = |model: &AppModel, server: &RemoteServer| {
        let menu: Vec<_> = single_server_items(model, server, &[])
            .iter()
            .filter_map(|item| match item.command()? {
                Command::RemoteServers(_, Action::Restart | Action::Stop) => None,
                Command::RemoteServers(_, action) => Some(action.command().0),
                other => panic!("unexpected server command {other:?}"),
            })
            .collect();
        let palette = server_commands(model, server);
        let ids: Vec<_> = palette
            .items("")
            .into_iter()
            .map(|item| item.row_data().expect("server action").id)
            .collect();
        assert_eq!(ids, menu);
        palette
    };
    cx.update(|window, cx| {
        view.update(cx, |model, cx| {
            connect_local(model, cx);
            let failure = Update::ConnectFailed(
                "offline".into(),
                Some(muxy_client::RemoteReason::Unreachable),
            );
            model.receive((id, model.generation(id), failure), cx);
            let mut server = model.remote_servers().remove(0);
            assert_eq!(server.status, ServerStatus::Disconnected);
            let palette = compare(model, &server);
            server.missing = true;
            compare(model, &server);

            model.reconnect_waiting(cx);
            let retry = model.generation(id);
            assert_eq!(model.status_of(id), ServerStatus::Connecting);
            palette.action("connect").expect("connect")(model, window, cx);
            assert_eq!(model.generation(id), retry);
            model.receive((id, retry, Update::Connected(vec![])), cx);
            let mut server = model.remote_servers().remove(0);
            assert_eq!(server.status, ServerStatus::Connected);
            compare(model, &server);
            server.outdated = Some(Outdated {
                running: "1.0.0".into(),
                installed: Some(muxy_desktop_core::remote_servers::Installed {
                    version: "1.0.0".into(),
                    path: "/bin/muxy".into(),
                    managed: true,
                }),
            });
            compare(model, &server);
        });
    });
}
