use std::rc::Rc;

use super::*;
use crate::test_support::Headless;

fn settle(h: &mut Headless) -> Vec<Work> {
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    h.requests.borrow()[&LOCAL]
        .try_iter()
        .map(|(_, work)| work)
        .collect()
}

pub(super) fn rendered_row(h: &Headless, pane: PaneId, index: usize) -> String {
    assert!(h.rt.find(&format!("grid-{pane}")).is_some());
    h.rt.state.paint[&(Win::Main, pane)].rendered_row(index)
}

#[cfg(target_os = "macos")]
#[test]
fn first_viewport_uses_the_configured_font_before_async_fallbacks_arrive() {
    let (state, pane) = terminal();
    let mut h = ready(state, &[42]);
    h.desktop.model.terminal.font_families = vec!["Menlo".into()];
    h.desktop.model.terminal.font_size = 11.0;
    let mut h = h.into_headless((1120.0, 660.0), rune::Env::new(true, 2.0));
    h.rt.split_state_and_text_mut()
        .1
        .set_async_fallback_waker(Some(std::sync::Arc::new(|| {})));
    let expected = Size {
        cols: 164,
        rows: 43,
    };
    let first = settle(&mut h).into_iter().find_map(|work| match work {
        Work::Attach { pane: id, size, .. } if id == pane => Some(size),
        _ => None,
    });
    assert_eq!(first, Some(expected));
    h.post(Msg::ingress(
        LOCAL,
        1,
        attached(pane, session(42), 1, false),
    ));
    let resizes = settle(&mut h).into_iter().filter_map(|work| match work {
        Work::Resize(ChannelId(1), size) => Some(size),
        _ => None,
    });
    assert!(resizes.eq([expected]));
}

#[test]
fn terminal_frames_rebuild_only_the_damaged_pane_and_row() {
    let (mut h, a, b) = attached_split();
    h.desktop.model.settings.appearance.pane_headers = true;
    let mut h = h.into_headless((900.0, 1100.0), rune::Env::default());
    let initial = settle(&mut h);
    for (pane, channel) in [(a, ChannelId(1)), (b, ChannelId(2))] {
        let frame = h.rt.state.model.frame(pane).expect("measured");
        assert!(
            initial.iter().any(
                |w| matches!(w, Work::Resize(c, size) if *c == channel && *size == frame.size)
            )
        );
    }
    assert_eq!(h.rt.retained_stats().mounted, 2);
    for (pane, sibling, channel, text) in [(a, b, 1, "left output"), (b, a, 2, "right output")] {
        let before = h.rt.retained_stats();
        let builds = h.row_builds(Win::Main, pane);
        let other = h.row_builds(Win::Main, sibling);
        let paint = |id| &h.rt.state.paint[&(Win::Main, id)];
        let size = h.rt.state.model.size(pane);
        let before_rows: Vec<_> = (0..size.rows)
            .map(|i| paint(pane).row(usize::from(i)))
            .collect();
        let idle = paint(sibling).row(1);
        assert_ne!(rendered_row(&h, pane, 3), text);
        let channel = ChannelId(channel);
        let mut frame = row_frame(7, 3, text);
        frame.size = size;
        frame.cursor.row = 3;
        let event = ClientEvent::Frame { channel, frame };
        h.post(Msg::ingress(LOCAL, 1, Update::Event(event)));
        h.frame(Duration::from_millis(16));
        assert_eq!(rendered_row(&h, pane, 3), text);
        let tree = h.rt.accessibility_tree();
        let key = format!("pane-{pane}");
        assert!(tree.nodes.iter().any(|(_, n)| n.author_id() == Some(&key)
            && n.is_read_only()
            && n.label().is_some()
            && n.value().is_none()));
        assert!(tree.nodes.iter().all(|(_, n)| {
            [n.label(), n.value(), n.description()]
                .into_iter()
                .flatten()
                .all(|s| !s.contains(text))
        }));
        let damage = h.rt.frame_damage();
        let screen = format!("/screen-{pane}/");
        let grid = format!("/grid-{pane}");
        assert!(damage.repainted.iter().any(|path| path.ends_with(&grid)));
        assert!(
            damage
                .rebuilt
                .iter()
                .chain(&damage.repainted)
                .all(|path| path.contains(&screen))
        );
        let work: Vec<_> = h.requests.borrow()[&LOCAL].try_iter().collect();
        assert!(matches!(work.as_slice(), [(1, Work::Ack(c, 7))] if *c == channel));
        assert_eq!(h.row_builds(Win::Main, pane), builds + 1);
        assert_eq!(h.row_builds(Win::Main, sibling), other);
        let paint = &h.rt.state.paint;
        for (i, old) in before_rows.iter().enumerate() {
            assert_eq!(Rc::ptr_eq(old, &paint[&(Win::Main, pane)].row(i)), i != 3);
        }
        assert!(Rc::ptr_eq(&idle, &paint[&(Win::Main, sibling)].row(1)));
        assert_eq!(
            h.rt.retained_stats().regions_rebuilt,
            before.regions_rebuilt + 1
        );
    }
}

