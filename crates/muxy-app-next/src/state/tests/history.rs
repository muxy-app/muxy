#![allow(clippy::float_cmp)]

use super::super::scroll::{Prompt, Scroll};
use super::*;
use muxy_app_core::{settings::TerminalAction::*, terminal::HistoryRequest};
use muxy_client::RunGrid;
use muxy_protocol::{HistoryCursor, HistoryPage, MetadataEvent};
use rune::{Key, Mods};

pub(super) fn page(start: u16, count: u16, next: u64) -> HistoryPage {
    HistoryPage {
        rows: (0..count)
            .map(|index| Row {
                index,
                runs: vec![run(&(start + index).to_string())],
            })
            .collect(),
        total_rows: 900,
        next: (next != 0).then_some(HistoryCursor(next)),
        screen: None,
        prompts: Vec::new(),
        graphics: None,
        links: None,
    }
}

fn recent() -> RunGrid {
    let mut grid = RunGrid::from_saved(screen());
    grid.replace_history(page(700, 200, 42));
    grid
}

fn setup() -> (Harness, PaneId) {
    let (state, id) = terminal();
    let mut h = ready(state, &[42]);
    h.session(viewport(id));
    let mut reply = attached(id, session(42), 1, false);
    if let Update::Attached { attachment, .. } = &mut reply {
        attachment.terminal.grid = recent();
    }
    h.local(reply);
    (h, id)
}

fn request(h: &mut Harness, before: u64) -> HistoryRequest {
    let mut work = h.sent(LOCAL).filter_map(|w| match w {
        Work::History {
            channel: Some(ChannelId(1)),
            request,
            session: s,
            ..
        } if s == session(42) => Some(request),
        _ => None,
    });
    let r = work.next().expect("history page");
    assert_eq!(
        (r.before, r.max_rows),
        (HistoryCursor(before), if before == 0 { 200 } else { 500 })
    );
    assert!(work.next().is_none());
    r
}

fn respond(h: &mut Harness, request: HistoryRequest, result: Result<HistoryPage, ClientError>) {
    h.local(Update::History {
        pane: h.active(),
        request,
        result,
    });
}

#[test]
fn saved_history_waits_for_a_viewport_and_adopts_the_pending_read() {
    let (state, id) = terminal();
    let mut h = ready(state, &[42]);
    h.desktop.model.pane_runtime.entry(id).or_default().retained = true;
    h.project(ProjectCmd::Refresh);
    assert!(sent!(h, Work::ReadSaved { pane, .. } if pane == id));
    h.local(Update::Saved {
        pane: id,
        result: Ok(screen()),
    });
    assert!(!sent!(h, Work::History { .. }));
    h.session(viewport(id));
    let recent = h
        .sent(LOCAL)
        .find_map(|work| match work {
            Work::History {
                channel: None,
                session: s,
                request,
                ..
            } if s == session(42) => Some(request),
            _ => None,
        })
        .expect("saved history");
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollPageUp));
    assert!(!sent!(h, Work::History { .. }));
    respond(&mut h, recent, Ok(page(700, 200, 42)));
    assert_eq!(h.runtime(id).scroll.offset, f64::from(SIZE.rows));
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollBottom));
    assert!(h.runtime(id).grid().expect("saved").history_fresh);
}

#[test]
fn top_pages_in_order_and_bottom_cancels_the_outstanding_read() {
    let (mut h, id) = setup();
    let top = Msg::TerminalBinding(Win::Main, id, ScrollTop);
    h.send(top);
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollPageUp));
    let first = request(&mut h, 42);
    assert_eq!(h.runtime(id).scroll.offset, 200.0);
    respond(&mut h, first, Ok(page(200, 500, 7)));
    let next = request(&mut h, 7);
    assert_ne!(first.token, next.token);
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollBottom));
    respond(&mut h, next, Ok(page(0, 200, 0)));
    assert!(h.runtime(id).scroll.view.is_none());
}

