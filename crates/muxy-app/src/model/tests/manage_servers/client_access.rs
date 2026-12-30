use muxy_protocol::{
    ListenerStatus, PairedDevice, PairingInvite, PairingOffer, RemoteAccessSettings,
    RemoteAccessState,
};

use super::*;

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs()
}

fn access(enabled: bool, pairing: Option<u64>, devices: Vec<PairedDevice>) -> RemoteAccessState {
    RemoteAccessState {
        revision: 1,
        settings: RemoteAccessSettings {
            enabled,
            port: 7419,
        },
        status: if enabled {
            ListenerStatus::Listening
        } else {
            ListenerStatus::Disabled
        },
        pairing_expires_at: pairing,
        devices,
        push_notifications: true,
        push_kept_until: None,
    }
}

fn offer(expires_at: u64) -> PairingOffer {
    PairingOffer {
        invite: PairingInvite {
            hosts: vec!["192.168.1.5".into()],
            port: 7419,
            fingerprint: [1; 32],
            secret: [2; 16],
        },
        expires_at,
    }
}

fn servers_tab(
    cx: &mut TestAppContext,
    state: RemoteAccessState,
) -> (
    Entity<AppModel>,
    &mut VisualTestContext,
    std::sync::mpsc::Receiver<(u64, Work)>,
) {
    let (boot, requests, _) = remote_boot(AppState::bootstrap().expect("state"), Vec::new());
    let (view, cx) = launch(boot, cx);
    view.update(cx, connect_local);
    drain_work(&requests);
    cx.update(|window, cx| {
        view.update(cx, |model, cx| model.show_clients_settings(window, cx));
    });
    cx.run_until_parked();
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess)),
        "opening the page reads device access"
    );
    view.update(cx, |model, cx| model.receive_remote_access(Ok(state), cx));
    cx.run_until_parked();
    (view, cx, requests)
}

fn close_servers_tab(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    view.update(cx, |model, cx| {
        let (_, tab) = model.state.settings_tab().expect("settings tab");
        model.close_tab(tab, cx);
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn the_page_shows_access_and_its_port(cx: &mut TestAppContext) {
    let (view, cx, _) = servers_tab(cx, access(true, None, Vec::new()));
    view.read_with(cx, |model, cx| {
        assert_eq!(
            model
                .servers_page
                .port_input()
                .map(|input| input.read(cx).text().to_owned()),
            Some("7419".into())
        );
    });
    for selector in ["clients-tab", "clients-access-row", "clients-status"] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "{selector} is on screen"
        );
    }
}

#[muxy_ui::test]
fn the_page_pairs_only_once_clients_are_allowed(cx: &mut TestAppContext) {
    let (view, cx, _) = servers_tab(cx, access(false, None, Vec::new()));
    assert!(cx.debug_bounds("clients-access-row").is_some());
    for selector in [
        "clients-status-row",
        "clients-pair-row",
        "clients-paired-row",
    ] {
        assert!(
            cx.debug_bounds(selector).is_none(),
            "{selector} waits until clients are allowed"
        );
    }
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    cx.run_until_parked();
    for selector in [
        "clients-status-row",
        "clients-pair-row",
        "clients-paired-row",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "{selector} is on screen"
        );
    }
}

#[muxy_ui::test]
fn access_and_port_changes_go_to_the_server_or_say_why_not(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(false, None, Vec::new()));
    type_port(&view, cx, "80");
    view.update(cx, AppModel::commit_client_port);
    view.read_with(cx, |model, _| {
        assert!(model.client_access().port_error.is_some());
    });
    assert!(
        drain_work(&requests).is_empty(),
        "an invalid port isn't sent"
    );
    view.update(cx, |model, cx| model.switch_client_access(true, cx));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings {
            enabled: true,
            port: 7419
        })
    )));
    view.read_with(cx, |model, _| {
        assert!(model.client_access().error.is_none());
        assert!(model.client_access().port_error.is_none());
    });
}

fn answer_read(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    state: RemoteAccessState,
) {
    assert!(
        drain_work(requests)
            .iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess)),
        "a port is saved onto the server's current settings"
    );
    view.update(cx, |model, cx| model.receive_remote_access(Ok(state), cx));
}

