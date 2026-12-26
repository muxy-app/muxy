use super::*;
use muxy_app_core::TabId;

type Requests = std::sync::mpsc::Receiver<(u64, Work)>;

fn model_with_tab(
    cx: &mut TestAppContext,
) -> (
    Entity<AppModel>,
    &mut VisualTestContext,
    Requests,
    TabId,
    PaneId,
) {
    let mut state = state_with_project();
    let tab = state.open_terminal_tab(project_id(&state)).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    (view, cx, requests, tab, pane)
}

fn title(state: &AppState, tab: TabId) -> Option<String> {
    first_project(state)
        .tabs
        .iter()
        .find(|candidate| candidate.id == tab)
        .and_then(|tab| tab.custom_title.clone())
}

fn rename(model: &mut AppModel, tab: TabId, name: &str, cx: &mut Context<AppModel>) {
    model
        .state
        .set_tab_title(tab, Some(name.into()))
        .expect("title");
    model.save(cx);
}

fn block(model: &mut AppModel, folder: &tempfile::TempDir) -> PathBuf {
    std::mem::replace(&mut model.path, folder.path().to_path_buf())
}

fn attaches(requests: &Requests, pane: PaneId) -> usize {
    drain_work(requests)
        .iter()
        .filter(|work| matches!(work, Work::Attach { pane: sent, .. } if *sent == pane))
        .count()
}

#[muxy_ui::test]
fn a_save_leaves_the_ui_thread_and_writes_the_newest_state(cx: &mut TestAppContext) {
    let (view, cx, _requests, tab, _) = model_with_tab(cx);
    let path = view.update(cx, |model, cx| {
        let before = store::load(&model.path).expect("saved at launch");
        rename(model, tab, "first", cx);
        rename(model, tab, "second", cx);
        assert_eq!(store::load(&model.path).expect("untouched"), before);
        model.path.clone()
    });
    cx.run_until_parked();
    assert_eq!(
        title(&store::load(path).expect("saved"), tab).as_deref(),
        Some("second")
    );
}

#[muxy_ui::test]
fn quitting_with_a_save_in_flight_keeps_the_newest_state(cx: &mut TestAppContext) {
    let (view, cx, _requests, tab, _) = model_with_tab(cx);
    let folder = tempfile::tempdir().expect("folder");
    let path = view.update(cx, |model, cx| {
        rename(model, tab, "queued", cx);
        model
            .state
            .set_tab_title(tab, Some("newest".into()))
            .expect("title");
        let path = block(model, &folder);
        model.quitting = Quitting::Preserve;
        model.receive(local(1, Update::Flushed), cx);
        assert_eq!(
            model.quitting,
            Quitting::Idle,
            "an unsaved state never quits"
        );
        model.path.clone_from(&path);
        model.quitting = Quitting::Preserve;
        model.receive(local(1, Update::Flushed), cx);
        assert_eq!(model.quitting, Quitting::Preserve);
        assert_eq!(
            title(&store::load(&path).expect("saved"), tab).as_deref(),
            Some("newest")
        );
        path
    });
    cx.run_until_parked();
    assert_eq!(
        title(&store::load(path).expect("still saved"), tab).as_deref(),
        Some("newest")
    );
}

#[muxy_ui::test]
fn a_failed_background_save_is_shown_and_loses_no_later_change(cx: &mut TestAppContext) {
    let (view, cx, _requests, tab, pane) = model_with_tab(cx);
    let folder = tempfile::tempdir().expect("folder");
    let path = view.update(cx, |model, cx| {
        let path = block(model, &folder);
        rename(model, tab, "kept", cx);
        path
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        assert!(
            model
                .error
                .as_deref()
                .is_some_and(|error| error.contains("save tabs"))
        );
        assert_eq!(title(&model.state, tab).as_deref(), Some("kept"));
        model.path.clone_from(&path);
        model.state.set_pane_title(pane, "later").expect("title");
        model.save(cx);
    });
    cx.run_until_parked();
    let saved = store::load(path).expect("saved");
    assert_eq!(title(&saved, tab).as_deref(), Some("kept"));
    assert_eq!(
        saved.pane(pane).map(|pane| pane.title.as_str()),
        Some("later")
    );
}