#[test]
fn reattach_retries_the_missed_page_and_prepend_preserves_the_visible_rows() {
    let (mut h, id) = setup();
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollTop));
    let old = request(&mut h, 42);
    let tab = h.state().pane_tab(id).expect("tab");
    h.tab(TabCmd::New);
    h.tab(TabCmd::Select(tab));
    h.session(viewport(id));
    h.attached(LOCAL, id, session(42), false);
    let pending = request(&mut h, 42);
    assert_ne!(old.token, pending.token);
    respond(&mut h, old, Ok(page(0, 200, 0)));
    assert_eq!(h.runtime(id).scroll.pending, Some(pending));
    let pane = h.desktop.model.pane_runtime.get_mut(&id).expect("pane");
    pane.scroll.wanted = 200.0;
    respond(&mut h, pending, Ok(page(200, 500, 7)));
    let p = h.runtime(id);
    let grid = p.displayed().expect("history");
    assert_eq!(
        grid.content_row(p.start(grid)).expect("first row"),
        [run("700")]
    );
    assert!(p.scroll.pending.is_none());
}

#[test]
fn stale_cursor_restarts_once_and_clear_drops_pending_history() {
    let (mut h, id) = setup();
    let stale = |h: &mut Harness, request| {
        respond(h, request, Err(rejected(ErrorCode::StaleHistoryCursor)));
    };
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollTop));
    let first = request(&mut h, 42);
    stale(&mut h, first);
    let refresh = request(&mut h, 0);
    respond(&mut h, refresh, Ok(page(700, 200, 99)));
    let next = request(&mut h, 99);
    stale(&mut h, next);
    assert!(h.runtime(id).scroll.pending.is_none());
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollTop));
    let pending = request(&mut h, 99);
    h.send(Msg::TerminalBinding(Win::Main, id, SelectAll));
    assert!(h.runtime(id).selection.is_some());
    let mut frame = row_frame(2, 0, "cleared");
    frame.reset = true;
    h.event(
        LOCAL,
        ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        },
    );
    respond(&mut h, pending, Ok(page(200, 500, 7)));
    assert!(h.runtime(id).scroll.view.is_none());
    assert!(h.runtime(id).grid().expect("live").history.is_empty());
    assert!(h.runtime(id).selection.is_none());
}

#[test]
fn same_count_invalidates_recent_rows_and_failed_or_empty_reads_unfreeze() {
    let (mut h, id) = setup();
    h.event(
        LOCAL,
        ClientEvent::Metadata {
            channel: ChannelId(1),
            event: MetadataEvent::History { total_rows: 900 },
        },
    );
    let mut empty = page(0, 0, 0);
    empty.total_rows = 0;
    for result in [Err(rejected(ErrorCode::HistoryUnavailable)), Ok(empty)] {
        h.send(Msg::TerminalBinding(Win::Main, id, ScrollPageUp));
        let r = request(&mut h, 0);
        respond(&mut h, r, result);
        assert!(h.runtime(id).scroll.view.is_none());
    }
    h.send(Msg::TerminalBinding(Win::Main, id, ScrollPageUp));
    let r = request(&mut h, 0);
    let mut fresh = page(700, 200, 42);
    let mut saved = screen();
    saved.rows[0].runs = vec![run("replacement")];
    fresh.screen = Some(saved);
    respond(&mut h, r, Ok(fresh));
    assert_eq!(
        h.runtime(id).displayed().expect("snapshot").row_text(0),
        "replacement"
    );
}

#[test]
fn prompt_navigation_crosses_pages_and_output_excludes_the_prompt() {
    let mut grid = recent();
    grid.prompts = [5, 200].into();
    let mut scroll = Scroll::default();
    scroll.jump(&grid, Prompt::Previous, 200);
    assert_eq!(scroll.resolve(24), None);
    assert_eq!(scroll.offset, 195.0);
    for operation in [Prompt::Previous, Prompt::Output(Some(-198))] {
        let mut s = Scroll::default();
        s.jump(&grid, operation, 2);
        assert_eq!(s.resolve(24), Some(HistoryCursor(42)));
        let mut older = page(200, 500, 7);
        older.prompts = vec![490];
        s.receive(HistoryCursor(42), Ok(older));
        assert_eq!(s.resolve(24), None);
        if matches!(operation, Prompt::Previous) {
            assert_eq!(s.offset, 210.0);
            s.jump(&grid, Prompt::Next, 490);
            s.resolve(24);
            assert_eq!(s.offset, 195.0);
            s.jump(&grid, Prompt::Next, 505);
            s.resolve(24);
            assert!(s.view.is_none());
        } else {
            assert_eq!(s.output, Some((-209, -196)));
        }
    }
}

