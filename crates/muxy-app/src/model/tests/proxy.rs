use super::*;
use muxy_app_core::Direction;
use muxy_app_core::settings::ProxySettings;
use muxy_protocol::Feature;

const TMP: &str = if cfg!(windows) { r"C:\tmp" } else { "/tmp" };

fn proxy(global: bool) -> ProxySettings {
    ProxySettings {
        host: "127.0.0.1".into(),
        port: 8080,
        global,
        ..ProxySettings::default()
    }
}

fn connect(model: &mut AppModel, features: Vec<Feature>, cx: &mut Context<AppModel>) {
    model.servers.local.connection = ConnectionState::Ready;
    model.receive(
        local(
            1,
            Update::ServerInfo(muxy_protocol::ServerInfo::current(), features),
        ),
        cx,
    );
}

fn attach_new(model: &mut AppModel, pane: PaneId, session: u64, cx: &mut Context<AppModel>) {
    let attachment = attachment_on(u32::try_from(session).expect("channel"));
    model.receive(
        local(
            1,
            Update::Attached {
                pane,
                session: SessionId::new(session).expect("session"),
                attachment,
                created: false,
            },
        ),
        cx,
    );
}

fn new_terminals(
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
) -> Vec<(PaneId, BTreeMap<String, String>)> {
    requests
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::Attach {
                pane,
                session: None,
                environment,
                ..
            } => Some((pane, environment)),
            _ => None,
        })
        .collect()
}

#[muxy_ui::test]
fn applying_and_removing_the_proxy_restarts_the_terminal_in_its_place(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let first = first_project(&state).tabs[0].panes[0].id;
    let second = state.split_pane(first, Direction::Right).expect("split");
    for (pane, session) in [(first, 100), (second, 101)] {
        state
            .set_pane_session(pane, SessionId::new(session))
            .expect("session");
    }
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect(model, vec![Feature::SESSION_ENVIRONMENT], cx);
        attach(model, first, attachment_on(100), cx);
        attach(model, second, attachment_on(101), cx);
        assert!(!model.can_restart_terminal(second, true));
        model.set_proxy(Some(proxy(false)), cx).expect("saved");
        assert!(model.can_restart_terminal(second, true));
        let _ = requests.try_iter().count();

        model.restart_terminal(second, true, cx);
        acknowledge_close(model, cx);
        model.finish_saves(cx);

        let tab = &first_project(&model.state).tabs[0];
        let restarted = tab.panes[1].id;
        assert_ne!(restarted, second);
        assert!(tab.panes[1].proxy);
        assert!(tab.uses_proxy());
        assert_eq!(tab.layout.leaves(), [first, restarted]);
        assert_eq!(model.active_pane(), Some(restarted));
        assert_eq!(
            model.state.pending_discards(ServerId::local()),
            [SessionId::new(101).expect("session")]
        );
        let created = new_terminals(&requests);
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].0, restarted);
        assert_eq!(created[0].1["http_proxy"], "http://127.0.0.1:8080");
        assert!(
            first_project(&store::load(&model.path).expect("saved")).tabs[0].panes[1].proxy,
            "the flag is saved with the layout"
        );

        attach_new(model, restarted, 102, cx);
        model.restart_terminal(restarted, false, cx);
        acknowledge_close(model, cx);
        model.finish_saves(cx);
        let tab = &first_project(&model.state).tabs[0];
        assert!(!tab.panes[1].proxy);
        assert!(!tab.uses_proxy());
        let created = new_terminals(&requests);
        assert_eq!(created.len(), 1);
        assert!(created[0].1.is_empty());
    });
}

#[muxy_ui::test]
fn a_whole_app_proxy_reaches_new_terminals_and_their_splits(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect(model, vec![Feature::SESSION_ENVIRONMENT], cx);
        model.set_proxy(Some(proxy(true)), cx).expect("saved");
        let _ = requests.try_iter().count();
        model.new_tab(cx);
        let pane = first_project(&model.state).tabs[0].panes[0].id;
        model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        assert!(first_project(&model.state).tabs[0].uses_proxy());
        let created = new_terminals(&requests);
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].1["all_proxy"], "http://127.0.0.1:8080");
        assert_eq!(created[0].1["no_proxy"], "");
        assert_eq!(created[0].1["NO_PROXY"], "");

        model.set_proxy(Some(proxy(false)), cx).expect("saved");
        attach_new(model, pane, 100, cx);
        model.split_pane(Direction::Right, cx);
        model.finish_saves(cx);
        let split = new_terminals(&requests);
        assert_eq!(split.len(), 1);
        assert_eq!(split[0].1["http_proxy"], "http://127.0.0.1:8080");
    });
}

#[muxy_ui::test]
fn servers_that_cannot_take_an_environment_get_no_proxy(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect(model, Vec::new(), cx);
        model.set_proxy(Some(proxy(true)), cx).expect("saved");
        let _ = requests.try_iter().count();
        model.new_tab(cx);
        let pane = first_project(&model.state).tabs[0].panes[0].id;
        model.start_attach(pane, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        assert!(!first_project(&model.state).tabs[0].uses_proxy());
        let created = new_terminals(&requests);
        assert_eq!(created.len(), 1);
        assert!(created[0].1.is_empty());
        attach_new(model, pane, 100, cx);
        assert!(!model.can_restart_terminal(pane, true));
        assert!(model.can_restart_terminal(pane, false));
    });
}

