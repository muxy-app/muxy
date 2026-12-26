use super::*;
use crate::views::menu::Command;
use crate::views::workspace::CopySessionId;
use muxy_app_core::{Direction, TabCloseScope};
use muxy_ui::runtime;

fn fixture() -> (AppState, [TabId; 4]) {
    let mut state = state_with_project();
    let ids = std::array::from_fn(|_| state.open_terminal_tab(project_id(&state)).expect("tab"));
    state
        .select_tab(project_id(&state), ids[2])
        .expect("select");
    (state, ids)
}

#[muxy_ui::test]
fn bulk_close_confirms_once_and_cancellation_preserves_every_target(cx: &mut TestAppContext) {
    let (mut state, ids) = fixture();
    for index in [0, 1, 3] {
        let pane = first_project(&state).tabs[index].panes[0].id;
        state
            .set_pane_session(pane, SessionId::new(index as u64 + 10))
            .expect("session");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    for answer in ["Cancel", "Close Tabs"] {
        view.update(cx, |model, cx| {
            model.servers.local.connection = ConnectionState::Ready;
            model.close_tabs(ids[2], TabCloseScope::Other, cx);
            let mut checked = 0;
            while let Some(check) = model.pending_close {
                let request = model.close_request.as_ref().expect("request");
                let (_, _, session) = request.ending[request.checking];
                let process = (checked == 0).then(|| muxy_protocol::ForegroundProcess {
                    name: "vim".into(),
                    is_shell: false,
                });
                model.receive_close_checked(check, session, Ok(process), cx);
                checked += 1;
            }
            assert_eq!(checked, 3);
        });
        cx.run_until_parked();
        let (title, message) = cx.pending_prompt().expect("one question");
        assert_eq!(title, "Close 3 Tabs?");
        assert!(message.contains("\u{201c}vim\u{201d}"), "{message}");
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

#[muxy_ui::test]
fn tab_edits_and_bulk_close_roll_back_on_save_failure(cx: &mut TestAppContext) {
    let (state, ids) = fixture();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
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

fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

fn click_copy_session(cx: &mut VisualTestContext, view: &Entity<AppModel>) -> PaneId {
    let (index, pane) = view.read_with(cx, |model, _| {
        let Some(Overlay::Menu(menu)) = &model.overlay else {
            panic!("menu");
        };
        menu.popup
            .items
            .iter()
            .enumerate()
            .find_map(|(index, item)| match item.command() {
                Some(Command::CopySessionId(pane)) => Some((index, pane)),
                _ => None,
            })
            .expect("Copy Session ID")
    });
    click(cx, format!("menu-item-{index}").leak());
    pane
}

#[muxy_ui::test]
fn copy_session_id_copies_the_terminal_each_place_points_at(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    let split_tab = state.open_terminal_tab(project).expect("tab");
    let first = first_project(&state).tabs[0].panes[0].id;
    let focused = state.split_pane(first, Direction::Right).expect("split");
    state.open_terminal_tab(project).expect("tab");
    let other = first_project(&state).tabs[1].panes[0].id;
    for (pane, id) in [(first, 100), (focused, 101), (other, 102)] {
        state
            .set_pane_session(pane, SessionId::new(id))
            .expect("session");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);

    cx.dispatch_action(CopySessionId);
    cx.run_until_parked();
    assert_eq!(copied(cx).as_deref(), Some("102"));

    view.update_in(cx, |model, window, cx| {
        model.open_tab_menu(
            split_tab,
            crate::views::tab_menu::Order::Across,
            runtime::point(px(100.0), px(20.0)),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(click_copy_session(cx, &view), focused);
    assert_eq!(copied(cx).as_deref(), Some("101"));

    view.update(cx, |model, cx| {
        model.terminal_menu(other, runtime::point(px(100.0), px(100.0)), cx);
    });
    cx.run_until_parked();
    assert_eq!(click_copy_session(cx, &view), other);
    assert_eq!(copied(cx).as_deref(), Some("102"));
}