fn type_port(view: &Entity<AppModel>, cx: &mut VisualTestContext, port: &str) {
    let input = view.read_with(cx, |model, _| {
        model
            .servers_page
            .port_input()
            .cloned()
            .expect("port field")
    });
    input.update(cx, |input, cx| {
        input.select_all_text(cx);
        input.replace_selection(port, cx);
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn a_typed_port_is_saved_on_leaving_the_field_and_the_switch_keeps_it(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let input = view.read_with(cx, |model, _| {
        model
            .servers_page
            .port_input()
            .cloned()
            .expect("port field")
    });
    cx.update(|window, cx| window.focus(&runtime::Focusable::focus_handle(input.read(cx), cx), cx));
    cx.run_until_parked();
    type_port(&view, cx, "7420");
    cx.update(Window::blur);
    cx.run_until_parked();
    answer_read(&view, cx, &requests, access(true, None, Vec::new()));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings {
            enabled: true,
            port: 7420
        })
    )));
    view.update(cx, |model, cx| model.switch_client_access(false, cx));
    assert!(
        drain_work(&requests).is_empty(),
        "the switch waits for the port to be saved"
    );
    let mut saved = access(true, None, Vec::new());
    saved.settings.port = 7420;
    view.update(cx, |model, cx| model.receive_remote_access(Ok(saved), cx));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings {
            enabled: false,
            port: 7420
        })
    )));
}

fn phone_with_push(push: muxy_protocol::PushStatus) -> PairedDevice {
    PairedDevice {
        id: muxy_protocol::DeviceId::from_u128(5),
        name: "Phone".into(),
        paired_at: 1,
        last_seen: None,
        connected: false,
        kind: muxy_protocol::DeviceKind::Phone,
        push: Some(push),
    }
}

fn with_push(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    view.update(cx, |model, cx| {
        model.servers.local.features = vec![muxy_protocol::Feature::PUSH_NOTIFICATIONS];
        cx.notify();
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn the_push_switch_shows_for_servers_that_have_it_and_goes_to_the_server(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    assert!(cx.debug_bounds("clients-push-row").is_none());
    with_push(&view, cx);
    assert!(cx.debug_bounds("clients-push-row").is_some());
    view.update_in(cx, |model, window, cx| {
        model.set_push_notifications(true, window.window_handle(), cx);
    });
    assert!(drain_work(&requests).is_empty(), "push is already on");
    view.update_in(cx, |model, window, cx| {
        model.set_push_notifications(false, window.window_handle(), cx);
    });
    assert!(
        !cx.has_pending_prompt(),
        "no phone is affected, so nothing to confirm"
    );
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::SetPushNotifications(false)))
    );
    view.update(cx, |model, cx| {
        assert!(model.client_access.busy);
        model.switch_push_notifications(true, cx);
        assert!(model.client_access().error.is_some());
        let mut off = access(true, None, Vec::new());
        off.push_notifications = false;
        model.receive_remote_access(Ok(off), cx);
        assert!(!model.client_access.busy);
    });
}

#[muxy_ui::test]
fn pausing_phones_that_get_notifications_asks_first_and_says_what_is_kept(cx: &mut TestAppContext) {
    let phone = phone_with_push(muxy_protocol::PushStatus::Active);
    let (view, cx, requests) = servers_tab(cx, access(true, None, vec![phone]));
    with_push(&view, cx);
    view.update_in(cx, |model, window, cx| {
        model.set_push_notifications(false, window.window_handle(), cx);
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(drain_work(&requests).is_empty(), "cancelling keeps push on");
    view.update_in(cx, |model, window, cx| {
        model.set_push_notifications(false, window.window_handle(), cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Pause");
    cx.run_until_parked();
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::SetPushNotifications(false)))
    );
    let mut paused = access(
        true,
        None,
        vec![phone_with_push(muxy_protocol::PushStatus::Disabled)],
    );
    paused.push_notifications = false;
    paused.push_kept_until = Some(1_000 + 90 * 86_400);
    assert_eq!(
        crate::views::clients::push_description(&paused, 1_000).to_string(),
        "Off. Nothing is sent to muxy.app. Paused phones resume when you turn this on, for 90 more days."
    );
    view.update(cx, |model, cx| model.receive_remote_access(Ok(paused), cx));
    view.update_in(cx, |model, window, cx| {
        model.set_push_notifications(true, window.window_handle(), cx);
    });
    cx.run_until_parked();
    assert!(
        cx.has_pending_prompt(),
        "turning push on explains the relay first"
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(
        drain_work(&requests).is_empty(),
        "cancelling keeps push off"
    );
    view.update_in(cx, |model, window, cx| {
        model.set_push_notifications(true, window.window_handle(), cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Turn On");
    cx.run_until_parked();
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::SetPushNotifications(true)))
    );
}

#[muxy_ui::test]
fn resetting_a_phones_notifications_asks_and_goes_to_the_server(cx: &mut TestAppContext) {
    let phone = phone_with_push(muxy_protocol::PushStatus::Active);
    let id = phone.id;
    let (view, cx, requests) = servers_tab(cx, access(true, None, vec![phone]));
    with_push(&view, cx);
    view.update_in(cx, |model, window, cx| {
        model.confirm_reset_push(id, window.window_handle(), cx);
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Reset");
    cx.run_until_parked();
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::ResetPush(device) if *device == id))
    );
}

#[muxy_ui::test]
fn device_changes_refresh_only_while_the_page_is_open(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, AppModel::remote_access_changed);
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess))
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    close_servers_tab(&view, cx);
    drain_work(&requests);
    view.update(cx, AppModel::remote_access_changed);
    assert!(
        !drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess))
    );
}

