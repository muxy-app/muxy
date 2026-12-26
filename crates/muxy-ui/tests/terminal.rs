#![allow(clippy::unwrap_used)]
#[path = "../examples/terminal/host.rs"]
mod host;
#[path = "../examples/terminal/source.rs"]
mod source;

use muxy_ui::runtime::px;
use muxy_ui::terminal::{Cell, Cursor, CursorShape, GridSource, Slide};
use source::Buffer;

#[test]
fn fractional_scroll_borrows_the_trailing_row_and_keeps_selection_in_content_coordinates() {
    let mut source = Buffer {
        host: (),
        rows: vec![
            vec!["above".into()],
            vec!["selected".into()],
            Vec::new(),
            vec!["partial".into()],
        ],
        ghosts: Vec::new(),
        selected: Some((1, 2..6)),
    };
    let frame = source.visible(1, 2, px(-0.25));
    let rows: Vec<_> = frame.rows().collect();
    assert_eq!(rows.len(), 3);
    assert!(std::ptr::eq(rows[0].runs, source.row(1)));
    assert_eq!(rows[0].selected, Some(2..6));
    assert_eq!(rows[1].runs, source.row(2));
    assert!(rows[1].selected.is_none());
    assert!(std::ptr::eq(rows[2].runs, source.row(3)));
    assert_eq!(source.visible(1, 2, px(0.0)).rows().count(), 2);

    source.rows.pop();
    let shorter = source.visible(1, 2, px(-0.25));
    assert_eq!(shorter.rows().count(), 2);
}

#[test]
fn sliding_rows_leave_live_slots_and_hidden_cursor_glyphs_intact() {
    let source = Buffer {
        host: (),
        rows: vec![vec!["top".into()], vec!["bottom".into()]],
        ghosts: vec![vec!["recent".into()], vec!["earlier".into()]],
        selected: Some((0, 1..3)),
    };
    let mut frame = source.visible(0, 2, px(0.0));
    frame.cursor = Some(Cursor {
        cell: Cell { row: 1, column: 0 },
        shape: CursorShape::Block,
        visible: true,
        focused: true,
        blink_visible: false,
    });
    let stable: Vec<_> = frame.rows().collect();
    frame.slide = Slide {
        offset: 1.25,
        ghost_rows: 2,
    };
    let sliding: Vec<_> = frame.rows().collect();
    let (ghosts, live) = sliding.split_at(source.ghosts.len());
    for (index, ghost) in ghosts.iter().enumerate() {
        assert!(std::ptr::eq(ghost.runs, source.ghost_row(index)));
        assert!(ghost.index.is_none() && ghost.selected.is_none());
        assert_eq!(ghost.slot, stable.len() + index);
        assert!(ghost.offset < 0);
    }
    assert_eq!(live.len(), stable.len());
    for (before, during) in stable.iter().zip(live) {
        assert_eq!(before.slot, during.slot);
        assert!(std::ptr::eq(before.runs, during.runs));
        assert_eq!(before.selected, during.selected);
    }

    frame.slide.offset = 0.25;
    let decaying: Vec<_> = frame.rows().collect();
    assert_eq!(decaying.len(), stable.len() + 1);
    assert_eq!(decaying[0].slot, stable.len());
    assert!(std::ptr::eq(decaying[0].runs, source.ghost_row(0)));
}

use gpui::{Modifiers, MouseButton, TestAppContext, point, size};
use host::{COUNTS, Demo};
use muxy_ui::terminal::{
    ImeHost, MouseAction, PaletteColor, PointerHost, TerminalHost, TerminalInput,
};
use source::{CLONES, PROJECTIONS, Run, TEXT_READS, WIDTH_READS};

fn reads() -> [usize; 4] {
    [
        CLONES.take(),
        TEXT_READS.take(),
        WIDTH_READS.take(),
        PROJECTIONS.take(),
    ]
}

