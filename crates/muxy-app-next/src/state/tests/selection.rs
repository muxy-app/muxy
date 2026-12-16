use super::input::{grid_origin, runtime, shortcut, tap};
use super::*;
use crate::test_support::Headless;
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Key, Mods, PhysicalInput};

pub(super) fn show(h: &mut Headless, seq: u64, lines: &[&str]) {
    let mut frame = row_frame(seq, 0, "");
    frame.size = runtime(h).viewport.expect("frame").size;
    frame.rows = (0..)
        .zip(lines)
        .map(|(index, text)| Row {
            index,
            runs: vec![run(text)],
        })
        .collect();
    if seq == 2 {
        frame.rows[0].runs[0].style.bold = true;
    }
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        }),
    ));
    h.frame(Duration::ZERO);
}

fn fixture() -> (Headless, f32, f32, f32, f32) {
    let mut h = input::focused();
    show(&mut h, 1, &["a_b/c_d e-f  ", "second row  ", "third"]);
    let (x, y) = grid_origin(&h);
    let cell = runtime(&mut h).viewport.expect("viewport").cell;
    let (cw, ch) = (f32::from(cell.width), f32::from(cell.height));
    (h, x + cw * 0.2, y + ch * 0.5, cw, ch)
}

fn copy(h: &mut Headless) -> Option<String> {
    tap(h, Key::Command('c'), shortcut(Id::Copy));
    h.rt.take_copy_request().map(|t| t.to_string())
}

#[test]
fn words_follow_current_settings_in_both_directions_and_triple_click_takes_the_line() {
    let (mut h, x, y, cw, _) = fixture();
    for (chars, clicked, dragged) in [
        ("/-_", "a_b/c_d", "a_b/c_d e-f"),
        ("_", "a_b", "a_b/c_d e-"),
        ("", "b", "b/c_d e-"),
    ] {
        h.rt.state.model.terminal.options.selection_word_chars = chars.into();
        for (a, b) in [(2.0, 9.0), (9.0, 2.0)] {
            let (start, end) = (x + a * cw, x + b * cw);
            h.rt.pointer_down(start, y);
            h.rt.pointer_up(start, y);
            h.frame(Duration::from_millis(40));
            h.rt.pointer_down(start, y);
            h.frame(Duration::ZERO);
            if start < end {
                assert_eq!(runtime(&mut h).selected_text().as_deref(), Some(clicked));
            }
            h.rt.pointer_move(end, y);
            h.rt.pointer_up(end, y);
            assert_eq!(copy(&mut h).as_deref(), Some(dragged));
        }
    }
    for _ in 0..3 {
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.frame(Duration::from_millis(40));
    }
    assert_eq!(copy(&mut h).as_deref(), Some("a_b/c_d e-f"));
    tap(&mut h, Key::Command('a'), shortcut(Id::TextInputSelectAll));
    assert!(
        copy(&mut h)
            .expect("all")
            .starts_with("a_b/c_d e-f\nsecond row\nthird\n")
    );
}

#[test]
fn block_shift_and_clear_preferences_are_independent() {
    let (mut h, x, y, cw, ch) = fixture();
    h.rt.state.model.settings.clipboard.copy_on_select = true;
    h.rt.state.model.terminal.options.selection_clear_on_copy = true;
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    h.rt.pointer_down(x + 5.0 * cw, y + ch);
    h.rt.pointer_move(x + cw, y);
    h.rt.pointer_up(x + cw, y);
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.take_copy_request().as_deref(), Some("_b/c\necon"));
    assert_eq!(copy(&mut h).as_deref(), Some("_b/c\necon"));
    assert!(runtime(&mut h).selection.is_none());
    let opts = &mut h.rt.state.model.terminal.options;
    opts.copy_on_select = Some(false);
    opts.selection_clear_on_copy = false;
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x + cw, y);
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::SHIFT));
    h.rt.pointer_down(x + 6.0 * cw, y + ch);
    h.rt.pointer_up(x + 6.0 * cw, y + ch);
    h.frame(Duration::ZERO);
    assert!(h.rt.take_copy_request().is_none());
    tap(&mut h, Key::Text("x".into()), Mods::NONE);
    assert_eq!(copy(&mut h).as_deref(), Some("a_b/c_d e-f\nsecond"));
    h.rt.state.model.terminal.options.selection_clear_on_typing = true;
    tap(&mut h, Key::Text("x".into()), Mods::NONE);
    assert!(copy(&mut h).is_none());
}

#[test]
fn reporting_reserves_shift_drag_and_redraws_preserve_only_unchanged_text() {
    let (mut h, x, y, cw, _) = fixture();
    input::modes(
        &mut h,
        muxy_protocol::InputModes {
            mouse_tracking: true,
            ..Default::default()
        },
    );
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::SHIFT));
    h.rt.pointer_down(x, y);
    h.rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    h.rt.pointer_move(x + 3.0 * cw, y);
    show(&mut h, 2, &["a_b changed"]);
    h.rt.pointer_up(x + 5.0 * cw, y);
    assert_eq!(copy(&mut h).as_deref(), Some("a_b c"));
    show(&mut h, 3, &["a_b c"]);
    assert_eq!(copy(&mut h).as_deref(), Some("a_b c"));
    assert!(
        !h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(w, Work::Mouse(..)))
    );
    show(&mut h, 4, &["a_b x"]);
    assert!(copy(&mut h).is_none());
}