#[test]
fn cached_rows_survive_hiding_until_pane_or_window_teardown() {
    let (mut h, a, b) = attached_split();
    let tab = h.state().pane_tab(a).expect("split tab");
    let row = |h: &Harness, id| Rc::downgrade(&h.desktop.paint[&(Win::Main, id)].row(0));
    let (left, right) = (row(&h, a), row(&h, b));
    h.tab(TabCmd::New);
    assert!(matches!(h.runtime(a).screen, Some(Screen::Snapshot(_))));
    h.tab(TabCmd::Select(tab));
    assert!(left.ptr_eq(&row(&h, a)));
    h.session(SessionCmd::Detach(a));
    assert!(left.upgrade().is_none());
    assert!(right.ptr_eq(&row(&h, b)));
    h.send(Msg::Window(Win::Main, WindowCmd::Close));
    assert!(right.upgrade().is_none());
}

#[test]
fn scrolling_reuses_moved_rows_without_shifting_undamaged_rows() {
    let (mut h, pane, _) = attached_split();
    let screen = |seq, lines: &[&str]| {
        let mut frame = row_frame(seq, 0, lines[0]);
        frame.rows = (0..)
            .zip(lines)
            .map(|(index, text)| Row {
                index,
                runs: vec![run(text)],
            })
            .collect();
        Update::Event(ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        })
    };
    h.local(screen(8, &["first", "second", "third", "status"]));
    let before = &h.desktop.paint[&(Win::Main, pane)];
    let rows = [1, 2, 3].map(|i| before.row(i));
    let builds = before.builds();
    h.local(screen(9, &["second", "third", "fourth"]));
    let after = &h.desktop.paint[&(Win::Main, pane)];
    assert_eq!(after.builds(), builds + 1);
    for (row, index) in rows.iter().zip([0, 1, 3]) {
        assert!(Rc::ptr_eq(row, &after.row(index)));
    }
}

#[test]
fn revealing_a_detached_pane_displays_its_rows_before_the_reply() {
    let (mut h, pane, _) = attached_split();
    let tab = h.state().pane_tab(pane).expect("tab");
    h.event(
        LOCAL,
        ClientEvent::Frame {
            channel: ChannelId(1),
            frame: row_frame(1, 2, "cached output"),
        },
    );
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    settle(&mut h);
    let builds = h.row_builds(Win::Main, pane);
    h.post(Msg::Tab(Win::Main, TabCmd::New));
    assert!(
        settle(&mut h)
            .iter()
            .any(|w| matches!(w, Work::Detach(ChannelId(1))))
    );
    assert!(h.rt.find(&format!("grid-{pane}")).is_none());
    h.post(Msg::Tab(Win::Main, TabCmd::Select(tab)));
    h.frame(Duration::ZERO);
    assert_eq!(rendered_row(&h, pane, 2), "cached output");
    assert!(
        settle(&mut h)
            .iter()
            .any(|w| matches!(w, Work::Attach { pane: p, .. } if *p == pane))
    );
    assert_eq!(h.row_builds(Win::Main, pane), builds);
}

#[test]
fn local_activity_reclaims_a_remote_resize_once() {
    let (mut h, pane, _) = attached_split();
    let remote = |h: &mut Harness, seq| {
        let mut frame = row_frame(seq, 0, "phone");
        frame.size = Size { cols: 8, rows: 2 };
        frame.reset = true;
        h.event(
            LOCAL,
            ClientEvent::Frame {
                channel: ChannelId(1),
                frame,
            },
        );
    };
    remote(&mut h, 1);
    assert!(!sent!(h, Work::Resize(..)));
    h.session(SessionCmd::Reclaim(pane));
    h.session(SessionCmd::Reclaim(pane));
    remote(&mut h, 2);
    h.session(SessionCmd::Bytes(pane, vec![b'x']));
    remote(&mut h, 3);
    h.tab(TabCmd::Focus(pane));
    h.send(Msg::Window(Win::Main, WindowCmd::Activate(true)));
    remote(&mut h, 4);
    h.tab(TabCmd::New);
    h.session(SessionCmd::Reclaim(pane));
    let resizes = h.sent(LOCAL).filter_map(|w| match w {
        Work::Resize(ChannelId(1), size) => Some(size),
        _ => None,
    });
    assert!(resizes.eq([SIZE; 3]));
}