#[muxy_ui::test]
fn a_session_is_created_only_after_its_creation_is_saved(cx: &mut TestAppContext) {
    let (view, cx, requests, _, pane) = model_with_tab(cx);
    let folder = tempfile::tempdir().expect("folder");
    let size = Size { cols: 80, rows: 24 };
    let path = view.update(cx, |model, cx| {
        let path = block(model, &folder);
        model.servers.local.connection = ConnectionState::Ready;
        drain_work(&requests);
        model.start_attach(pane, size, cx);
        path
    });
    cx.run_until_parked();
    assert_eq!(attaches(&requests, pane), 0);
    view.update(cx, |model, cx| {
        assert!(model.error.is_some());
        model.path.clone_from(&path);
        model.save(cx);
        assert_eq!(attaches(&requests, pane), 0);
    });
    cx.run_until_parked();
    assert_eq!(attaches(&requests, pane), 1);
    let saved = store::load(path).expect("saved");
    let directory = first_project(&saved).directory.as_path().into();
    assert!(saved.creation_prepared(pane, &directory));
}

#[muxy_ui::test]
fn a_waiting_session_is_created_once_when_another_save_lands_first(cx: &mut TestAppContext) {
    let (view, cx, requests, tab, pane) = model_with_tab(cx);
    let size = Size { cols: 80, rows: 24 };
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        drain_work(&requests);
        model.start_attach(pane, size, cx);
        assert!(model.edit_tab(|state| state.toggle_tab_pin(tab), cx));
        model.start_attach(pane, size, cx);
        assert_eq!(attaches(&requests, pane), 1);
        let attached = Update::Attached {
            pane,
            session: SessionId::new(80).expect("session"),
            attachment: attachment(),
            created: true,
        };
        model.receive(local(1, attached), cx);
    });
    cx.run_until_parked();
    assert_eq!(attaches(&requests, pane), 0);
}

#[muxy_ui::test]
fn a_session_is_discarded_only_after_its_close_is_saved(cx: &mut TestAppContext) {
    let (view, cx, requests, _, _) = model_with_tab(cx);
    let folder = tempfile::tempdir().expect("folder");
    let session = SessionId::new(81).expect("session");
    let discards = || {
        drain_work(&requests)
            .iter()
            .filter(|work| matches!(work, Work::Discard(sent, _) if *sent == session))
            .count()
    };
    let path = view.update(cx, |model, cx| {
        connect_local(model, cx);
        let path = block(model, &folder);
        model.discard_created(ServerId::local(), session, cx);
        path
    });
    cx.run_until_parked();
    assert_eq!(discards(), 0);
    view.update(cx, |model, cx| {
        model.path.clone_from(&path);
        model.save(cx);
    });
    cx.run_until_parked();
    assert_eq!(discards(), 1);
    assert_eq!(
        store::load(path)
            .expect("saved")
            .pending_discards(ServerId::local()),
        [session]
    );
}

#[muxy_ui::test]
fn a_startup_command_is_not_sent_when_its_removal_cannot_be_saved(cx: &mut TestAppContext) {
    let (view, cx, requests, _, pane) = model_with_tab(cx);
    let folder = tempfile::tempdir().expect("folder");
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model
            .state
            .set_startup_command(pane, "echo once")
            .expect("command");
        let path = block(model, &folder);
        model.receive_attached(
            ServerId::local(),
            pane,
            SessionId::new(82).expect("session"),
            attachment(),
            true,
            cx,
        );
        assert!(
            !drain_work(&requests)
                .iter()
                .any(|work| matches!(work, Work::Input(..)))
        );
        assert_eq!(model.state.startup_command(pane), Some("echo once"));
        model.path = path;
    });
}