#[muxy_ui::test]
fn a_cancel_during_another_request_still_reaches_the_server(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
        model.read_remote_access(cx);
        assert!(model.client_access.busy);
        model.cancel_pairing(cx);
        assert!(model.client_access.pairing.is_none());
    });
    assert!(
        drain_work(&requests)
            .iter()
            .all(|work| !matches!(work, Work::CancelPairing))
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Some(now() + 300), Vec::new())), cx);
    });
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::CancelPairing))
    );
}

#[muxy_ui::test]
fn closing_settings_withdraws_a_code_still_on_screen(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
    });
    assert!(cx.debug_bounds("clients-code").is_some());
    close_servers_tab(&view, cx);
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::CancelPairing))
    );
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_none());
    });
}

#[muxy_ui::test]
fn asking_for_a_code_during_a_refresh_shows_it_once_the_refresh_ends(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.read_remote_access(cx);
        model.show_pairing_code(cx);
    });
    let sent = drain_work(&requests);
    assert!(
        sent.iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess))
    );
    assert!(!sent.iter().any(|work| matches!(work, Work::StartPairing)));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::StartPairing))
    );
}

#[muxy_ui::test]
fn closing_settings_withdraws_a_pending_code(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, AppModel::show_pairing_code);
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::StartPairing))
    );
    close_servers_tab(&view, cx);
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
        assert!(model.client_access.pairing.is_none());
    });
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::CancelPairing))
    );
}

#[muxy_ui::test]
fn leaving_the_page_withdraws_a_shown_code_and_coming_back_reads_access(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
    });
    drain_work(&requests);
    click(cx, "settings-category-Remote Servers");
    assert!(
        cancels_code(&drain_work(&requests)),
        "the code was only shown"
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    drain_work(&requests);
    click(cx, "settings-category-Clients");
    assert!(reads_access(&drain_work(&requests)));
}

#[muxy_ui::test]
fn searching_hides_the_page_and_withdraws_a_shown_code(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
    });
    drain_work(&requests);
    click(cx, "settings-search");
    cx.simulate_input("theme");
    cx.run_until_parked();
    assert!(
        cancels_code(&drain_work(&requests)),
        "the code is off screen"
    );
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_none());
    });
}

#[muxy_ui::test]
fn the_page_reads_access_again_when_its_server_returns(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.receive(
            (
                ServerId::local(),
                1,
                Update::Event(ClientEvent::Disconnected),
            ),
            cx,
        );
    });
    cx.run_until_parked();
    drain_work(&requests);
    view.update(cx, connect_local);
    assert!(
        reads_access(&drain_work(&requests)),
        "the page is still on screen"
    );
}

