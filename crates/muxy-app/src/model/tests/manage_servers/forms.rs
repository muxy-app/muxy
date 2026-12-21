use super::*;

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
                Err(tr!("Enter the password for the new address.").to_string())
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
