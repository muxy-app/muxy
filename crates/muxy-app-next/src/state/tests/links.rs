use super::{
    super::links::candidates,
    input::{focused, grid_origin, runtime},
    *,
};
use muxy_app_core::{opener::Target, selection::Point};
use muxy_client::RunGrid;
use muxy_protocol::{LinkRow, LinkSpan};
use rune::{Mods, PhysicalInput};

fn link(row: u16, uri: &str) -> LinkRow {
    LinkRow {
        row,
        spans: vec![LinkSpan {
            start: 0,
            end: 5,
            uri: uri.into(),
        }],
    }
}

#[test]
fn punctuation_quotes_and_combining_cells_keep_exact_link_columns() {
    let mut g = RunGrid::from_saved(screen());
    let mut wide = run("界");
    wide.width = 2;
    let mut accent = run("e\u{301}");
    accent.width = 1;
    for (text, expected) in [
        ("(https://example.com/a_(b)).", "https://example.com/a_(b)"),
        ("url=https://example.com/a,", "https://example.com/a"),
        ("'file:///tmp/my%20file.rs',", "file:///tmp/my%20file.rs"),
        ("\"/tmp/my file.rs\"", "/tmp/my file.rs"),
        ("src/main.rs:12:3", "src/main.rs:12:3"),
    ] {
        g.rows[0] = vec![wide.clone(), accent.clone(), run(" "), run(text)];
        let start = 4 + u16::try_from(text.find(expected).expect("token")).expect("column");
        let end = start + u16::try_from(expected.len()).expect("width");
        let at = |column| candidates(&g, Point { row: 0, column });
        assert_eq!(
            at(start).expect("candidate")[0],
            (expected.into(), vec![(0, start..end)])
        );
        assert_eq!(at(3), None);
    }
}

#[test]
fn wrapped_paths_keep_their_spaces_and_location_across_rows() {
    let mut g = RunGrid::from_saved(screen());
    for (width, lines, file, spans) in [
        (
            80,
            ["  /tmp/my dir/a", "  b c.rs:3 end", ""],
            "/tmp/my dir/a b c.rs:3",
            vec![(0, 2..15), (1, 2..10)],
        ),
        (
            10,
            ["see /tmp/l", "ong name.r", "s here"],
            "/tmp/long name.rs",
            vec![(0, 4..10), (1, 0..10), (2, 0..1)],
        ),
        (
            29,
            ["  File: /tmp/dir/Presentation", "  s/over view.html", ""],
            "/tmp/dir/Presentations/over view.html",
            vec![(0, 8..29), (1, 2..18)],
        ),
    ] {
        g.size.cols = width;
        g.rows = lines.map(|s| vec![run(s)]).into();
        for (row, cols) in &spans {
            let choices = candidates(
                &g,
                Point {
                    row: *row,
                    column: cols.start,
                },
            )
            .expect("hit");
            assert!(choices.contains(&(file.into(), spans.clone())));
        }
    }
}

#[test]
fn modifier_click_uses_osc8_targets_in_live_and_frozen_rows() {
    let mut h = focused();
    selection::show(&mut h, 1, &["https://label.test"]);
    let (x, y) = grid_origin(&h);
    let (x, y) = (x + 2.0, y + 3.0);
    let pane = runtime(&mut h);
    let ch = f32::from(pane.viewport.expect("viewport").cell.height);
    let Some(Screen::Live(_, t)) = &mut pane.screen else {
        unreachable!()
    };
    t.grid.links.replace(1, vec![link(0, "https://live.test")]);
    let mut rows = history::page(700, 200, 0);
    rows.total_rows = 200;
    rows.links = Some(vec![link(199, "https://old.test")]);
    t.grid.replace_history(rows);
    h.rt.pointer_move(x, y);
    h.frame(Duration::ZERO);
    assert!(runtime(&mut h).link.is_none());
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
    h.frame(Duration::ZERO);
    assert_eq!(
        runtime(&mut h).link.as_ref().expect("hover").spans(),
        [(0, 0..5)]
    );
    for (offset, uri) in [(0.0, "live"), (ch, "old")] {
        h.rt.wheel_xy(x, y, 0.0, offset);
        h.frame(Duration::ZERO);
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.frame(Duration::ZERO);
        assert_eq!(
            h.rt.state.runner.links.pop().expect("open").target,
            Target::Url(format!("https://{uri}.test"))
        );
    }
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    h.frame(Duration::ZERO);
    assert!(runtime(&mut h).link.is_none());
}