#[muxy_ui::test]
fn switching_tabs_withdraws_a_shown_code_and_coming_back_reads_access(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let (settings, terminal) = view.update(cx, |model, cx| {
        let (_, settings) = model.state.settings_tab().expect("settings tab");
        let home = project_id(&model.state);
        let terminal = model.state.open_terminal_tab(home).expect("terminal");
        model.select_tab(settings, cx);
        model.receive_pairing(Ok(offer(now() + 300)), cx);
        (settings, terminal)
    });
    cx.run_until_parked();
    drain_work(&requests);
    view.update(cx, |model, cx| model.select_tab(terminal, cx));
    cx.run_until_parked();
    assert!(
        cancels_code(&drain_work(&requests)),
        "the code is off screen"
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    drain_work(&requests);
    view.update(cx, |model, cx| model.select_tab(settings, cx));
    cx.run_until_parked();
    assert!(
        reads_access(&drain_work(&requests)),
        "the list may have changed"
    );
}

#[muxy_ui::test]
fn focusing_a_split_beside_settings_keeps_a_shown_code(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
        let pane = model.active_pane().expect("settings pane");
        model
            .state
            .split_pane(pane, Direction::Right)
            .expect("split");
        assert!(
            !model
                .active_pane()
                .is_some_and(|pane| model.state.is_settings_pane(pane))
        );
        model.sync_clients_page(false, cx);
    });
    cx.run_until_parked();
    assert!(
        !cancels_code(&drain_work(&requests)),
        "the code is still on screen"
    );
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_some());
    });
}

fn window_without_tab(
    cx: &mut TestAppContext,
) -> (
    Entity<AppModel>,
    &mut VisualTestContext,
    std::sync::mpsc::Receiver<(u64, Work)>,
) {
    let (boot, requests, _) = remote_boot(AppState::bootstrap().expect("state"), Vec::new());
    let (view, cx) = launch(boot, cx);
    view.update(cx, connect_local);
    drain_work(&requests);
    (view, cx, requests)
}

fn copy_link(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    view.update(cx, AppModel::copy_pairing_link);
    cx.run_until_parked();
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

fn asks_for_code(work: &[Work]) -> bool {
    work.iter().any(|work| matches!(work, Work::StartPairing))
}

fn reads_access(work: &[Work]) -> bool {
    work.iter()
        .any(|work| matches!(work, Work::ReadRemoteAccess))
}

fn cancels_code(work: &[Work]) -> bool {
    work.iter().any(|work| matches!(work, Work::CancelPairing))
}

#[muxy_ui::test]
fn copying_the_link_uses_the_code_on_screen(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let code = offer(now() + 300);
    view.update(cx, |model, cx| model.receive_pairing(Ok(code.clone()), cx));
    drain_work(&requests);
    copy_link(&view, cx);
    assert_eq!(clipboard(cx), Some(code.invite.to_link()));
    let work = drain_work(&requests);
    assert!(!asks_for_code(&work) && !reads_access(&work), "{work:?}");
    view.read_with(cx, |model, _| {
        assert_eq!(model.notice.as_deref(), Some("Pairing link copied"));
    });
}

#[muxy_ui::test]
fn copying_the_link_away_from_the_page_copies_in_place(cx: &mut TestAppContext) {
    let (view, cx, requests) = window_without_tab(cx);
    copy_link(&view, cx);
    assert!(
        reads_access(&drain_work(&requests)),
        "a code may have changed unseen"
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    assert!(asks_for_code(&drain_work(&requests)));
    let code = offer(now() + 300);
    view.update(cx, |model, cx| model.receive_pairing(Ok(code.clone()), cx));
    cx.run_until_parked();
    assert_eq!(clipboard(cx), Some(code.invite.to_link()));
    view.update(cx, |model, cx| model.sync_clients_page(false, cx));
    view.read_with(cx, |model, _| {
        assert!(model.state.settings_tab().is_none(), "no tab opens");
        assert_eq!(model.notice.as_deref(), Some("Pairing link copied"));
    });
    assert!(
        !cancels_code(&drain_work(&requests)),
        "a copied code stays valid"
    );
}

#[muxy_ui::test]
fn a_copied_code_outlives_the_page_but_a_shown_one_does_not(cx: &mut TestAppContext) {
    for copied in [true, false] {
        let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
        view.update(cx, |model, cx| {
            model.receive_pairing(Ok(offer(now() + 300)), cx);
        });
        if copied {
            copy_link(&view, cx);
        }
        drain_work(&requests);
        close_servers_tab(&view, cx);
        assert_eq!(
            cancels_code(&drain_work(&requests)),
            !copied,
            "copied: {copied}"
        );
    }
}

#[muxy_ui::test]
fn copying_again_replaces_a_code_used_meanwhile(cx: &mut TestAppContext) {
    let (view, cx, requests) = window_without_tab(cx);
    for expires_at in [now() + 300, now() + 301] {
        copy_link(&view, cx);
        assert!(reads_access(&drain_work(&requests)));
        view.update(cx, |model, cx| {
            model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
        });
        assert!(
            asks_for_code(&drain_work(&requests)),
            "the used code isn't copied"
        );
        let code = offer(expires_at);
        view.update(cx, |model, cx| model.receive_pairing(Ok(code.clone()), cx));
        assert_eq!(clipboard(cx), Some(code.invite.to_link()));
    }
}

#[muxy_ui::test]
fn copying_the_link_with_access_off_says_why_not(cx: &mut TestAppContext) {
    let (view, cx, requests) = window_without_tab(cx);
    copy_link(&view, cx);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(false, None, Vec::new())), cx);
    });
    assert!(!asks_for_code(&drain_work(&requests)));
    assert_eq!(clipboard(cx), None);
    view.read_with(cx, |model, _| {
        assert!(model.error.is_some(), "the reason shows as a toast");
        assert!(model.state.settings_tab().is_none());
    });
}