#[test]
fn page_keys_jump_immediately_and_output_only_follows_when_enabled() {
    let (mut h, id, ..) = with_history(0);
    let size = h.rt.state.model.size(id);
    let mods = if cfg!(target_os = "macos") {
        Mods::CMD
    } else {
        Mods::SHIFT
    };
    let edge = input::shortcut(muxy_core::shortcuts::ShortcutId::ScrollToBottom);
    for (key, m, expected) in [
        (Key::PageUp, mods, f64::from(size.rows)),
        (Key::PageDown, mods, 0.0),
        (Key::Home, edge, 200.0),
        (Key::End, edge, 0.0),
        (Key::PageUp, mods, f64::from(size.rows)),
    ] {
        input::tap(&mut h, key, m);
        assert_eq!(input::runtime(&mut h).scroll.offset, expected);
    }
    let before = isolation::rendered_row(&h, id, 0);
    assert_eq!(before, (900 - size.rows).to_string());
    for follow in [false, true] {
        h.rt.state.model.terminal.options.scroll_on_output = follow;
        let mut frame = row_frame(u64::from(follow) + 1, 0, "new output");
        frame.size = size;
        h.post(Msg::ingress(
            LOCAL,
            1,
            Update::Event(ClientEvent::Frame {
                channel: ChannelId(1),
                frame,
            }),
        ));
        h.frame(Duration::ZERO);
        assert_eq!(
            isolation::rendered_row(&h, id, 0),
            if follow { "new output" } else { &before }
        );
    }
}

#[test]
fn reattach_respects_resize_and_follow_preference_even_for_identical_rows() {
    for (resize, follow, output, kept) in [
        (false, false, true, true),
        (false, true, false, true),
        (false, true, true, false),
        (true, false, false, false),
    ] {
        let grid = recent();
        let mut scroll = Scroll::default();
        scroll.move_to(&grid, 1.0);
        let mut next = recent();
        next.size.cols += u16::from(resize);
        next.history_total += u64::from(output);
        let screen = Screen::Live(
            super::super::Epoch {
                server: LOCAL,
                generation: 1,
            },
            muxy_client::AttachedTerminal::new(ChannelId(2), next),
        );
        scroll.reattach(Some(&grid), &screen, follow);
        assert_eq!(scroll.view.is_some(), kept);
    }
}

pub(super) fn with_history(next: u64) -> (crate::test_support::Headless, PaneId, f32, f32, f32) {
    let mut h = input::focused();
    let id = active(&h.rt.state.model.state);
    let (x, y) = input::grid_origin(&h);
    let runtime = input::runtime(&mut h);
    let frame = runtime.viewport.expect("viewport");
    let Some(Screen::Live(_, t)) = &mut runtime.screen else {
        unreachable!()
    };
    let mut history = page(700, 200, next);
    if next == 0 {
        history.total_rows = 200;
    }
    t.grid.replace_history(history);
    (
        h,
        id,
        x - frame.x,
        y - frame.y,
        f32::from(frame.cell.height),
    )
}

