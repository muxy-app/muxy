use super::*;

fn ports(model: &AppModel, server: ServerId) -> Vec<u16> {
    model
        .server_forwards(server)
        .into_iter()
        .map(|forward| forward.port)
        .collect()
}

#[muxy_ui::test]
fn a_servers_saved_forwards_are_restored_when_the_app_starts(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let saved = ServerEntry {
        forwards: vec![3000, 5173],
        ..entry(server, "devbox")
    };
    let (boot, _, _) = boot_with(vec![saved]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, _| {
        assert_eq!(ports(model, server), [3000, 5173]);
        assert!(
            model
                .server_forwards(server)
                .iter()
                .all(|forward| forward.local_port.is_none()),
            "nothing listens locally before the server connects"
        );
        assert_ne!(
            model.connection(server),
            ConnectionState::Disconnected,
            "a saved server connects at start, which restores its forwards"
        );
    });
}

#[muxy_ui::test]
fn saved_forwards_do_not_run_a_custom_command_at_launch(cx: &mut TestAppContext) {
    let mut saved = ServerEntry::new("devbox".into(), String::new());
    saved.ssh_command = Some("vm ssh box --".into());
    saved.forwards = vec![3000];
    let server = saved.id;
    let (boot, _, remotes) = boot_with(vec![saved]);
    let (view, cx) = launch(boot, cx);
    let worker = remotes.borrow_mut().remove(&server).expect("worker");
    assert!(worker.try_recv().is_err(), "the command waits for you");
    view.update(cx, |model, _| {
        assert_eq!(model.connection(server), ConnectionState::Disconnected);
        assert_eq!(ports(model, server), [3000]);
    });
}

#[muxy_ui::test]
fn forwards_are_added_and_removed_in_settings_and_the_runtime(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let (boot, _, _) = boot_with(vec![entry(server, "devbox")]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.add_server_forward(server, 3000, cx).expect("added");
        model.add_server_forward(server, 8080, cx).expect("added");
        assert_eq!(ports(model, server), [3000, 8080]);
        assert_eq!(listed(&path)[0].forwards, [3000, 8080]);

        assert!(model.add_server_forward(server, 3000, cx).is_err());
        assert!(
            model
                .add_server_forward(ServerId::local(), 3000, cx)
                .is_err()
        );
        assert_eq!(listed(&path)[0].forwards, [3000, 8080]);

        model.remove_server_forward(server, 3000, cx);
        assert_eq!(ports(model, server), [8080]);
        assert_eq!(listed(&path)[0].forwards, [8080]);
    });
}

#[muxy_ui::test]
fn editing_a_server_keeps_its_forwards(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let saved = ServerEntry {
        forwards: vec![3000],
        ..entry(server, "devbox")
    };
    let (boot, _, _) = boot_with(vec![saved]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let edited = form("renamed", "devbox.example.com");
        model
            .save_remote_server(Some(server), &edited, cx)
            .expect("saved");
        assert_eq!(listed(&path)[0].name, "renamed");
        assert_eq!(listed(&path)[0].forwards, [3000]);
        assert_eq!(ports(model, server), [3000]);
    });
}

#[muxy_ui::test]
fn forwarding_on_a_password_server_leaves_its_password_prompt_open(cx: &mut TestAppContext) {
    let server = ServerId::new();
    let mut saved = entry(server, "devbox");
    saved.password_login = true;
    let (boot, _, _) = boot_with(vec![saved]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, window, cx| {
        model.open_forward_editor(server, runtime::point(px(0.), px(0.)), window, cx);
    });
    cx.run_until_parked();
    cx.simulate_input("3000");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |model, _| {
        assert_eq!(listed(&path)[0].forwards, [3000]);
        assert!(matches!(model.overlay, Some(Overlay::Password(_))));
    });
}

#[test]
fn a_port_is_a_number_from_one_to_65535() {
    use crate::model::forwards::parse_port;
    assert_eq!(parse_port(" 3000 "), Ok(3000));
    assert_eq!(parse_port("65535"), Ok(65535));
    for text in ["", "0", "65536", "-1", "http", "30 00"] {
        assert!(parse_port(text).is_err(), "{text:?}");
    }
}
