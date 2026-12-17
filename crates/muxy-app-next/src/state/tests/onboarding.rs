use super::{
    input::{shortcut, tap},
    *,
};
use crate::{
    state::onboarding::Step::{self, *},
    test_support::Headless,
};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, Mods};

fn window(show: bool) -> Headless {
    let mut fake = stub_boot(terminal().0);
    fake.boot.show_onboarding = show;
    fake.boot.settings.appearance.onboarding_completed = !show;
    let mut h = Harness::new(fake).into_headless((1000., 620.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    h
}
fn step(h: &Headless) -> Option<Step> {
    h.rt.state.model.tour.as_ref().map(|t| t.step)
}
fn click(h: &mut Headless, key: &str) {
    h.frame(Duration::from_secs(1));
    h.click(key);
    h.frame(Duration::ZERO);
}
#[test]
fn launch_skip_and_replay_preserve_the_active_terminal() {
    let mut h = window(true);
    let pane = active(&h.rt.state.model.state);
    assert_eq!(step(&h), Some(Welcome));
    h.rt.pointer_down(5., 40.);
    h.rt.pointer_up(5., 40.);
    tap(&mut h, Key::Command('t'), shortcut(Id::NewTab));
    assert_eq!(pane, active(&h.rt.state.model.state));
    click(&mut h, "onboarding-next");
    let (skip, top) = h.rt.find("onboarding-skip").expect("skip");
    for (x, y, drag) in [
        (25., 240., true),
        (200., 300., true),
        (700., 42., true),
        (skip, top, false),
    ] {
        h.rt.pointer_down(x, y);
        h.frame(Duration::from_millis(32));
        h.rt.pointer_move(x + 20., y);
        assert_eq!(
            h.rt.take_titlebar_action(),
            drag.then_some(rune::TitlebarAction::Drag)
        );
        h.rt.pointer_up(x + 20., y + 40.);
    }
    assert_eq!(step(&h), Some(Server));
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let completed = || {
        muxy_app_core::settings::Appearance::load(&path)
            .expect("profile")
            .onboarding_completed
    };
    assert!(!completed());
    click(&mut h, "onboarding-skip");
    assert!(completed() && step(&h).is_none());
    assert_eq!(
        h.rt.state.model.windows[&Win::Main].focused_pane(),
        Some(pane)
    );
    let mut h = window(false);
    assert_eq!(step(&h), None);
    command_palette::run(&mut h, "onboarding");
    assert_eq!(step(&h), Some(Welcome));
    tap(&mut h, Key::Escape, Mods::NONE);
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    click(&mut h, "settings-welcome-tour");
    assert_eq!(step(&h), Some(Welcome));
    click(&mut h, "onboarding-dot-8");
    tap(&mut h, Key::Right, Mods::NONE);
    assert_eq!(step(&h), Some(Shortcuts));
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(step(&h), None);
}
#[test]
fn closing_the_project_picker_restores_tour_keys() {
    let mut h = window(true);
    for key in [Key::Right, Key::Right, Key::Left, Key::Enter] {
        tap(&mut h, key, Mods::NONE);
    }
    assert_eq!(step(&h), Some(Projects));
    click(&mut h, "onboarding-add-project");
    assert!(h.rt.active_key_context().has_tag("Picker"));
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("Onboarding"));
    tap(&mut h, Key::Left, Mods::NONE);
    assert_eq!(step(&h), Some(Server));
}

#[test]
fn setup_only_enables_consented_offers_and_continues_after_failure() {
    use crate::state::{
        onboarding::{Action::*, offers::Reply},
        update,
    };
    let mut h = Harness::new(stub_boot(empty()));
    let registry = &mut h.desktop.model.extensions;
    for name in ["files", "git"] {
        let dir = registry.directory().join(name);
        std::fs::create_dir_all(&dir).expect("folder");
        let manifest = serde_json::json!({"name":name,"version":"2.0.0","muxy":{"permissions":["panels:write"]}});
        std::fs::write(dir.join("package.json"), manifest.to_string()).expect("fixture");
    }
    registry.reload();
    h.send(Msg::Tour(Open));
    h.send(Msg::Tour(Go(Extensions)));
    let s = &mut h.desktop.model;
    assert_eq!(s.extensions.active().count(), 0);
    update(s, Msg::Tour(Install));
    h.send(Msg::Tour(Finish));
    h.send(Msg::Offer(Reply::Installed(1, Ok(()))));
    assert_eq!(h.desktop.model.extensions.active().count(), 0);
    h.send(Msg::Offer(Reply::Installed(0, Err("failed".into()))));
    assert!(h.desktop.model.extensions.enabled("git").is_some());
    assert!(h.desktop.model.problems.error.is_some() && h.desktop.model.problems.notice.is_none());
    h.desktop
        .model
        .extensions
        .set_enabled("git", false)
        .expect("disable");
    h.send(Msg::Tour(Open));
    h.send(Msg::Tour(Go(Extensions)));
    h.send(Msg::Tour(Toggle(1)));
    h.send(Msg::Tour(Install));
    assert!(h.desktop.model.extensions.enabled("files").is_some());
    assert!(h.desktop.model.extensions.enabled("git").is_none());
}

use crate::state::onboarding::Action;
use muxy_protocol::{
    DeviceId, DeviceKind, ListenerStatus, PairedDevice, PairingInvite, PairingOffer,
    RemoteAccessSettings, RemoteAccessState,
};

fn access(h: &mut Harness, enabled: bool, devices: u128) {
    h.local(Update::RemoteAccess(Ok(clients(enabled, devices))));
}

fn clients(enabled: bool, devices: u128) -> RemoteAccessState {
    let settings = RemoteAccessSettings {
        enabled,
        port: 7419,
    };
    let status = if enabled {
        ListenerStatus::Listening
    } else {
        ListenerStatus::Disabled
    };
    let devices = (1..=devices)
        .map(|id| PairedDevice {
            id: DeviceId::from_u128(id),
            name: id.to_string(),
            paired_at: 1,
            last_seen: None,
            connected: true,
            kind: DeviceKind::Phone,
            push: None,
        })
        .collect();
    RemoteAccessState {
        revision: 1,
        settings,
        status,
        devices,
        pairing_expires_at: None,
        push_notifications: true,
        push_kept_until: None,
    }
}

fn pairing(enabled: bool) -> Harness {
    let mut h = ready(empty(), &[]);
    h.send(Msg::Tour(Action::Open));
    h.send(Msg::Tour(Action::Go(Mobile)));
    access(&mut h, enabled, 1);
    assert!(!sent!(h, Work::WriteRemoteAccess(_) | Work::StartPairing));
    h.send(Msg::Tour(Action::Pair));
    if !enabled {
        assert!(sent!(h,Work::WriteRemoteAccess(a) if a.enabled));
    }
    h
}
fn code(h: &mut Harness) {
    h.local(offer());
}

fn offer() -> Update {
    let invite = PairingInvite {
        hosts: vec!["192.168.1.1".into()],
        port: 7419,
        fingerprint: [1; 32],
        secret: [2; 16],
    };
    Update::Pairing(Ok(PairingOffer {
        invite,
        expires_at: 4_000_000_000,
    }))
}
#[test]
fn withdraws_pending_or_shown_code_before_reverting_only_its_own_access() {
    for enabled in [true, false] {
        for late in [true, false] {
            let mut h = pairing(enabled);
            if !enabled {
                access(&mut h, true, 1);
            }
            assert!(sent!(h, Work::StartPairing));
            if !late {
                code(&mut h);
            }
            h.send(Msg::Tour(Action::Go(Shortcuts)));
            if late {
                code(&mut h);
            }
            assert!(sent!(h, Work::CancelPairing));
            access(&mut h, true, 1);
            assert_eq!(sent!(h,Work::WriteRemoteAccess(a) if !a.enabled), !enabled);
        }
    }
}
#[test]
fn quit_reverts_inflight_enable_but_keeps_access_for_new_devices() {
    for enabled in [false, true] {
        let mut h = pairing(enabled);
        h.session(SessionCmd::Quit);
        assert_eq!(sent!(h,Work::WriteRemoteAccess(a) if !a.enabled), !enabled);
    }
    let mut h = pairing(false);
    access(&mut h, true, 1);
    code(&mut h);
    h.event(LOCAL, ClientEvent::RemoteAccessChanged { revision: 2 });
    access(&mut h, true, 2);
    h.send(Msg::Tour(Action::Finish));
    h.session(SessionCmd::Quit);
    assert!(!sent!(h, Work::WriteRemoteAccess(_)));
}
#[test]
fn access_cleanup_survives_disconnect_and_refusal() {
    let mut h = pairing(false);
    h.event(LOCAL, ClientEvent::Disconnected);
    h.send(Msg::Tour(Action::Finish));
    h.identify(vec![]);
    assert!(sent!(h, Work::ReadRemoteAccess));
    access(&mut h, true, 1);
    assert!(sent!(h,Work::WriteRemoteAccess(a) if !a.enabled));
    h.local(Update::RemoteAccess(Err(ClientError::Timeout)));
    assert!(!sent!(h, Work::WriteRemoteAccess(_)));
    h.event(LOCAL, ClientEvent::RemoteAccessChanged { revision: 3 });
    access(&mut h, true, 1);
    assert!(sent!(h,Work::WriteRemoteAccess(a) if !a.enabled));
}

#[test]
fn setup_rejects_stale_or_mismatched_details() {
    use crate::state::{
        Effect,
        onboarding::{Action::*, offers::Reply},
        update,
    };
    let mut h = Harness::new(stub_boot(empty()));
    let s = &mut h.desktop.model;
    for action in [Open, Go(Extensions), Finish, Open, Go(Extensions)] {
        update(s, Msg::Tour(action));
    }
    for (g, name, accepted) in [(1, "files", false), (2, "git", false), (2, "files", true)] {
        let d = serde_json::from_value(serde_json::json!({"name":name})).expect("details");
        update(s, Msg::Offer(Reply::Details(g, 0, Box::new(Ok(d)))));
        let out = update(s, Msg::Tour(Install));
        assert_eq!(
            out.iter().any(|e| matches!(e, Effect::Background(_))),
            accepted
        );
    }
}

#[test]
fn quit_shortcut_preserves_an_unfinished_tour() {
    let mut h = window(true);
    tap(&mut h, Key::Right, Mods::NONE);
    tap(&mut h, Key::Command('q'), shortcut(Id::Quit));
    let model = &h.rt.state.model;
    assert!(matches!(model.quitting, crate::state::Quitting::Preserve));
    assert!(!model.settings.appearance.onboarding_completed);
}

#[test]
fn clients_only_withdraws_uncopied_links_including_late_replies() {
    for (copy, late) in [(true, false), (false, true), (false, false)] {
        let mut h = ready(empty(), &[]);
        let request = |key| Msg::Preference(key, String::new());
        h.send(request("clients"));
        access(&mut h, true, 0);
        h.desktop.model.local_settings.shown = true;
        h.send(request("clients-show"));
        assert!(sent!(h, Work::StartPairing));
        if !late {
            code(&mut h);
        }
        if copy {
            let out = crate::state::update(&mut h.desktop.model, request("clients-copy"));
            assert!(out.iter().any(|e|matches!(e,crate::state::Effect::Copy(v) if PairingInvite::parse_link(v).is_ok())));
        }
        h.desktop.model.local_settings.shown = false;
        h.send(request("clients-leave"));
        if late {
            code(&mut h);
        }
        assert_eq!(sent!(h, Work::CancelPairing), !copy);
        if !copy {
            access(&mut h, true, 0);
        }
        h.event(LOCAL, ClientEvent::RemoteAccessChanged { revision: 2 });
        assert!(!sent!(h, Work::ReadRemoteAccess));
        h.send(request("clients-copy"));
        assert!(sent!(h, Work::ReadRemoteAccess));
        access(&mut h, true, 1);
        assert!(sent!(h, Work::StartPairing));
    }
}

fn reply(h: &mut Headless, update: Update) {
    h.post(Msg::ingress(
        LOCAL,
        h.rt.state.model.servers[&LOCAL].generation,
        update,
    ));
    h.frame(Duration::from_millis(350));
}

fn work(h: &Headless) -> Vec<Work> {
    h.requests.borrow()[&LOCAL]
        .try_iter()
        .map(|(_, w)| w)
        .collect()
}

fn clients_page(a: RemoteAccessState) -> Headless {
    let mut h = ready(terminal().0, &[42]);
    h.local(Update::ServerInfo(
        muxy_protocol::ServerInfo::current(),
        vec![muxy_protocol::Feature::PUSH_NOTIFICATIONS],
    ));
    let mut h = h.into_headless((1400., 1050.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    click(&mut h, "settings-category-Clients");
    reply(
        &mut h,
        Update::ServerSettings(Ok(muxy_protocol::ServerSettingsDoc {
            default_shell: None,
            history_budget_bytes: 0,
            shell_integration: true,
            resume_programs: None,
            resume_allowlist: None,
        })),
    );
    assert!(work(&h).iter().any(|w| matches!(w, Work::ReadRemoteAccess)));
    reply(&mut h, Update::RemoteAccess(Ok(a)));
    h
}

#[test]
fn clients_keeps_a_visible_code_across_split_focus_and_withdraws_it_when_hidden() {
    for search in [true, false] {
        let mut h = clients_page(clients(true, 0));
        click(&mut h, "clients-show");
        assert!(work(&h).iter().any(|w| matches!(w, Work::StartPairing)));
        reply(&mut h, offer());
        if search {
            click(&mut h, "settings-search");
            h.rt.paste("theme");
        } else {
            let pane = active(&h.rt.state.model.state);
            h.post(Msg::Tab(Win::Main, TabCmd::Split(pane, Right)));
            h.frame(Duration::from_millis(350));
            assert_ne!(active(&h.rt.state.model.state), pane);
            assert!(h.rt.state.model.local_settings.link.is_some());
            assert!(!work(&h).iter().any(|w| matches!(w, Work::CancelPairing)));
            h.post(Msg::Tab(Win::Main, TabCmd::New));
        }
        h.frame(Duration::from_millis(350));
        assert!(work(&h).iter().any(|w| matches!(w, Work::CancelPairing)));
        assert!(h.rt.state.model.local_settings.link.is_none());
    }
}

#[test]
fn a_client_refresh_preserves_the_port_draft_and_invalid_ports_never_reach_the_server() {
    let mut h = clients_page(clients(true, 0));
    let draft = |h: &mut Headless, port| {
        click(h, "clients-port");
        tap(h, Key::Command('a'), shortcut(Id::TextInputSelectAll));
        h.rt.paste(port);
        h.frame(Duration::ZERO);
    };
    draft(&mut h, "80");
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(
        !work(&h)
            .iter()
            .any(|w| matches!(w, Work::WriteRemoteAccess(_)))
    );
    assert!(h.rt.find("clients-port-error").is_some());
    draft(&mut h, " 49565 ");
    reply(
        &mut h,
        Update::Event(ClientEvent::RemoteAccessChanged { revision: 2 }),
    );
    assert_eq!(h.rt.state.model.local_settings.busy, Some("clients"));
    reply(&mut h, Update::RemoteAccess(Ok(clients(true, 0))));
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(
        work(&h)
            .iter()
            .any(|w| matches!(w, Work::WriteRemoteAccess(a) if a.port == 49565 && a.enabled))
    );
}

#[test]
fn pausing_and_resetting_phone_notifications_require_separate_consent() {
    let mut a = clients(true, 1);
    let id = a.devices[0].id;
    a.devices[0].push = Some(muxy_protocol::PushStatus::Active);
    let mut h = clients_page(a.clone());
    for key in ["clients-push", &format!("clients-reset-{id}")] {
        for answer in [Key::Escape, Key::Enter] {
            click(&mut h, key);
            assert!(work(&h).is_empty());
            let cancel = answer == Key::Escape;
            tap(&mut h, answer, Mods::NONE);
            let sent = work(&h);
            if cancel {
                assert!(sent.is_empty());
            } else if key == "clients-push" {
                assert!(matches!(
                    sent.as_slice(),
                    [Work::SetPushNotifications(false)]
                ));
                a.push_notifications = false;
                a.devices[0].push = Some(muxy_protocol::PushStatus::Disabled);
                reply(&mut h, Update::RemoteAccess(Ok(a.clone())));
            } else {
                assert!(matches!(sent.as_slice(), [Work::ResetPush(device)] if *device == id));
            }
        }
    }
}