#[test]
fn trackpad_and_momentum_follow_pixel_deltas_and_reuse_shifted_rows() {
    use rune::{
        GesturePhase::{Began, Ended, Moved},
        WheelEvent,
    };
    let (mut h, id, x, y, ch) = with_history(0);
    h.rt.state.model.terminal.options.scroll_precision = 2.0;
    let mut previous = None;
    for (phase, momentum, rows, expected) in [
        (Began, false, 0.25, 0.5),
        (Moved, false, 0.25, 1.0),
        (Ended, false, 0.0, 1.0),
        (Began, true, 0.5, 2.0),
        (Moved, true, 0.125, 2.25),
        (Ended, true, 0.0, 2.25),
    ] {
        h.rt.wheel_event(
            WheelEvent::new(0.0, rows * ch)
                .precise(true)
                .phase(phase)
                .momentum(momentum)
                .at(x + 30.0, y + 30.0),
        );
        h.frame(Duration::from_millis(16));
        assert_eq!(input::runtime(&mut h).scroll.offset, expected);
        let paint = &h.rt.state.paint[&(Win::Main, id)];
        if expected == 1.0 {
            previous = Some(paint.row(0));
        }
        if expected == 2.0 {
            assert!(std::rc::Rc::ptr_eq(
                &paint.row(1),
                previous.as_ref().expect("old row")
            ));
        }
    }
    h.frame(Duration::from_secs(2));
    assert_eq!(input::runtime(&mut h).scroll.offset, 2.25);
    assert_eq!(isolation::rendered_row(&h, id, 0), "897");
}

#[test]
fn fractional_motion_debounces_then_catches_up_to_live_output() {
    let (mut h, id, x, y, ch) = with_history(0);
    for _ in 0..3 {
        h.rt.wheel_xy(x + 20.0, y + 20.0, 0.0, ch / 4.0);
        h.frame(Duration::from_millis(95));
        assert!(h.rt.state.model.scrolled(id));
    }
    let mut frame = row_frame(2, 0, "fresh");
    frame.size = h.rt.state.model.size(id);
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        }),
    ));
    h.frame(Duration::ZERO);
    assert_eq!(isolation::rendered_row(&h, id, 0), "899");
    h.frame(Duration::from_millis(210));
    assert_eq!(isolation::rendered_row(&h, id, 0), "fresh");
}

#[test]
fn mouse_notches_ease_to_scaled_target_and_typing_obeys_follow_preference() {
    let (mut h, id, x, y, _) = with_history(0);
    h.rt.state.model.terminal.options.scroll_discrete = 4.0;
    let tick = rune::WheelEvent::new(0.0, 12.0)
        .ticks(Some(1.0))
        .notch(true)
        .at(x + 20.0, y + 20.0);
    h.rt.wheel_event(tick);
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(40));
    let offset = input::runtime(&mut h).scroll.offset;
    assert!(offset > 0.0 && offset < 4.0, "{offset}");
    h.rt.wheel_event(tick);
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(150));
    assert_eq!(input::runtime(&mut h).scroll.offset, 8.0);
    for follow in [false, true] {
        h.rt.state.model.terminal.options.scroll_on_keystroke = follow;
        input::tap(&mut h, Key::Text("x".into()), Mods::NONE);
        assert_eq!(h.rt.state.model.scrolled(id), !follow);
    }
    h.rt.wheel_event(tick.ticks(Some(100.0)));
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(150));
    assert_eq!(input::runtime(&mut h).scroll.offset, 200.0);
    h.rt.wheel_event(tick.ticks(Some(-1.0)));
    input::tap(
        &mut h,
        Key::End,
        input::shortcut(muxy_core::shortcuts::ShortcutId::ScrollToBottom),
    );
    h.frame(Duration::from_millis(150));
    assert!(!h.rt.state.model.scrolled(id));
}

#[test]
fn thumb_drag_captures_outside_the_pane_and_pages_beyond_loaded_rows() {
    let (mut h, id, left, top, _) = with_history(42);
    let f = h.rt.state.model.frame(id).expect("frame");
    let x = left + f.width - 5.0;
    let bottom = top + f.height - 4.0;
    h.rt.pointer_move(x, bottom);
    h.frame(Duration::ZERO);
    h.rt.pointer_down(x, bottom);
    h.rt.pointer_move(x - 100.0, top - 50.0);
    h.frame(Duration::ZERO);
    assert_eq!(input::runtime(&mut h).scroll.offset, 200.0);
    assert_eq!(input::runtime(&mut h).scroll.wanted, 900.0);
    assert!(input::runtime(&mut h).selection.is_none());
    assert!(
        h.requests.borrow()[&LOCAL].try_iter().any(
            |(_, w)| matches!(w,Work::History {request,..} if request.before==HistoryCursor(42))
        )
    );
    h.rt.pointer_move(x, bottom + 80.0);
    h.rt.pointer_up(x, bottom + 80.0);
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.scrolled(id));
    h.rt.pointer_move(x, top + 30.0);
    h.frame(Duration::ZERO);
    h.rt.pointer_down(x, top + 30.0);
    h.rt.pointer_up(x, top + 30.0);
    h.frame(Duration::ZERO);
    assert_eq!(input::runtime(&mut h).scroll.offset, f64::from(f.size.rows));
}