#[muxy_ui::test]
fn the_proxy_is_saved_privately_and_removed(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let path = model.path.with_file_name("proxy.toml");
        model.set_proxy(Some(proxy(true)), cx).expect("saved");
        assert_eq!(ProxySettings::load(&path).expect("load"), Some(proxy(true)));
        assert!(model.proxy.global());
        model.set_proxy(None, cx).expect("removed");
        assert!(!path.exists());
        assert!(model.proxy.settings.is_none());
        assert!(
            model
                .set_proxy(
                    Some(ProxySettings {
                        port: 0,
                        ..proxy(true)
                    }),
                    cx
                )
                .is_err()
        );
        assert!(model.proxy.settings.is_none());
    });
}

#[muxy_ui::test]
fn a_pinned_tab_with_one_terminal_can_restart_with_the_proxy(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let tab = state.open_terminal_tab(project_id(&state)).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(pane, SessionId::new(100))
        .expect("session");
    state.toggle_tab_pin(tab).expect("pin");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect(model, Vec::new(), cx);
        assert!(model.proxy_needs_newer_server());
        connect(model, vec![Feature::SESSION_ENVIRONMENT], cx);
        assert!(!model.proxy_needs_newer_server());
        attach(model, pane, attachment_on(100), cx);
        model.set_proxy(Some(proxy(false)), cx).expect("saved");
        let _ = requests.try_iter().count();
        model.restart_terminal(pane, true, cx);
        acknowledge_close(model, cx);
        model.finish_saves(cx);
        let tab = &first_project(&model.state).tabs[0];
        assert!(tab.pinned);
        assert_ne!(tab.panes[0].id, pane);
        assert!(tab.uses_proxy());
        assert_eq!(new_terminals(&requests).len(), 1);
    });
}

fn new_terminal(
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    expected: PaneId,
) -> (PathBuf, BTreeMap<String, String>) {
    requests
        .try_iter()
        .find_map(|(_, work)| match work {
            Work::Attach {
                pane,
                session: None,
                directory,
                environment,
                ..
            } if pane == expected => Some((directory, environment)),
            _ => None,
        })
        .expect("creation request")
}

#[muxy_ui::test]
fn a_split_made_while_disconnected_keeps_its_folder_and_proxy_after_a_restart(
    cx: &mut TestAppContext,
) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let source = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(source, SessionId::new(100))
        .expect("session");
    state.set_pane_proxy(source, true).expect("proxy");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.panes.new_pane_directory = muxy_app_core::settings::NewPaneDirectory::Current;
    let (view, cx) = launch(boot, cx);
    let (saved, new) = view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let mut data = attachment();
        data.directory = muxy_protocol::ServerPath::from(TMP);
        attach(model, source, data, cx);
        model.servers.local.connection = ConnectionState::Disconnected;
        model.split_pane(Direction::Right, cx);
        let new = model.active_pane().expect("split");
        assert_ne!(new, source);
        (store::load(&model.path).expect("saved"), new)
    });
    assert_eq!(saved.starting_proxy(new), Some(true));

    let (boot, requests) = stub_boot(saved);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect(model, vec![Feature::SESSION_ENVIRONMENT], cx);
        model.set_proxy(Some(proxy(false)), cx).expect("saved");
        let _ = requests.try_iter().count();
        model.start_attach(new, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        let (directory, environment) = new_terminal(&requests, new);
        assert_eq!(directory, PathBuf::from(TMP));
        assert_eq!(environment["http_proxy"], "http://127.0.0.1:8080");
        assert!(model.pane_uses_proxy(new));
    });
}

#[muxy_ui::test]
fn remove_proxy_outlasts_a_restart_while_the_whole_app_proxy_is_on(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(pane, SessionId::new(100))
        .expect("session");
    state.set_pane_proxy(pane, true).expect("proxy");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let (saved, restarted) = view.update(cx, |model, cx| {
        connect(model, vec![Feature::SESSION_ENVIRONMENT], cx);
        attach(model, pane, attachment_on(100), cx);
        model.set_proxy(Some(proxy(true)), cx).expect("saved");
        model.restart_terminal(pane, false, cx);
        acknowledge_close(model, cx);
        let restarted = first_project(&model.state).tabs[0].panes[0].id;
        assert_ne!(restarted, pane);
        let saved = store::load(&model.path).expect("saved");
        attach_new(model, restarted, 101, cx);
        assert_eq!(model.state.starting_proxy(restarted), None);
        (saved, restarted)
    });
    assert_eq!(saved.starting_proxy(restarted), Some(false));

    let (boot, requests) = stub_boot(saved);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect(model, vec![Feature::SESSION_ENVIRONMENT], cx);
        model.set_proxy(Some(proxy(true)), cx).expect("saved");
        let _ = requests.try_iter().count();
        model.start_attach(restarted, Size { cols: 80, rows: 24 }, cx);
        model.finish_saves(cx);
        let (_, environment) = new_terminal(&requests, restarted);
        assert!(environment.is_empty());
        assert!(!model.pane_uses_proxy(restarted));
    });
}

#[muxy_ui::test]
fn removing_the_proxy_asks_first_and_cancel_keeps_the_form_open(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.set_proxy(Some(proxy(false)), cx).expect("saved");
    });
    view.update_in(cx, AppModel::open_proxy_popover);
    click(cx, "proxy-remove");
    assert_eq!(
        cx.pending_prompt().map(|(title, _)| title),
        Some("Remove the Proxy?".to_owned())
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.proxy.settings.is_some());
        assert!(matches!(model.overlay, Some(Overlay::Proxy(_))));
    });
    click(cx, "proxy-remove");
    cx.simulate_prompt_answer("Remove Proxy");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(model.proxy.settings.is_none());
        assert!(model.overlay.is_none());
    });
}
