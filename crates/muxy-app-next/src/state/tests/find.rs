use super::{
    input::{runtime, shortcut, tap},
    *,
};
use crate::test_support::Headless;
use muxy_app_core::terminal::SearchRequest;
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_protocol::{HistoryCursor, SearchMatch, SearchPage};
use rune::{Key, Mods};

fn request(h: &Headless) -> SearchRequest {
    let mut requests = h.requests.borrow()[&LOCAL]
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::Search { request, .. } => Some(request),
            other => {
                assert!(!matches!(other, Work::Input(..) | Work::TerminalInput(..)));
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    requests.remove(0)
}

#[test]
fn edits_ignore_old_results_and_refresh_only_after_a_delayed_reply() {
    let mut h = input::focused();
    let pane = active(&h.rt.state.model.state);
    tap(&mut h, Key::Command('f'), shortcut(Id::Find));
    let mut edit = |c: &str| {
        tap(&mut h, Key::Text(c.into()), Mods::NONE);
        let r = request(&h);
        assert!(r.ignore_case);
        r
    };
    let old = edit("a");
    let new = edit("b");
    assert_eq!(new.query, "ab");
    selection::show(&mut h, 1, &["Ab ab"]);
    let found = |start| SearchMatch {
        row: 0,
        start,
        end: start + 2,
    };
    let reply = SearchPage {
        total_rows: 0,
        scanned_rows: 1,
        next: None,
        matches: vec![found(3), found(0)],
    };
    let post = |h: &mut Headless, request, result| {
        h.post(Msg::ingress(
            LOCAL,
            1,
            Update::Search {
                pane,
                request,
                result,
            },
        ));
        h.frame(Duration::ZERO);
    };
    post(&mut h, old, Ok(reply.clone()));
    let results = |h: &mut Headless| {
        let p = runtime(h);
        p.find
            .as_ref()
            .expect("open")
            .highlights(p.grid().expect("attached"), 0)
    };
    assert_eq!(results(&mut h), []);
    h.frame(Duration::from_millis(300));
    post(&mut h, new, Ok(reply));
    assert_eq!(results(&mut h), [(found(3), true), (found(0), false)]);
    tap(&mut h, Key::Command('g'), shortcut(Id::FindPrevious));
    assert_eq!(results(&mut h)[1], (found(0), true));
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(results(&mut h)[0].1);
    h.frame(Duration::from_millis(300));
    assert_eq!(request(&h).query, "ab");
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(runtime(&mut h).find.is_none());
    tap(&mut h, Key::Text("x".into()), Mods::NONE);
    assert!(
        h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(w, Work::TerminalInput(..)))
    );
}

#[test]
fn empty_pages_continue_and_a_stale_search_restarts_once() {
    let mut h = input::focused();
    let pane = active(&h.rt.state.model.state);
    tap(&mut h, Key::Command('f'), shortcut(Id::Find));
    h.rt.paste("needle");
    h.frame(Duration::ZERO);
    let mut next = |result| {
        let request = request(&h);
        let before = request.before.0;
        h.post(Msg::ingress(
            LOCAL,
            1,
            Update::Search {
                pane,
                request,
                result,
            },
        ));
        h.frame(Duration::ZERO);
        before
    };
    assert_eq!(
        next(Ok(SearchPage {
            matches: vec![],
            next: Some(HistoryCursor(42)),
            total_rows: 900,
            scanned_rows: 200
        })),
        0
    );
    for expected in [42, 0] {
        assert_eq!(next(Err(rejected(ErrorCode::StaleHistoryCursor))), expected);
    }
    assert!(h.requests.borrow()[&LOCAL].try_iter().next().is_none());
}