#[test]
fn scrollbar_leaves_pointer_input_alone_without_history_or_a_connection() {
    let (mut h, id, ..) = with_history(0);
    let frame = h.rt.state.model.frame(id).expect("frame");
    let edge = [frame.width - 4.0, 30.0];
    let captures = |h: &mut crate::test_support::Headless| {
        h.rt.state.model.scrollbar_input(
            id,
            super::super::mouse::Pointer::Hover(0.0),
            edge,
            &mut Vec::new(),
        )
    };
    assert!(captures(&mut h));
    input::modes(
        &mut h,
        muxy_protocol::InputModes {
            mouse_tracking: true,
            ..Default::default()
        },
    );
    assert!(!captures(&mut h));
    input::modes(&mut h, muxy_protocol::InputModes::default());
    input::runtime(&mut h).freeze();
    assert!(!captures(&mut h));
    let mut empty = input::focused();
    let pane = active(&empty.rt.state.model.state);
    assert!(!empty.rt.state.model.scrollbar_input(
        pane,
        super::super::mouse::Pointer::Hover(0.0),
        edge,
        &mut Vec::new()
    ));
}

#[test]
fn alternate_scroll_bypasses_the_thumb_and_shift_reads_history_locally() {
    let (mut h, id, left, top, ch) = with_history(0);
    let f = h.rt.state.model.frame(id).expect("frame");
    let (x, y) = (left + f.width - 4.0, top + 30.0);
    let mut term = muxy_terminal::Terminal::new(f.size, 0).expect("terminal");
    term.feed(b"\x1b[?1049h\x1b[?1h");
    input::modes(&mut h, term.input_modes().expect("alternate"));
    h.rt.pointer_move(x, y);
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x, y);
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.scrolled(id));
    let wheel = rune::WheelEvent::new(0.0, ch).precise(true).at(x, y);
    h.rt.wheel_event(wheel.mods(Mods::SHIFT));
    h.frame(Duration::ZERO);
    assert!(h.rt.state.model.scrolled(id));
    assert_eq!(input::encoded(&h, &mut term), b"");
    h.rt.wheel_event(wheel);
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.scrolled(id));
    assert_eq!(input::encoded(&h, &mut term), b"\x1bOA\x1bOA\x1bOA");
}

