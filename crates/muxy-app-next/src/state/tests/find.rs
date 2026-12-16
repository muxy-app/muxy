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
    let mut f = super::super::find::Find::default();
    let page = SearchPage {
        matches: vec![],
        next: Some(HistoryCursor(42)),
        total_rows: 900,
        scanned_rows: 200,
    };
    assert_eq!(f.accept(true, Ok(page)), Some(HistoryCursor(42)));
    let stale = || Err(rejected(ErrorCode::StaleHistoryCursor));
    assert_eq!(f.accept(false, stale()), Some(HistoryCursor(0)));
    assert_eq!(f.accept(true, stale()), None);
}

#[test]
fn saved_regex_includes_visible_wide_cells_and_older_pages() {
    use muxy_ui_next::FindEvent;
    let mut h = input::focused();
    let pane = active(&h.rt.state.model.state);
    let mut grid = muxy_client::RunGrid::from_saved(screen());
    let mut wide = run("界");
    wide.width = 2;
    grid.rows[0] = vec![wide, run(" A1 a2")];
    let rows = history::page(898, 2, 0);
    grid.replace_history(rows.clone());
    let p = runtime(&mut h);
    p.screen = Some(Screen::Snapshot(grid));
    p.exit = Some(Ok(None));
    tap(&mut h, Key::Command('f'), shortcut(Id::Find));
    h.rt.paste("界|a[0-9]|899");
    h.post(Msg::Find(pane, FindEvent::Regex));
    h.post(Msg::Find(pane, FindEvent::Case));
    h.frame(Duration::ZERO);
    let request = h.requests.borrow()[&LOCAL]
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::History {
                channel: None,
                request,
                ..
            } => Some(request),
            _ => None,
        })
        .last()
        .expect("saved history");
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::History {
            pane,
            request,
            result: Ok(rows),
        },
    ));
    h.frame(Duration::ZERO);
    let p = runtime(&mut h);
    let row = |index| {
        p.find
            .as_ref()
            .expect("open")
            .highlights(p.grid().expect("screen"), index)
            .into_iter()
            .map(|(m, current)| (m.start..m.end, current))
            .collect::<Vec<_>>()
    };
    assert_eq!(row(2), [(6..8, true), (0..2, false)]);
    assert_eq!(row(1), [(0..3, false)]);
}