#[muxy_ui::test]
fn a_code_cancelled_before_it_arrives_is_not_copied(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    copy_link(&view, cx);
    assert!(asks_for_code(&drain_work(&requests)));
    view.update(cx, AppModel::cancel_pairing);
    view.update(cx, |model, cx| {
        model.receive_pairing(Ok(offer(now() + 300)), cx);
    });
    assert!(cancels_code(&drain_work(&requests)));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    assert!(
        !asks_for_code(&drain_work(&requests)),
        "no new code after cancelling"
    );
    assert_eq!(clipboard(cx), None);
}

#[muxy_ui::test]
fn a_refresh_keeps_a_port_edit_until_it_is_saved(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let input = view.read_with(cx, |model, _| {
        model
            .servers_page
            .port_input()
            .cloned()
            .expect("port field")
    });
    let port = |cx: &mut VisualTestContext| input.read_with(cx, |input, _| input.text().to_owned());
    let reported = |port: u16| {
        let mut state = access(true, None, Vec::new());
        state.settings.port = port;
        state
    };
    input.update(cx, |input, cx| {
        input.select_all_text(cx);
        input.replace_selection("7420", cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(reported(7419)), cx);
    });
    assert_eq!(port(cx), "7420", "a device reconnecting keeps the edit");
    view.update(cx, AppModel::commit_client_port);
    answer_read(&view, cx, &requests, reported(7419));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings { port: 7420, .. })
    )));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(reported(7420)), cx);
    });
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(reported(7421)), cx);
    });
    assert_eq!(
        port(cx),
        "7421",
        "once saved, the field follows the server again"
    );
}

#[muxy_ui::test]
fn tabbing_out_of_a_bad_port_shows_its_error_at_once(cx: &mut TestAppContext) {
    let (view, cx, _) = servers_tab(cx, access(true, None, Vec::new()));
    let input = view.read_with(cx, |model, _| {
        model
            .servers_page
            .port_input()
            .cloned()
            .expect("port field")
    });
    cx.update(|window, cx| window.focus(&runtime::Focusable::focus_handle(input.read(cx), cx), cx));
    cx.run_until_parked();
    type_port(&view, cx, "80");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("clients-port-error").is_some());
}

#[muxy_ui::test]
fn a_port_error_goes_once_the_field_shows_the_saved_port_again(cx: &mut TestAppContext) {
    let (view, cx, _) = servers_tab(cx, access(true, None, Vec::new()));
    type_port(&view, cx, "80");
    view.update(cx, AppModel::commit_client_port);
    view.read_with(cx, |model, _| {
        assert!(model.client_access().port_error.is_some());
    });
    type_port(&view, cx, "7419");
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    view.read_with(cx, |model, _| {
        assert_eq!(model.client_access().port_error, None);
    });
}