#[test]
fn live_animation_preserves_outgoing_order_caps_lag_and_drops_stale_rows() {
    let mut h = input::focused();
    let id = active(&h.rt.state.model.state);
    let size = h.rt.state.model.size(id);
    let show =
        |h: &mut crate::test_support::Headless, first: u16, total: Option<u64>, prompt: bool| {
            let post = |event| h.post(Msg::ingress(LOCAL, 1, Update::Event(event)));
            let channel = ChannelId(1);
            if let Some(total_rows) = total {
                post(ClientEvent::Metadata {
                    channel,
                    event: MetadataEvent::History { total_rows },
                });
            }
            let mut frame = row_frame(u64::from(first), 0, "");
            frame.size = size;
            frame.rows = page(first, size.rows, 0).rows;
            if first == 0 {
                for row in &mut frame.rows[1..] {
                    row.runs.clear();
                }
            }
            if prompt {
                frame.rows[4].runs = vec![run("redrawn prompt")];
            }
            post(ClientEvent::Frame { channel, frame });
            h.frame(Duration::ZERO);
            isolation::rendered_row(h, id, 0)
        };
    assert_eq!(show(&mut h, 1, None, false), "1");
    assert_eq!(show(&mut h, 2, Some(1), false), "2");
    h.rt.state.model.terminal.options.output_scroll_animation = true;
    assert_eq!(show(&mut h, 0, None, false), "0");
    assert_eq!(show(&mut h, 0, Some(1), false), "0");
    assert!(!h.rt.state.paint[&(Win::Main, id)].sliding());
    assert_eq!(show(&mut h, 3, None, false), "3");
    assert_eq!(show(&mut h, 5, Some(3), true), "3");
    assert_eq!(isolation::rendered_row(&h, id, 1), "4");
    let (x, y) = input::grid_origin(&h);
    let ch = f32::from(input::runtime(&mut h).viewport.expect("grid").cell.height);
    for (row, want) in [(0.5, None), (2.5, Some("5"))] {
        for _ in 0..3 {
            h.rt.pointer_down(x + 1.0, y + row * ch);
            h.rt.pointer_up(x + 1.0, y + row * ch);
            h.frame(Duration::ZERO);
        }
        assert_eq!(input::runtime(&mut h).selected_text().as_deref(), want);
    }
    assert_eq!(show(&mut h, 8, Some(3), false), "4");
    assert_eq!(isolation::rendered_row(&h, id, 3), "7");
    assert_eq!(show(&mut h, 100, Some(4), false), "100");
    assert_eq!(show(&mut h, 101, Some(5), false), "100");
    h.frame(Duration::from_millis(150));
    assert_eq!(isolation::rendered_row(&h, id, 0), "101");
    assert_eq!(show(&mut h, 102, Some(0), false), "102");
    assert_eq!(show(&mut h, 103, Some(500), false), "103");
    h.rt.state
        .model
        .servers
        .get_mut(&LOCAL)
        .expect("local")
        .agents
        .insert(session(42));
    assert_eq!(show(&mut h, 104, Some(501), false), "104");
    h.rt.state
        .model
        .servers
        .get_mut(&LOCAL)
        .expect("local")
        .agents
        .clear();
    input::modes(
        &mut h,
        muxy_protocol::InputModes {
            mouse_tracking: true,
            ..Default::default()
        },
    );
    assert_eq!(show(&mut h, 105, Some(502), false), "105");
}

#[test]
fn horizontal_swipe_cycles_once_across_tabs_but_diagonal_scrolls() {
    use rune::{
        GesturePhase::{Began, Moved},
        WheelEvent,
    };
    let (mut h, first, x, y, _) = with_history(0);
    let wheel = |h: &mut crate::test_support::Headless, dx, dy, phase, momentum, time, enabled| {
        h.rt.state.model.terminal.options.swipe_switches_tabs = enabled;
        h.rt.wheel_event(
            WheelEvent::new(dx, dy)
                .precise(true)
                .phase(phase)
                .momentum(momentum)
                .time(Some(time))
                .at(x + 30.0, y + 30.0),
        );
        h.frame(Duration::from_millis(16));
        active(&h.rt.state.model.state)
    };
    assert_eq!(wheel(&mut h, -120.0, 0.0, Began, false, 0.0, false), first);
    assert_eq!(wheel(&mut h, -110.0, 80.0, Began, false, 0.1, true), first);
    assert!(input::runtime(&mut h).scroll.offset > 0.0);
    h.post(Msg::Tab(Win::Main, TabCmd::New));
    h.frame(Duration::ZERO);
    let second = active(&h.rt.state.model.state);
    h.post(Msg::Tab(Win::Main, TabCmd::Cycle(false)));
    h.frame(Duration::ZERO);
    assert_eq!(wheel(&mut h, -70.0, 0.0, Began, false, 0.2, true), first);
    assert_eq!(wheel(&mut h, -30.0, 0.0, Moved, false, 0.3, true), second);
    assert_eq!(wheel(&mut h, -150.0, 0.0, Began, true, 0.4, true), second);
    assert_eq!(wheel(&mut h, 110.0, 0.0, Moved, false, 0.9, true), first);
}