#[gpui::test]
fn selected_foreground_changes_are_compared_once_and_visible_changes_repaint(
    cx: &mut TestAppContext,
) {
    reads();
    let _ = COUNTS.take();
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = Demo::new(window, cx);
        pane.rows.push(vec!["before".into()]);
        pane.selected = Some((0, 1..3));
        pane
    });
    cx.run_until_parked();
    let runs = pane.read_with(cx, |p, _| p.rows.iter().map(Vec::len).sum::<usize>());
    assert_eq!(COUNTS.take().misses, 2);
    assert_eq!(reads(), [runs; 4]);
    for column in [0, 1] {
        pane.update(cx, |pane, cx| {
            pane.rows[0][column].style.fg = PaletteColor::Rgb(0x12_34_56);
            pane.terminal_state().source_changed(pane);
            assert!(PROJECTIONS.get() > 0);
            reads();
            cx.notify();
        });
        cx.run_until_parked();
        let counts = COUNTS.take();
        assert!(counts.hits >= 2);
        assert_eq!(counts.misses, 0);
        assert_eq!(reads(), [0; 4]);
    }
    for text in ["first", "second", "third"] {
        pane.update(cx, |pane, cx| {
            pane.rows[1][0] = text.into();
            pane.terminal_state().rows_changed(pane, std::iter::once(1));
            cx.notify();
        });
        cx.run_until_parked();
        let counts = COUNTS.take();
        assert!(counts.hits >= 1);
        assert_eq!(counts.misses, 1);
        assert_eq!(reads(), [1; 4]);
    }
    pane.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(COUNTS.take().hits >= 2);
    assert_eq!(reads(), [0; 4]);
    pane.update(cx, |pane, cx| {
        pane.rows[0][2].style.fg = PaletteColor::Rgb(0x12_34_56);
        pane.terminal_state().rows_changed(pane, std::iter::once(0));
        reads();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(COUNTS.take().misses, 1);
    assert_eq!(reads(), [runs - 1; 4]);
    pane.update(cx, |pane, cx| {
        pane.rows[0][0].style.bold = true;
        pane.terminal_state().rows_changed(pane, std::iter::once(0));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(COUNTS.take().misses > 0 && CLONES.get() > 0 && PROJECTIONS.get() > 0);
}

#[gpui::test]
fn rows_that_scroll_or_slide_are_painted_again_without_being_prepared(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = Demo::new(window, cx);
        pane.rows = ["one", "two", "three"]
            .map(|text| vec![text.into()])
            .to_vec();
        pane.selected = None;
        pane
    });
    cx.run_until_parked();
    let _ = COUNTS.take();
    pane.update(cx, |pane, cx| {
        let scrolled = pane.rows.remove(0);
        pane.ghosts = vec![scrolled];
        pane.rows.push(vec!["four".into()]);
        pane.host.slide.ghost_rows = 1;
        pane.host.slide.offset = 0.75;
        pane.terminal_state().source_changed(pane);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(COUNTS.take().misses, 1);
    pane.update(cx, |pane, cx| {
        pane.host.slide.offset = 0.25;
        cx.notify();
    });
    cx.run_until_parked();
    let counts = COUNTS.take();
    assert!(counts.hits >= 4);
    assert_eq!(counts.misses, 0);

    pane.update(cx, |pane, cx| {
        pane.rows[1] = vec![Run::new("\u{e0b0}", 1)];
        pane.terminal_state().source_changed(pane);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(COUNTS.take().misses, 1);
    pane.update(cx, |pane, cx| {
        pane.host.slide.offset = 0.0;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(COUNTS.take().misses, 1);
}

#[gpui::test]
fn the_header_follows_the_color_a_program_paints_the_screen_in(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let background = |pane: &Demo| pane.host.layout.unwrap().header_background;
    assert_eq!(pane.read_with(cx, |p, _| background(p)), None);
    pane.update(cx, |pane, cx| {
        let mut run = Run::new(&" ".repeat(80), 80);
        run.style.bg = PaletteColor::Rgb(0x30_40_50);
        pane.rows = vec![vec![run]; 3];
        pane.selected = None;
        pane.terminal_state().source_changed(pane);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(pane.read_with(cx, |p, _| background(p)), Some(0x30_40_50));
    pane.update(cx, |pane, cx| {
        pane.rows.clear();
        pane.terminal_state().source_changed(pane);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(pane.read_with(cx, |p, _| background(p)), None);
}

#[gpui::test]
fn composition_replaces_utf16_ranges_and_commits_the_combined_text(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.update(|window, cx| {
        pane.update(cx, |p, cx| {
            p.replace_and_mark_text_in_range(None, "ａ🦀文", Some(1..3), window, cx);
            assert_eq!(p.ime_selection(), Some(1..3));
            assert_eq!(
                p.text_for_range(1..3, &mut None, window, cx).as_deref(),
                Some("🦀")
            );
            p.replace_and_mark_text_in_range(Some(1..3), "e\u{301}", None, window, cx);
            assert_eq!(p.ime_selection(), Some(3..3));
            p.replace_text_in_range(Some(0..1), "あ", window, cx);
            assert_eq!(p.rows[0].last().unwrap().text, "あe\u{301}文");
            assert!(p.marked_text_range(window, cx).is_none());
        });
    });
}

#[gpui::test]
fn pixel_reporting_sends_device_pixels_and_motion_within_a_cell(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    pane.update(cx, |pane, _| {
        let layout = pane.host.layout.as_mut().unwrap();
        layout.cell = size(px(10.), px(20.));
        let origin = layout.content.origin;
        let sample = |x, y| {
            pane.pointer_at(origin + point(px(x), px(y)))
                .report
                .unwrap()
        };
        let first = sample(13., 25.);
        let second = sample(14.6, 25.);
        assert_eq!(first.cell, second.cell);
        assert_eq!(first.pixel, Some([26, 50]));
        assert_eq!(second.pixel, Some([29, 50]));
        assert_eq!(sample(900., 500.).pixel, Some([1599, 119]));
    });
}

#[gpui::test]
fn clicks_on_rows_sliding_out_of_view_select_nothing(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let at = pane.update(cx, |p, _| {
        let (bounds, cell) = p.geometry().unwrap();
        p.host.slide.offset = 0.75;
        let at = bounds.origin + point(px(1.), cell.height * 0.25);
        assert!(p.pointer_at(at).text.is_none());
        p.host.reclaim = true;
        at
    });
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    pane.read_with(cx, |p, _| {
        assert_eq!(p.host.events.last().unwrap().text.unwrap().row, 0);
    });
}

#[gpui::test]
fn a_consumed_release_keeps_modifiers_and_finishes_at_the_last_sample_once(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let start = point(px(30.), px(40.));
    let button = MouseButton::Left;
    let modifiers = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let header = point(px(40.), px(8.));
    cx.simulate_mouse_down(header, button, modifiers);
    pane.read_with(cx, |p, _| {
        assert!(!p.host.selecting);
        assert_eq!(p.host.events, []);
    });
    cx.simulate_mouse_up(header, button, modifiers);
    for end in [
        point(px(40.), px(8.)),
        point(px(50.), px(48.)),
        point(px(-5.), px(-2.)),
    ] {
        pane.update(cx, |p, _| p.host.events.clear());
        cx.simulate_mouse_down(start, button, Modifiers::default());
        cx.simulate_mouse_up(end, button, modifiers);
        pane.read_with(cx, |p, _| {
            assert!(!p.host.selecting);
            let events = &p.host.events;
            assert_eq!(events.len(), 3);
            assert_eq!(events[1].action, MouseAction::Motion { held: Some(button) });
            assert_eq!(events[2].action, MouseAction::Release { button });
            for ev in &events[1..] {
                assert_eq!(ev.position, end);
                assert_eq!(ev.modifiers, modifiers);
            }
        });
    }
}

#[gpui::test]
fn lost_release_fresh_press_and_deactivation_cancel_without_a_release(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let start = point(px(30.), px(40.));
    let button = MouseButton::Left;
    let mods = Modifiers::default();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.simulate_mouse_down(start, button, mods);
    cx.simulate_mouse_move(start, None, mods);
    cx.simulate_mouse_move(start, None, mods);
    cx.simulate_mouse_down(start, button, mods);
    cx.simulate_mouse_down(start, button, mods);
    cx.deactivate_window();
    pane.read_with(cx, |p, _| {
        assert!(!p.host.selecting);
        assert_eq!(p.host.cancelled, 3);
        assert!(
            !p.host
                .events
                .iter()
                .any(|ev| matches!(ev.action, MouseAction::Release { .. }))
        );
    });
}

#[gpui::test]
fn dragging_the_thumb_scrolls_history_without_selecting_text(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let (start, end) = pane.read_with(cx, |p, _| {
        let bounds = p.geometry().unwrap().0;
        (
            point(bounds.right() - px(3.), bounds.bottom() - px(4.)),
            point(bounds.right() - px(3.), bounds.top() + px(2.)),
        )
    });
    let mods = Modifiers::default();
    let button = MouseButton::Left;
    cx.simulate_mouse_move(start, None, mods);
    cx.simulate_mouse_down(start, button, mods);
    cx.simulate_mouse_move(end, button, mods);
    let samples = pane.read_with(cx, |p, _| p.host.scroll.clone());
    assert!(samples.len() >= 2 && samples.last() > samples.first());
    cx.simulate_mouse_up(point(px(10.), px(5.)), button, mods);
    pane.read_with(cx, |p, _| {
        assert_eq!(p.host.ends, 1);
        assert_eq!(p.host.cancelled, 0);
        assert_eq!(p.host.scroll, samples);
        assert!(!p.host.selecting);
    });
}

#[gpui::test]
fn a_new_thumb_press_and_covered_motion_each_cancel_only_an_active_selection(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let thumb = pane.read_with(cx, |p, _| {
        let bounds = p.geometry().unwrap().0;
        point(bounds.right() - px(3.), bounds.bottom() - px(4.))
    });
    let text = point(px(30.), px(40.));
    let button = MouseButton::Left;
    let mods = Modifiers::default();
    cx.simulate_mouse_move(thumb, None, mods);
    cx.simulate_mouse_down(text, button, mods);
    cx.simulate_mouse_down(thumb, button, mods);
    pane.read_with(cx, |p, _| {
        assert!(!p.host.selecting && !p.host.scroll.is_empty());
        assert_eq!(p.host.cancelled, 1);
    });
    cx.simulate_mouse_up(thumb, button, mods);
    cx.simulate_mouse_down(text, button, mods);
    pane.update(cx, |p, _| {
        assert!(p.host.selecting);
        p.host.covered = true;
    });
    for _ in 0..3 {
        cx.simulate_mouse_move(text, button, mods);
    }
    pane.read_with(cx, |p, _| {
        assert!(!p.host.selecting);
        assert_eq!(p.host.cancelled, 2);
    });
}

#[gpui::test]
fn losing_a_thumb_grab_skips_only_the_motion_that_ended_it(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let thumb = pane.read_with(cx, |p, _| {
        let bounds = p.geometry().unwrap().0;
        point(bounds.right() - px(3.), bounds.bottom() - px(4.))
    });
    let text = point(px(30.), px(40.));
    let mods = Modifiers::default();
    cx.simulate_mouse_move(thumb, None, mods);
    cx.simulate_mouse_down(thumb, MouseButton::Left, mods);
    cx.simulate_mouse_move(text, MouseButton::Left, mods);
    pane.update(cx, |p, _| {
        assert!(p.host.scroll.len() >= 2);
        p.host.events.clear();
    });
    cx.simulate_mouse_move(text, None, mods);
    pane.read_with(cx, |p, _| {
        assert_eq!(p.host.ends, 1);
        assert_eq!(p.host.events, []);
    });
    cx.simulate_mouse_move(text, None, mods);
    pane.read_with(cx, |p, _| {
        assert_eq!(p.host.ends, 1);
        assert_eq!(p.host.events.len(), 1);
        assert!(matches!(
            p.host.events[0].action,
            MouseAction::Motion { held: None }
        ));
    });
}