#[muxy_ui::test]
fn a_port_the_server_refused_stays_in_the_field_and_can_be_sent_again(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let sent_7420 = |requests: &std::sync::mpsc::Receiver<(u64, Work)>| {
        drain_work(requests).iter().any(|work| {
            matches!(
                work,
                Work::WriteRemoteAccess(RemoteAccessSettings { port: 7420, .. })
            )
        })
    };
    type_port(&view, cx, "7420");
    view.update(cx, AppModel::commit_client_port);
    answer_read(&view, cx, &requests, access(true, None, Vec::new()));
    assert!(sent_7420(&requests));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Err(muxy_client::ClientError::Timeout), cx);
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    let text = view.read_with(cx, |model, cx| {
        model
            .servers_page
            .port_input()
            .map(|input| input.read(cx).text().to_owned())
    });
    assert_eq!(text.as_deref(), Some("7420"));
    view.update(cx, AppModel::commit_client_port);
    answer_read(&view, cx, &requests, access(true, None, Vec::new()));
    assert!(sent_7420(&requests));
}

#[muxy_ui::test]
fn a_port_typed_in_a_detached_settings_window_is_saved_on_leaving_the_field(
    cx: &mut TestAppContext,
) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        let (_, tab) = model.state.settings_tab().expect("settings tab");
        model.move_tab_to_window(tab, None, None, cx);
    });
    cx.run_until_parked();
    let (detached, input) = view.read_with(cx, |model, _| {
        let id = model.state.tab_windows().next().expect("window").2.id;
        (
            model.tab_windows.handle(id).expect("handle"),
            model
                .servers_page
                .port_input()
                .cloned()
                .expect("port field"),
        )
    });
    detached
        .update(cx, |_, window, cx| {
            window.focus(&runtime::Focusable::focus_handle(input.read(cx), cx), cx);
        })
        .expect("detached window");
    cx.run_until_parked();
    type_port(&view, cx, "7420");
    detached
        .update(cx, |_, window, cx| window.blur(cx))
        .expect("detached window");
    cx.run_until_parked();
    answer_read(&view, cx, &requests, access(true, None, Vec::new()));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings { port: 7420, .. })
    )));
}

#[muxy_ui::test]
fn saving_only_the_port_keeps_access_off_when_it_was_switched_off_elsewhere(
    cx: &mut TestAppContext,
) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    type_port(&view, cx, "7420");
    view.update(cx, AppModel::commit_client_port);
    let sent = drain_work(&requests);
    assert!(
        sent.iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess))
    );
    assert!(
        !sent
            .iter()
            .any(|work| matches!(work, Work::WriteRemoteAccess(_)))
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(false, None, Vec::new())), cx);
    });
    let writes: Vec<_> = drain_work(&requests)
        .into_iter()
        .filter_map(|work| match work {
            Work::WriteRemoteAccess(settings) => Some(settings),
            _ => None,
        })
        .collect();
    assert_eq!(
        writes,
        [RemoteAccessSettings {
            enabled: false,
            port: 7420
        }]
    );
}

#[muxy_ui::test]
fn switching_clients_off_ignores_a_port_draft_even_when_it_waited(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let disabled = |requests: &std::sync::mpsc::Receiver<(u64, Work)>| {
        drain_work(requests).iter().any(|work| {
            matches!(
                work,
                Work::WriteRemoteAccess(RemoteAccessSettings {
                    enabled: false,
                    port: 7419
                })
            )
        })
    };
    type_port(&view, cx, "80");
    view.update(cx, |model, cx| model.switch_client_access(false, cx));
    assert!(disabled(&requests));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
        model.read_remote_access(cx);
        model.switch_client_access(false, cx);
    });
    assert!(!disabled(&requests));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    assert!(disabled(&requests));
}

#[muxy_ui::test]
fn revoke_waits_for_a_client_access_request_to_finish(cx: &mut TestAppContext) {
    let phone = PairedDevice {
        id: muxy_protocol::DeviceId::from_u128(5),
        name: "Phone".into(),
        paired_at: 1,
        last_seen: None,
        connected: false,
        kind: muxy_protocol::DeviceKind::Phone,
        push: None,
    };
    let paired = || access(true, None, vec![phone.clone()]);
    let (view, cx, _requests) = servers_tab(cx, paired());
    let row: &'static str = Box::leak(format!("clients-paired-{}", phone.id).into_boxed_str());
    let selector: &'static str =
        Box::leak(format!("settings-button-clients-revoke-{}", phone.id).into_boxed_str());
    let press = |cx: &mut VisualTestContext| {
        redraw(cx);
        let row = cx.debug_bounds(row).expect("client row");
        cx.simulate_mouse_move(row.center(), None, Modifiers::none());
        redraw(cx);
        let bounds = cx.debug_bounds(selector).expect("revoke button");
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
        cx.has_pending_prompt()
    };
    view.update(cx, AppModel::read_remote_access);
    assert!(!press(cx), "a refresh is running");
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(paired()), cx);
    });
    assert!(press(cx));
}

