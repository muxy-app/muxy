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
        let rows = |id| &h.rt.state.paint[&(Win::Main, id)].rows;
        let untouched = Rc::clone(&rows(pane)[0]);
        let idle = Rc::clone(&rows(sibling)[1]);
        assert_ne!(rendered_row(&h, pane, 1), text);
        let channel = ChannelId(channel);
        let frame = row_frame(7, 1, text);
        let event = ClientEvent::Frame { channel, frame };
        h.post(Msg::ingress(LOCAL, 1, Update::Event(event)));
        h.frame(Duration::from_millis(16));
        assert_eq!(rendered_row(&h, pane, 1), text);
        let work: Vec<_> = h.requests.borrow()[&LOCAL].try_iter().collect();
        assert!(matches!(work.as_slice(), [(1, Work::Ack(c, 7))] if *c == channel));
        assert_eq!(h.row_builds(Win::Main, pane), builds + 1);
        assert_eq!(h.row_builds(Win::Main, sibling), other);
        let paint = &h.rt.state.paint;
        assert!(Rc::ptr_eq(&untouched, &paint[&(Win::Main, pane)].rows[0]));
        assert!(Rc::ptr_eq(&idle, &paint[&(Win::Main, sibling)].rows[1]));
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
    let row = |h: &Harness, id| Rc::downgrade(&h.desktop.paint[&(Win::Main, id)].rows[0]);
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