#[test]
fn resize_zoom_and_live_font_changes_reach_the_owning_channels() {
    use muxy_app_core::settings::TerminalAction;
    let (h, left, right) = attached_split();
    let path = h.profile.path().join("terminal.toml");
    let mut h = h.into_headless((960.0, 600.0), rune::Env::default());
    settle(&mut h);
    let layout = |h: &Headless, id| h.rt.state.model.frame(id).expect("measured");
    let old = layout(&h, left);
    h.rt.set_viewport((1120.0, 660.0), 1.0);
    let work = settle(&mut h);
    let new = layout(&h, left);
    assert!(new.size.cols > old.size.cols && new.size.rows > old.size.rows);
    assert!(!work.iter().any(|w| matches!(w, Work::CellSize(..))));
    let normal = layout(&h, right);
    h.post(Msg::TerminalBinding(
        Win::Main,
        right,
        TerminalAction::IncreaseFontSize(4.0),
    ));
    let work = settle(&mut h);
    assert_eq!(layout(&h, left), new);
    assert!(layout(&h, right).size.cols < normal.size.cols);
    assert!(work.iter().any(
        |w| matches!(w, Work::CellSize(ChannelId(2), cell) if *cell == layout(&h, right).cell)
    ));
    let zoomed = layout(&h, right);
    h.rt.window_focus(false);
    settle(&mut h);
    std::fs::write(
        &path,
        "font_size = 19.0\n[font]\nthicken = true\n[options]\npadding_x = [15.0, 7.0]\ncursor_style = 'Bar'\ncursor_blink = false\n",
    )
    .expect("settings");
    h.rt.window_focus(true);
    let work = settle(&mut h);
    assert_eq!(h.rt.font_smoothing(), rune::FontSmoothing::On);
    assert!(layout(&h, left).cell.height > new.cell.height);
    assert!(work.iter().any(|w| matches!(w, Work::Colors(c) if c.cursor_style == Some(CursorShape::Bar) && c.cursor_blink == Some(false))));
    assert_eq!(layout(&h, right).cell, zoomed.cell);
    assert!(
        !work
            .iter()
            .any(|w| matches!(w, Work::CellSize(ChannelId(2), _)))
    );
    h.post(Msg::TerminalBinding(
        Win::Main,
        right,
        TerminalAction::ResetFontSize,
    ));
    let work: Vec<_> = work.into_iter().chain(settle(&mut h)).collect();
    assert_eq!(layout(&h, right).cell, layout(&h, left).cell);
    for (pane, ch) in [(left, ChannelId(1)), (right, ChannelId(2))] {
        let f = layout(&h, pane);
        assert!(
            work.iter()
                .any(|w| matches!(w, Work::Resize(c, s) if *c == ch && *s == f.size))
        );
        assert!(
            work.iter()
                .any(|w| matches!(w, Work::CellSize(c, cell) if *c == ch && *cell == f.cell))
        );
    }
    let original = layout(&h, left).cell;
    h.rt.set_viewport((1120.0, 660.0), 2.0);
    let work = settle(&mut h);
    for (pane, ch) in [(left, ChannelId(1)), (right, ChannelId(2))] {
        let cell = layout(&h, pane).cell;
        assert!(cell.width.abs_diff(original.width * 2) <= 1);
        assert!(cell.height.abs_diff(original.height * 2) <= 1);
        assert!(
            work.iter()
                .any(|w| matches!(w, Work::CellSize(c, size) if *c == ch && *size == cell))
        );
    }
}