#[test]
fn edge_drag_pages_extends_after_reply_and_keeps_history_down_to_the_screen() {
    let (mut h, id, _, _, ch) = history::with_history(42);
    let (x, y) = grid_origin(&h);
    let f = runtime(&mut h).viewport.expect("frame");
    let end = x + 3.0 * f32::from(f.cell.width);
    h.rt.wheel_xy(x + 1.0, y + ch, 0.0, 195.0 * ch);
    h.frame(Duration::ZERO);
    h.rt.pointer_down(x + 1.0, y + ch);
    h.rt.pointer_move(end, y - 8.0 * ch);
    let tick = Duration::from_millis(55);
    for _ in 0..4 {
        h.frame(tick);
    }
    let request = runtime(&mut h).scroll.pending.expect("page");
    assert_eq!(request.before, muxy_protocol::HistoryCursor(42));
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::History {
            pane: id,
            request,
            result: Ok(history::page(200, 500, 0)),
        },
    ));
    h.frame(Duration::ZERO);
    assert_eq!(runtime(&mut h).selection.expect("extended").head.row, -205);
    h.frame(tick);
    assert_eq!(runtime(&mut h).selection.expect("extended").head.row, -210);
    h.rt.pointer_up(end, y - 8.0 * ch);
    h.frame(Duration::ZERO);
    h.rt.pointer_down(x + 1.0, y + ch * 0.5);
    let bottom = y + f.height + ch * 5.0;
    h.rt.pointer_move(end, bottom);
    for _ in 0..44 {
        h.frame(tick);
    }
    h.rt.pointer_move(end, y - 8.0 * ch);
    h.frame(tick);
    h.frame(tick);
    assert_eq!(runtime(&mut h).selection.expect("reversed").head.row, -5);
    h.rt.pointer_move(end, bottom);
    h.frame(tick);
    h.frame(tick);
    h.rt.pointer_up(end, bottom);
    h.frame(Duration::from_secs(1));
    let selected = runtime(&mut h).selection.expect("held");
    assert_eq!(
        selected.head.row,
        isize::try_from(f.size.rows).expect("height") - 1
    );
    assert!(copy(&mut h).expect("text").starts_with("690\n691\n692"));
}

#[test]
fn blur_cancels_edge_drag_and_release_rearms_fractional_settling_unless_text_changed() {
    let (mut h, id, _, _, ch) = history::with_history(0);
    let Some(Screen::Live(_, t)) = &mut runtime(&mut h).screen else {
        unreachable!()
    };
    t.grid.rows[0] = vec![run("alpha")];
    let (x, y) = grid_origin(&h);
    let x = x + 1.0;
    let end = x + 5.0 * f32::from(runtime(&mut h).viewport.expect("frame").cell.width);
    let wait = Duration::from_millis(300);
    h.rt.pointer_down(x, y + ch);
    h.rt.pointer_move(end, y - 5.0 * ch);
    h.frame(Duration::ZERO);
    h.rt.window_focus(false);
    h.frame(wait);
    assert!(!h.rt.state.model.scrolled(id));
    assert!(runtime(&mut h).drag.is_none());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    for changed in [false, true] {
        h.rt.wheel_xy(x, y + ch, 0.0, ch / 4.0);
        h.frame(Duration::ZERO);
        assert!(h.rt.state.model.scrolled(id), "wheel {changed}");
        h.rt.pointer_down(x, y + ch * 0.5);
        h.frame(Duration::ZERO);
        assert!(runtime(&mut h).drag.is_some(), "down {changed}");
        h.frame(wait);
        assert!(h.rt.state.model.scrolled(id));
        h.rt.pointer_up(end, y + ch * 0.5);
        h.frame(Duration::ZERO);
        if changed {
            show(&mut h, 2, &["other"]);
        }
        h.frame(wait);
        assert_eq!(h.rt.state.model.scrolled(id), changed);
        assert_eq!(copy(&mut h).as_deref(), Some("alpha"));
    }
}

#[test]
fn output_uses_the_cursor_or_clicked_prompt_and_excludes_commands() {
    let (mut h, x, y, ..) = fixture();
    show(
        &mut h,
        2,
        &["$ first", "one", "$ second", "two", "three", "$ "],
    );
    let Some(Screen::Live(_, t)) = &mut runtime(&mut h).screen else {
        unreachable!()
    };
    t.grid.prompts = [0, 2, 5].into();
    t.grid.cursor.row = 5;
    t.grid.history_fresh = true;
    h.rt.update(|_, tx| tx.dispatch_action(Id::SelectCommandOutput.name()));
    h.frame(Duration::ZERO);
    assert_eq!(copy(&mut h).as_deref(), Some("two\nthree"));
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    h.frame(Duration::ZERO);
    h.rt.resolve_popup(Some(Id::SelectCommandOutput.name()))
        .expect("context command");
    h.frame(Duration::ZERO);
    assert_eq!(runtime(&mut h).selected_text().as_deref(), Some("one"));
}

