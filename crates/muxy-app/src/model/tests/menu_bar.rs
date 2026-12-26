use super::servers::{connect_remote, entry};
use super::*;
use crate::model::preferences::Change;
use muxy_app_core::settings::Settings;
use muxy_ui::menu_bar::{Action, SimulatedMenuBar};

#[muxy_ui::test]
fn menu_bar_tracks_local_server_status_versions_and_visibility(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (boot, _local_work, _remotes) =
        remote_boot(state_with_project(), vec![entry(remote, "box")]);
    let settings_path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        model.install_menu_bar(menu_bar, actions, cx);
    });
    let initial = simulated.state().expect("menu bar state");
    assert!(initial.visible);
    assert!(initial.show_connect);
    assert!(!initial.can_end_all);
    assert!(
        initial
            .labels
            .app_version
            .contains(env!("CARGO_PKG_VERSION"))
    );
    assert!(initial.labels.server_version.is_none());

    view.update(cx, |model, cx| {
        let local = ServerId::local();
        connect_local(model, cx);
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        let api = ProjectId::new();
        connect_remote(model, remote, vec![], &[(api, "api")], cx);
        model.select_project(api, cx);
        cx.notify();
    });
    cx.run_until_parked();
    let connected = simulated.state().expect("connected state");
    assert!(!connected.show_connect);
    assert!(connected.can_restart);
    assert!(connected.can_stop);
    assert!(connected.can_end_all);
    assert!(
        connected
            .labels
            .server_version
            .as_deref()
            .is_some_and(|version| version.contains(env!("CARGO_PKG_VERSION")))
    );
    assert!(connected.labels.server_status.contains("Local Server"));

    view.update(cx, |model, cx| {
        model.change_preference(Change::MenuBar(false), cx);
    });
    cx.run_until_parked();
    let hidden = simulated.state().expect("hidden state");
    assert!(!hidden.visible);
    let saved = Settings::load(&settings_path).expect("settings");
    assert!(!saved.appearance.menu_bar_visible);
}

#[muxy_ui::test]
fn menu_bar_restarts_local_server_without_confirmation(cx: &mut TestAppContext) {
    let (boot, work) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local = ServerId::local();
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        model.install_menu_bar(menu_bar, actions, cx);
    });
    drain_work(&work);

    simulated.trigger(Action::RestartServer);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(
        drain_work(&work)
            .iter()
            .any(|item| matches!(item, Work::StopServer { restart: true }))
    );
    let restarting = simulated.state().expect("restarting state");
    assert!(!restarting.show_connect);
    assert!(!restarting.can_restart);
    assert!(!restarting.can_stop);
}

#[muxy_ui::test]
fn menu_bar_stops_and_reconnects_local_server_without_confirmation(cx: &mut TestAppContext) {
    let (boot, work) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local = ServerId::local();
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        model.install_menu_bar(menu_bar, actions, cx);
    });
    drain_work(&work);

    simulated.trigger(Action::StopServer);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(
        drain_work(&work)
            .iter()
            .any(|item| matches!(item, Work::StopServer { restart: false }))
    );

    view.update(cx, |model, cx| {
        let generation = model.generation(ServerId::local());
        model.receive(
            local(
                generation,
                Update::ServerStopped {
                    restart: false,
                    result: Ok(()),
                },
            ),
            cx,
        );
        model.receive(
            local(generation, Update::Event(ClientEvent::Disconnected)),
            cx,
        );
    });
    cx.run_until_parked();
    let disconnected = simulated.state().expect("disconnected state");
    assert!(disconnected.show_connect);
    assert!(disconnected.labels.server_version.is_none());

    simulated.trigger(Action::ConnectServer);
    cx.run_until_parked();
    assert!(
        drain_work(&work)
            .iter()
            .any(|item| matches!(item, Work::Connect))
    );
}

#[muxy_ui::test]
fn menu_bar_opens_settings(cx: &mut TestAppContext) {
    let (boot, _work) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local = ServerId::local();
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        model.install_menu_bar(menu_bar, actions, cx);
    });

    simulated.trigger(Action::OpenSettings);
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| model.state.settings_tab().is_some()));
}

#[muxy_ui::test]
fn menu_bar_hide_confirms_and_persists_visibility(cx: &mut TestAppContext) {
    let (boot, _work) = stub_boot(state_with_project());
    let settings_path = boot.state_path.with_file_name("settings.toml");
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local = ServerId::local();
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        model.install_menu_bar(menu_bar, actions, cx);
    });

    simulated.trigger(Action::HideMenuBar);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(!simulated.state().expect("hidden state").visible);
    assert!(!view.read_with(cx, |model, _| model.appearance.menu_bar_visible));
    assert!(
        !Settings::load(&settings_path)
            .expect("settings")
            .appearance
            .menu_bar_visible
    );
}

#[muxy_ui::test]
fn menu_bar_quits_preserving_sessions(cx: &mut TestAppContext) {
    let (boot, work) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local = ServerId::local();
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        model.install_menu_bar(menu_bar, actions, cx);
    });
    drain_work(&work);

    simulated.trigger(Action::Quit);
    cx.run_until_parked();
    assert!(
        drain_work(&work)
            .iter()
            .any(|item| matches!(item, Work::Flush))
    );
    view.read_with(cx, |model, _| {
        assert_eq!(model.quitting, Quitting::Preserve);
    });
    let quitting = simulated.state().expect("quitting state");
    assert!(!quitting.can_quit);
    assert!(!quitting.can_end_all);
}

#[muxy_ui::test]
fn menu_bar_ends_all_sessions_and_quits(cx: &mut TestAppContext) {
    let (boot, work) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let (menu_bar, actions, simulated) = SimulatedMenuBar::start();
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let local = ServerId::local();
        let generation = model.generation(local);
        model.receive(
            (
                local,
                generation,
                Update::ServerInfo(muxy_protocol::ServerInfo::current(), Vec::new()),
            ),
            cx,
        );
        model.install_menu_bar(menu_bar, actions, cx);
    });
    drain_work(&work);

    simulated.trigger(Action::EndAllAndQuit);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    assert!(view.read_with(cx, |model, _| model.quitting == Quitting::Idle));
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| model.quitting == Quitting::Idle));
    assert!(
        !drain_work(&work)
            .iter()
            .any(|item| matches!(item, Work::EndAll(_)))
    );

    simulated.trigger(Action::EndAllAndQuit);
    cx.run_until_parked();
    cx.simulate_prompt_answer("End All Sessions");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| model.quitting == Quitting::EndAll));
    assert!(
        drain_work(&work)
            .iter()
            .any(|item| matches!(item, Work::EndAll(_)))
    );
    let quitting = simulated.state().expect("quitting state");
    assert!(!quitting.can_quit);
    assert!(!quitting.can_end_all);
}