#[cfg(not(windows))]
#[test]
fn terminal_url_uses_the_browser_only_when_both_settings_allow_it() {
    for (enabled, links) in [(true, true), (true, false), (false, true)] {
        let mut h = focused();
        let url = "https://example.test";
        selection::show(&mut h, 1, &[url]);
        h.rt.state.model.settings.browser.enabled = enabled;
        h.rt.state.model.settings.browser.open_terminal_links = links;
        let (x, y) = grid_origin(&h);
        h.rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
        h.rt.pointer_move(x + 2.0, y + 3.0);
        h.frame(Duration::ZERO);
        h.rt.pointer_down(x + 2.0, y + 3.0);
        h.rt.pointer_up(x + 2.0, y + 3.0);
        h.frame(Duration::ZERO);
        let state = &h.rt.state.model.state;
        let browser = state.browser(active(state));
        if enabled && links {
            assert_eq!(h.rt.state.runner.links.len(), 0);
            assert_eq!(browser.expect("browser").url.as_deref(), Some(url));
        } else {
            assert_eq!(
                h.rt.state.runner.links.pop().expect("external").target,
                Target::Url(url.into())
            );
            assert!(browser.is_none());
        }
    }
}

#[test]
fn rejected_osc8_keeps_selection_and_program_reporting() {
    let mut h = focused();
    selection::show(&mut h, 1, &["alpha"]);
    let (x, y) = grid_origin(&h);
    for (reporting, uri) in [
        (false, "javascript:alert(1)"),
        (true, "file://remote/etc/hosts"),
    ] {
        input::modes(
            &mut h,
            muxy_protocol::InputModes {
                mouse_tracking: reporting,
                ..Default::default()
            },
        );
        let Some(Screen::Live(_, t)) = &mut runtime(&mut h).screen else {
            unreachable!()
        };
        t.grid.links.replace(1, vec![link(0, uri)]);
        h.rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
        for _ in 0..2 {
            h.rt.pointer_down(x + 2.0, y + 2.0);
            h.rt.pointer_up(x + 2.0, y + 2.0);
            h.frame(Duration::from_millis(40));
        }
        assert_eq!(runtime(&mut h).selection.is_some(), !reporting);
        assert_eq!(
            h.requests.borrow()[&LOCAL]
                .try_iter()
                .any(|(_, w)| matches!(w, Work::Mouse(..))),
            reporting
        );
        assert_eq!(h.rt.state.runner.links, []);
    }
}

#[test]
fn relative_file_click_uses_the_shell_directory_and_line_and_column() {
    let mut h = focused();
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("my file.rs");
    std::fs::write(&path, "").expect("file");
    selection::show(&mut h, 1, &["see my file.rs:12:3"]);
    runtime(&mut h).directory = Some(ServerPath::from(dir.path()));
    let (left, top) = grid_origin(&h);
    let at = left + 5.0 * f32::from(runtime(&mut h).viewport.expect("frame").cell.width);
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
    h.rt.pointer_move(at, top + 2.0);
    h.frame(Duration::ZERO);
    h.rt.pointer_down(at, top + 2.0);
    h.rt.pointer_up(at, top + 2.0);
    h.frame(Duration::ZERO);
    let Target::File(file) = h.rt.state.runner.links.pop().expect("open").target else {
        unreachable!()
    };
    assert_eq!(
        (file.path, file.line, file.column),
        (path, Some(12), Some(3))
    );
}
