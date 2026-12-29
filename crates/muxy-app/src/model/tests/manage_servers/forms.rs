use super::*;
use crate::model::{FormError, ServerField};

#[muxy_ui::test]
fn a_changed_known_host_key_is_not_offered_for_trust(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let (mut boot, _, _) = boot_with(vec![]);
    boot.workers = boot
        .workers
        .with_probe(|_| Err("The SSH host key for box changed".into()));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        model.test_remote_server(None, &form("", "box"), cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.trust_test_server(None, &form("", "box"), cx);
        assert_eq!(
            model.server_probe("box"),
            Some(&ConnectionTest::Failed(
                "The SSH host key for box changed".into()
            ))
        );
    });
}

fn password_form(host: &str, password: &str) -> ServerFields {
    ServerFields {
        password_login: true,
        password: password.into(),
        ..form("box", host)
    }
}

#[muxy_ui::test]
fn changed_destination_requires_a_password_on_save(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let (boot, _, _) = boot_with(vec![]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        let id = model
            .save_remote_server(None, &password_form("dev@box", "original"), cx)
            .unwrap();
        let askpass = |model: &AppModel| {
            model
                .servers
                .get(id)
                .unwrap()
                .connection_ssh_target()
                .unwrap()
                .askpass()
                .unwrap()
                .clone()
        };
        let original = askpass(model);
        for host in ["other@box", "dev@other", "ssh://dev@box:2222"] {
            assert_eq!(
                model.save_remote_server(Some(id), &password_form(host, ""), cx),
                Err(FormError::at(
                    ServerField::Password,
                    tr!("Enter the password for the new address.").to_string()
                ))
            );
            assert_eq!(model.settings.server(id).unwrap().ssh, "dev@box");
        }
        model
            .save_remote_server(Some(id), &password_form("other@box", "replacement"), cx)
            .unwrap();
        assert_ne!(original, askpass(model));
        let saved = model.settings.server(id).unwrap();
        assert_eq!(
            model.servers.passwords.password(saved).as_deref(),
            Some("replacement")
        );
        model
            .save_remote_server(Some(id), &form("box", "dev@box"), cx)
            .unwrap();
        assert!(!model.servers.passwords.has(id));
    });
}

#[muxy_ui::test]
fn changed_destination_requires_a_password_on_test(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let (boot, _, _) = boot_with(vec![]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        let id = model
            .save_remote_server(None, &password_form("dev@box", "original"), cx)
            .unwrap();
        for host in ["other@box", "dev@other", "ssh://dev@box:2222"] {
            model.test_remote_server(Some(id), &password_form(host, ""), cx);
            assert_eq!(
                model.server_probe(host),
                Some(&ConnectionTest::Failed(
                    tr!("Enter the password to test logging in with it.").to_string()
                ))
            );
        }
    });
}

#[muxy_ui::test]
fn failed_destination_edit_keeps_the_original_answer(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let (boot, _, _) = boot_with(vec![]);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        let id = model
            .save_remote_server(None, &password_form("dev@box", "original"), cx)
            .unwrap();
        let target = model.servers.get(id).unwrap().target.clone();
        std::fs::write(model.path.with_file_name("settings.toml"), "[").unwrap();
        assert!(
            model
                .save_remote_server(Some(id), &password_form("other@box", "replacement"), cx)
                .is_err()
        );
        let entry = model.settings.server(id).unwrap();
        assert_eq!(
            model.servers.passwords.password(entry).as_deref(),
            Some("original")
        );
        assert_eq!(model.servers.target(entry).ok(), target);
    });
}

#[muxy_ui::test]
fn a_press_outside_closes_an_empty_form_but_keeps_a_typed_one(cx: &mut TestAppContext) {
    let (boot, _, _) = boot_with(vec![]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let outside = |cx: &mut VisualTestContext| {
        let viewport = cx.update(|window, _| window.viewport_size());
        cx.simulate_click(
            runtime::point(px(8.0), viewport.height - px(8.0)),
            Modifiers::none(),
        );
        cx.run_until_parked();
    };
    view.update(cx, |model, cx| model.open_server_form(None, cx));
    cx.run_until_parked();
    outside(cx);
    view.read_with(cx, |model, _| assert!(model.overlay.is_none()));

    view.update(cx, |model, cx| model.open_server_form(None, cx));
    click(cx, "settings-toggle-server-custom-command");
    cx.simulate_input("vm ssh box --");
    outside(cx);
    click(cx, "server-save");
    let entry = listed(&path).pop().expect("saved command");
    assert_eq!(entry.ssh_command.as_deref(), Some("vm ssh box --"));
}

#[muxy_ui::test]
fn a_refused_port_takes_focus_so_typing_replaces_it(cx: &mut TestAppContext) {
    let mut server = ServerEntry::new("box".into(), "dev@box".into());
    server.identity_file = Some("/tmp/key".into());
    let id = server.id;
    let (boot, _, _) = boot_with(vec![server]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(1000.0)));
    view.update(cx, |model, cx| model.open_server_form(Some(id), cx));
    cx.run_until_parked();

    click(cx, "settings-field-server-port");
    cx.simulate_input("xx");
    click(cx, "server-save");
    cx.simulate_input("2222");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(listed(&path)[0].ssh, "ssh://dev@box:2222");
}

#[muxy_ui::test]
fn a_new_server_is_filled_in_from_its_name_and_saved_with_return(cx: &mut TestAppContext) {
    let (boot, _, _) = boot_with(vec![]);
    let path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| model.open_server_form(None, cx));
    cx.run_until_parked();

    cx.simulate_input("Studio");
    cx.simulate_keystrokes("tab tab tab");
    cx.simulate_input("box");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let saved: Vec<_> = listed(&path)
        .into_iter()
        .map(|server| (server.name, server.ssh))
        .collect();
    assert_eq!(saved, [("Studio".into(), "box".into())]);
}

#[muxy_ui::test]
fn a_key_found_late_keeps_the_connection_test_started_before_it(cx: &mut TestAppContext) {
    let (_directory, socket) = short_socket();
    let (mut boot, _, _) = boot_with(vec![]);
    boot.workers = boot
        .workers
        .with_probe(|_| Err("Connection refused".into()));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.passwords.set_socket(socket);
        model.open_server_form(None, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab tab");
    cx.simulate_input("box");
    click(cx, "server-test");

    view.update(cx, |model, cx| {
        let identity = model.server_form_identity().expect("open form");
        model.apply_server_identity(&identity, Some(std::path::Path::new("/keys/found")), cx);
        assert_eq!(identity.read(cx).text(), "/keys/found");
        assert_eq!(
            model.server_probe("box"),
            Some(&ConnectionTest::Failed("Connection refused".into()))
        );
    });
}
