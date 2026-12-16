use std::rc::Rc;

use super::*;
use crate::test_support::Headless;

fn rendered_row(h: &Headless, pane: PaneId, index: usize) -> String {
    let tree = h.rt.accessibility_tree();
    let key = format!("grid-{pane}");
    let (_, grid) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(&key))
        .expect("grid");
    let row = grid.children()[index];
    let (_, run) = tree.nodes.iter().find(|(id, _)| *id == row).expect("row");
    run.value().expect("text").trim_end().to_owned()
}

#[test]
fn terminal_frames_rebuild_only_the_damaged_pane_and_row() {
    let (h, a, b) = attached_split();
    let mut h = h.into_headless((900.0, 1100.0), rune::Env::default());
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.retained_stats().mounted, 2);
    for (pane, sibling, channel, text) in [(a, b, 1, "left output"), (b, a, 2, "right output")] {
        let before = h.rt.retained_stats();
        let builds = h.row_builds(Win::Main, pane);
        let other = h.row_builds(Win::Main, sibling);
        let paint = |id| &h.rt.state.paint[&(Win::Main, id)];
        let before_rows: Vec<_> = (0..SIZE.rows)
            .map(|i| paint(pane).row(usize::from(i)))
            .collect();
        let idle = paint(sibling).row(1);
        assert_ne!(rendered_row(&h, pane, 3), text);
        let channel = ChannelId(channel);
        let frame = row_frame(7, 3, text);
        let event = ClientEvent::Frame { channel, frame };
        h.post(Msg::ingress(LOCAL, 1, Update::Event(event)));
        h.frame(Duration::from_millis(16));
        assert_eq!(rendered_row(&h, pane, 3), text);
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
