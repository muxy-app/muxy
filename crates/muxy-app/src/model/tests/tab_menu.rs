use super::*;
use muxy_app_core::TabCloseScope;

fn fixture() -> (AppState, [TabId; 4]) {
    let mut state = state_with_project();
    let ids = std::array::from_fn(|_| state.open_terminal_tab(project_id(&state)).expect("tab"));
    state
        .select_tab(project_id(&state), ids[2])
        .expect("select");
    (state, ids)
}

#[gpui::test]
fn bulk_close_confirms_once_and_cancellation_preserves_every_target(cx: &mut TestAppContext) {
    let (mut state, ids) = fixture();
    for index in [0, 1, 3] {
        let pane = first_project(&state).tabs[index].panes[0].id;
        state
            .set_pane_session(pane, SessionId::new(index as u64 + 10))
            .expect("session");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    for answer in ["Cancel", "Close"] {
        view.update(cx, |model, cx| {
            model.servers.local.connection = ConnectionState::Ready;
            model.close_tabs(ids[2], TabCloseScope::Other, cx);
            let request = model.close_request.as_ref().expect("request");
            let (_, _, session) = request.ending[0];
            model.receive_close_checked(
                model.pending_close.expect("close check"),
                session,
                Ok(Some(muxy_protocol::ForegroundProcess {
                    name: "vim".into(),
                    is_shell: false,
                })),
                cx,
            );
        });
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        view.read_with(cx, |model, _| {
            assert_eq!(
                first_project(&model.state).tabs.len(),
                if answer == "Cancel" { 4 } else { 1 }
            );
            assert_eq!(model.active_tab(), Some(ids[2]));
            assert!(model.close_request.is_none());
        });
    }
}

#[gpui::test]
fn tab_edits_and_bulk_close_roll_back_on_save_failure(cx: &mut TestAppContext) {
    let (state, ids) = fixture();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = cx.add_window_view(|window, cx| AppModel::new(boot, window, cx));
    view.update(cx, |model, cx| {
        let previous = model.state.clone();
        let path = model.path.clone();
        let blocked = path.with_file_name("blocked");
        std::fs::create_dir_all(blocked.parent().expect("parent")).expect("directory");
        std::fs::write(&blocked, "file").expect("blocked");
        model.path = blocked.join("state.json");
        assert!(!model.edit_tab(|state| state.toggle_tab_pin(ids[0]), cx));
        assert_eq!(model.state, previous);
        model.close_tabs(ids[2], TabCloseScope::Other, cx);
        assert_eq!(model.state, previous);
        model.path = path;
    });
}
