use super::*;
use crate::views::terminal::find::Results;
use crate::views::terminal::pane::TerminalPane;
use muxy_protocol::{ErrorCode, HistoryCursor, SearchMatch, SearchPage};
use muxy_ui::runtime;

fn found(row: u64) -> SearchMatch {
    SearchMatch {
        row,
        start: 0,
        end: 1,
    }
}

fn page(matches: Vec<SearchMatch>, next: Option<HistoryCursor>, total_rows: u64) -> SearchPage {
    SearchPage {
        matches,
        next,
        total_rows,
        scanned_rows: 2000,
    }
}

#[test]
fn search_replies_ignore_old_queries_continue_empty_pages_and_restart_stale_cursors() {
    let mut results = Results::default();
    results.query = "a".into();
    let old = results.restart().expect("request");
    results.query = "b".into();
    let fresh = results.restart().expect("request");
    assert!(
        results
            .receive(&old, Ok(page(vec![found(1)], None, 50)))
            .is_none()
    );
    assert_eq!(results.matches, []);
    let older = results
        .receive(&fresh, Ok(page(vec![], Some(HistoryCursor(42)), 50)))
        .expect("continue empty page");
    let restart = results
        .receive(
            &older,
            Err(muxy_client::ClientError::Server(
                muxy_protocol::ErrorReply {
                    code: ErrorCode::StaleHistoryCursor,
                    message: "changed".into(),
                },
            )),
        )
        .expect("restart");
    assert_eq!(restart.before, HistoryCursor(0));
    assert_ne!(restart.token, older.token);
    results.receive(&restart, Ok(page(vec![found(49), found(2)], None, 50)));
    assert_eq!(results.counter(), "1 of 2");
    results.step(true);
    assert_eq!(results.current, Some(1));
    results.step(false);
    assert_eq!(results.current, Some(0));
    results.error = Some("one match could not be loaded".into());
    assert!(results.can_step());
    results.query = "c".into();
    let unmatched = results.restart().expect("request");
    results.receive(&unmatched, Ok(page(vec![], None, 50)));
    assert!(!results.can_step());
}

fn pane<'a>(model: &'a AppModel, cx: &'a runtime::App) -> &'a TerminalPane {
    model
        .terminal(&model.active_pane().expect("pane"))
        .expect("terminal")
        .view
        .read(cx)
}

fn open_find(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.new_tab(cx);
        let pane = model.active_pane().expect("pane");
        model.receive(
            (
                ServerId::local(),
                1,
                Update::Attached {
                    pane,
                    session: SessionId::new(42).expect("ID"),
                    attachment: attachment(),
                    created: true,
                },
            ),
            cx,
        );
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-shift-f"
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn find_searches_each_edit_immediately_ignores_case_and_keeps_input_out_of_the_shell(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    open_find(&view, cx);
    requests.try_iter().for_each(drop);
    for expected in ["f", "fi", "fin", "fina", "final"] {
        type_text(cx, &expected[expected.len() - 1..]);
        let work: Vec<_> = drain_work(&requests);
        assert!(!work.iter().any(|work| matches!(work, Work::Input(..))));
        let (pane_id, request) = work
            .into_iter()
            .find_map(|work| match work {
                Work::Search { pane, request, .. } => Some((pane, request)),
                _ => None,
            })
            .expect("typing sends a search without Enter or advancing the clock");
        assert_eq!(request.query, expected);
        assert!(request.ignore_case);
        view.update(cx, |model, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Search {
                        pane: pane_id,
                        request,
                        result: Ok(page(vec![found(0)], None, 0)),
                    },
                ),
                cx,
            );
        });
        assert_eq!(
            view.read_with(cx, |model, cx| pane(model, cx)
                .find
                .as_ref()
                .expect("find")
                .results
                .counter()),
            "1 of 1"
        );
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, cx| pane(model, cx).find.is_none()));
    type_text(cx, "x");
    assert!(
        requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Input(_, bytes) if bytes == b"x"))
    );
}

#[muxy_ui::test]
fn find_buttons_leave_the_keyboard_in_the_query_and_closing_returns_it_to_the_shell(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    open_find(&view, cx);
    type_text(cx, "a");
    for (selector, typed) in [
        ("find-next", "ab"),
        ("find-previous", "abc"),
        ("find-match-case", "abcd"),
    ] {
        click(cx, selector);
        cx.run_until_parked();
        type_text(cx, &typed[typed.len() - 1..]);
        view.read_with(cx, |model, cx| {
            let find = pane(model, cx).find.as_ref().expect("find");
            assert_eq!(find.input.read(cx).text(), typed);
        });
    }
    view.read_with(cx, |model, cx| {
        let find = pane(model, cx).find.as_ref().expect("find");
        assert!(!find.results.ignore_case);
    });
    let typed: Vec<_> = drain_work(&requests);
    assert!(!typed.iter().any(|work| matches!(work, Work::Input(..))));

    click(cx, "find-close");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, cx| pane(model, cx).find.is_none()));
    type_text(cx, "x");
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::Input(_, bytes) if bytes == b"x"))
    );
}

#[muxy_ui::test]
fn the_case_switch_is_on_only_while_case_matters(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    open_find(&view, cx);
    let switch = |cx: &mut VisualTestContext| {
        muxy_ui::testing::accessibility_tree(cx)
            .into_iter()
            .find(|node| node["role"] == "Switch")
            .expect("case switch")["toggled"]
            .clone()
    };
    let ignores_case = || {
        drain_work(&requests)
            .into_iter()
            .find_map(|work| match work {
                Work::Search { request, .. } => Some(request.ignore_case),
                _ => None,
            })
            .expect("search")
    };

    type_text(cx, "a");
    assert_eq!(switch(cx), "False");
    assert!(ignores_case());
    click(cx, "find-match-case");
    cx.run_until_parked();
    assert_eq!(switch(cx), "True");
    assert!(!ignores_case());
}

#[muxy_ui::test]
fn find_stays_reachable_when_the_server_is_lost(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    open_find(&view, cx);
    let id = view.update(cx, |model, cx| {
        let id = model.active_pane().expect("pane");
        let terminal = model.terminal(&id).expect("terminal").view.clone();
        terminal.update(cx, |pane, _| {
            let rows = pane.viewport().expect("viewport").rows;
            pane.grid.as_mut().expect("grid").cursor.row = rows - 1;
        });
        let offline = Update::Event(ClientEvent::Disconnected);
        model.receive((ServerId::local(), 1, offline), cx);
        id
    });
    redraw(cx);
    assert!(
        cx.debug_bounds(format!("pane-offline-{id}").leak())
            .is_some()
    );
    click(cx, "find-close");
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, cx| pane(model, cx).find.is_none()));
}