#[muxy_ui::test]
fn a_waiting_switch_off_lost_to_a_disconnect_says_so(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, |model, cx| {
        model.read_remote_access(cx);
        model.switch_client_access(false, cx);
        assert_eq!(model.visible_error(), None);
        model.disconnect(ServerId::local(), cx);
        assert!(model.visible_error().is_some());
    });
    assert!(
        !drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::WriteRemoteAccess(_)))
    );
}

#[muxy_ui::test]
fn switching_off_drops_an_invalid_port_so_clients_can_be_switched_on_again(
    cx: &mut TestAppContext,
) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    type_port(&view, cx, "80");
    view.update(cx, |model, cx| {
        model.switch_client_access(false, cx);
        model.receive_remote_access(Ok(access(false, None, Vec::new())), cx);
    });
    drain_work(&requests);
    view.update(cx, |model, cx| model.switch_client_access(true, cx));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings {
            enabled: true,
            port: 7419
        })
    )));
    view.read_with(cx, |model, _| {
        assert_eq!(model.client_access().port_error, None);
    });
}

#[muxy_ui::test]
fn a_port_save_writes_the_committed_port_and_a_revert_cancels_it(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    let writes = |requests: &std::sync::mpsc::Receiver<(u64, Work)>| {
        drain_work(requests)
            .into_iter()
            .filter_map(|work| match work {
                Work::WriteRemoteAccess(settings) => Some(settings.port),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    type_port(&view, cx, "7420");
    view.update(cx, AppModel::commit_client_port);
    type_port(&view, cx, "9000");
    answer_read(&view, cx, &requests, access(true, None, Vec::new()));
    assert_eq!(writes(&requests), [7420]);
    let mut saved = access(true, None, Vec::new());
    saved.settings.port = 7420;
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(saved.clone()), cx);
        model.commit_client_port(cx);
        model.revert_client_port(cx);
    });
    answer_read(&view, cx, &requests, saved);
    assert_eq!(writes(&requests), [0_u16; 0]);
}

#[muxy_ui::test]
fn a_port_committed_during_a_request_is_refused_and_stays_in_the_field(cx: &mut TestAppContext) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    view.update(cx, AppModel::read_remote_access);
    drain_work(&requests);
    type_port(&view, cx, "7420");
    view.update(cx, AppModel::commit_client_port);
    view.update(cx, |model, cx| {
        assert!(model.client_access().port_error.is_some());
        model.receive_remote_access(Ok(access(true, None, Vec::new())), cx);
    });
    assert!(drain_work(&requests).is_empty(), "nothing waits to be sent");
    let text = view.read_with(cx, |model, cx| {
        model
            .servers_page
            .port_input()
            .map(|input| input.read(cx).text().to_owned())
    });
    assert_eq!(text.as_deref(), Some("7420"));
    view.update(cx, AppModel::commit_client_port);
    answer_read(&view, cx, &requests, access(true, None, Vec::new()));
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings { port: 7420, .. })
    )));
}

fn switch_on_with_hidden_draft(cx: &mut TestAppContext, draft: &str) {
    let (view, cx, requests) = servers_tab(cx, access(true, None, Vec::new()));
    type_port(&view, cx, draft);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(false, None, Vec::new())), cx);
        model.switch_client_access(true, cx);
    });
    assert!(drain_work(&requests).iter().any(|work| matches!(
        work,
        Work::WriteRemoteAccess(RemoteAccessSettings {
            enabled: true,
            port: 7419
        })
    )));
    let text = view.read_with(cx, |model, cx| {
        model
            .servers_page
            .port_input()
            .map(|input| input.read(cx).text().to_owned())
    });
    assert_eq!(text.as_deref(), Some("7419"));
}

#[muxy_ui::test]
fn a_hidden_invalid_port_draft_never_blocks_switching_clients_on(cx: &mut TestAppContext) {
    switch_on_with_hidden_draft(cx, "80");
}

#[muxy_ui::test]
fn a_hidden_valid_port_draft_is_dropped_when_switching_clients_on(cx: &mut TestAppContext) {
    switch_on_with_hidden_draft(cx, "7420");
}