#[test]
fn copy_output_waits_for_the_prompt_in_older_history() {
    let (mut h, id, ..) = history::with_history(42);
    let Some(Screen::Live(_, t)) = &mut runtime(&mut h).screen else {
        unreachable!()
    };
    t.grid.cursor.row = 0;
    t.grid.prompts = [200].into();
    h.rt.update(|_, tx| tx.dispatch_action(Id::SelectCommandOutput.name()));
    h.frame(Duration::ZERO);
    let request = runtime(&mut h).scroll.pending.expect("page");
    h.frame(Duration::from_millis(300));
    let mut page = history::page(200, 500, 7);
    page.prompts = vec![498];
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::History {
            pane: id,
            request,
            result: Ok(page),
        },
    ));
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(300));
    h.rt.state.model.terminal.options.selection_clear_on_copy = true;
    assert_eq!(
        copy(&mut h).as_deref(),
        Some(
            (699..900)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join("\n")
                .as_str()
        )
    );
    h.frame(Duration::from_millis(300));
    assert!(!h.rt.state.model.scrolled(id));
}

#[test]
fn only_live_bounded_clipboard_writes_bypass_copy_preferences() {
    let mut h = input::focused();
    for (enabled, live) in [(false, true), (true, true), (true, false)] {
        if !live {
            runtime(&mut h).freeze();
        }
        h.rt.state.model.terminal.options.copy_on_select = Some(enabled);
        for text in [
            "remote".to_owned(),
            String::new(),
            "x".repeat(muxy_protocol::MAX_CLIPBOARD_TEXT + 1),
        ] {
            let expected = (live && text == "remote").then_some("remote");
            h.post(Msg::ingress(
                LOCAL,
                1,
                Update::Event(ClientEvent::Metadata {
                    channel: ChannelId(1),
                    event: muxy_protocol::MetadataEvent::ClipboardWrite(text),
                }),
            ));
            h.frame(Duration::ZERO);
            assert_eq!(h.rt.take_copy_request().as_deref(), expected);
        }
    }
}

#[cfg(unix)]
#[test]
#[ignore = "Needs a private MUXY_DIR with server.sock and a test-shell marker"]
fn copy_across_live_history() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (mut rt, id) = input::live_shell()?;
    let mut started = false;
    let mut scrolled = false;
    for _ in 0..500 {
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.01);
        let Some(p) = rt.state.model.pane_runtime.get(&id) else {
            continue;
        };
        let Some(g) = p.displayed() else { continue };
        let Some(frame) = p.viewport else { continue };
        let (cw, ch) = (f32::from(frame.cell.width), f32::from(frame.cell.height));
        let key = format!("grid-{id}");
        let Some([x, y, ..]) = rt
            .elements()
            .iter()
            .find(|e| e.key.as_ref() == Some(&key))
            .map(|e| e.rect)
        else {
            continue;
        };
        if !started {
            rt.paste("seq 1 800; sleep 6");
            rt.key(Key::Enter.into());
            rt.key_up(Key::Enter.into());
            started = true;
        } else if !scrolled && (0..g.rows.len()).any(|i| g.row_text(i).trim() == "800") {
            rt.wheel_xy(x + cw, y + ch, 0.0, 10.0 * ch);
            scrolled = true;
        } else if scrolled && p.scroll.pending.is_none() && p.scroll.offset >= 10.0 {
            let first = g.row_text(0).trim().parse::<u16>()?;
            rt.pointer_down(x + 1.0, y + 7.5 * ch);
            rt.pointer_move(x + 3.0 * cw, y + 13.5 * ch);
            rt.pointer_up(x + 3.0 * cw, y + 13.5 * ch);
            rt.frame(0.0);
            rt.key(rune::KeyEvent {
                key: Key::Command('c'),
                mods: shortcut(Id::Copy),
            });
            rt.frame(0.0);
            let text = rt
                .take_copy_request()
                .ok_or("no clipboard write")?
                .to_string();
            assert_eq!(
                text,
                (first - 3..=first + 3)
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            let p = &rt.state.model.pane_runtime[&id];
            let selected = p.selection.ok_or("selection")?;
            assert_eq!((selected.anchor.row, selected.head.row), (-3, 3));
            let g = p.displayed().ok_or("screen")?;
            let capture = (g.size, g.cursor, &g.history, &g.rows, text);
            let path = std::path::PathBuf::from(std::env::var("MUXY_DIR")?).join("selection.json");
            std::fs::write(path, serde_json::to_vec(&capture)?)?;
            return Ok(());
        }
    }
    Err(format!("missing numbered rows, started={started}, scrolled={scrolled}").into())
}