#[test]
fn cursor_blinks_without_rebuilding_and_hidden_cursor_still_moves_the_ime_anchor() {
    use muxy_ui_next::theme::terminal::BLINK;

    let (h, _, pane) = attached_split();
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    settle(&mut h);
    let initial = h.rt.ime_area().expect("focused input cell");
    let counts = |h: &Headless| {
        (
            h.rt.stats.rebuilds,
            h.rt.retained_stats().regions_rebuilt,
            h.row_builds(Win::Main, pane),
        )
    };
    let before = counts(&h);
    let visible = |h: &Headless| h.rt.instances().iter().filter(|i| i.fill[3] > 0.0).count();
    let painted = visible(&h);
    h.frame(BLINK);
    assert!(visible(&h) < painted);
    assert_eq!(h.rt.ime_area(), Some(initial));
    h.frame(BLINK);
    assert_eq!(visible(&h), painted);
    assert_eq!(counts(&h), before);
    let post = |event| Msg::ingress(LOCAL, 1, Update::Event(event));
    let channel = ChannelId(2);
    h.post(post(ClientEvent::Metadata {
        channel,
        event: muxy_protocol::MetadataEvent::CursorBlinking(false),
    }));
    settle(&mut h);
    h.frame(BLINK);
    assert_eq!(visible(&h), painted);
    let mut frame = row_frame(8, 0, "input");
    frame.size = h.rt.state.model.size(pane);
    frame.cursor.visible = false;
    frame.cursor.col = 5;
    h.post(post(ClientEvent::Frame {
        channel,
        frame: frame.clone(),
    }));
    settle(&mut h);
    let hidden = h.rt.ime_area().expect("hidden caret");
    assert!(hidden[0] > initial[0]);
    frame.seq += 1;
    frame.cursor.row = 2;
    h.post(post(ClientEvent::Frame { channel, frame }));
    settle(&mut h);
    assert!(h.rt.ime_area().expect("moved anchor")[1] > hidden[1]);
    h.rt.window_focus(false);
    settle(&mut h);
    assert!(h.rt.ime_area().is_none());
}

#[test]
fn typing_and_echo_skip_chrome_and_activity_reads() {
    let mut h = input::focused();
    let id = h.rt.state.model.active(Win::Main).expect("focused");
    settle(&mut h);
    let builds = h.rt.stats.rebuilds;
    let rows = h.row_builds(Win::Main, id);
    input::tap(&mut h, rune::Key::Text("x".into()), rune::Mods::NONE);
    let mut frame = row_frame(7, 0, "x");
    frame.size = h.rt.state.model.size(id);
    frame.cursor.col = 1;
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        }),
    ));
    let work = settle(&mut h);
    assert!(
        work.iter()
            .any(|w| matches!(w, Work::TerminalInput(ChannelId(1), _)))
    );
    assert!(work.iter().any(|w| matches!(w, Work::Ack(ChannelId(1), 7))));
    assert!(!work.iter().any(|w| matches!(w, Work::ReadActivity)));
    assert_eq!(h.row_builds(Win::Main, id), rows + 1);
    assert_eq!(h.rt.stats.rebuilds, builds);

    let end = h.rt.ime_area().expect("after the echoed character");
    input::tap(&mut h, rune::Key::Left, rune::Mods::NONE);
    let mut frame = row_frame(8, 0, "x");
    frame.size = h.rt.state.model.size(id);
    frame.rows.clear();
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        }),
    ));
    settle(&mut h);
    assert!(h.rt.ime_area().expect("over the character")[0] < end[0]);
    assert_eq!(rendered_row(&h, id, 0), "x");
    assert_eq!(h.row_builds(Win::Main, id), rows + 1);
    assert_eq!(h.rt.stats.rebuilds, builds);
}

#[test]
fn sidebar_collapse_reuses_both_terminal_regions_during_motion() {
    let (h, a, b) = attached_split();
    let mut h = h.into_headless((1000.0, 760.0), rune::Env::default());
    settle(&mut h);
    for expanded in [true, false] {
        h.click("toggle-sidebar");
        settle(&mut h);
        assert_eq!(
            h.rt.state.model.settings.appearance.sidebar_expanded,
            expanded
        );
        let counts = |h: &Headless| [a, b].map(|p| h.row_builds(Win::Main, p));
        let before = counts(&h);
        let rows = [a, b].map(|id| h.rt.state.paint[&(Win::Main, id)].row(0));
        for _ in 0..20 {
            h.frame(Duration::from_millis(16));
        }
        assert_eq!(counts(&h), before);
        for (row, id) in rows.iter().zip([a, b]) {
            assert!(Rc::ptr_eq(row, &h.rt.state.paint[&(Win::Main, id)].row(0)));
        }
        assert!(
            !settle(&mut h)
                .iter()
                .any(|w| matches!(w, Work::Resize(..) | Work::Detach(..)))
        );
    }
}
