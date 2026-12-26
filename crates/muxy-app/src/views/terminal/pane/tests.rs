mod autoscroll;
mod bindings;
mod header;
mod images;
mod links;
mod scrollbar;
mod selection;
mod sequences;
mod server_input;
mod session_size;
mod settle;

use super::*;
use muxy_protocol::{Cursor, Modes, Row, Run, Style};
use muxy_ui::runtime::{self, AppContext, Entity, TestAppContext, point, size};
use std::cell::RefCell;
use std::rc::Rc;

fn row(index: u16, text: &str) -> Row {
    Row {
        index,
        runs: vec![Run {
            text: text.into(),
            width: u16::try_from(text.len()).unwrap(),
            style: Style::default(),
        }],
    }
}

fn grid() -> RunGrid {
    RunGrid {
        graphics: muxy_protocol::Graphics::default(),
        prompts: std::collections::BTreeSet::default(),
        prompt_state: muxy_client::ScreenPrompts::default(),
        links: muxy_client::ScreenLinks::default(),
        size: Size { cols: 20, rows: 3 },
        rows: ["alpha beta", "second row", "prompt"]
            .into_iter()
            .enumerate()
            .map(|(index, text)| row(u16::try_from(index).unwrap(), text).runs)
            .collect(),
        cursor: Cursor {
            shape: muxy_protocol::CursorShape::default(),
            row: 2,
            col: 6,
            visible: true,
        },
        modes: Modes::default(),
        history: vec![row(0, "history row")].into(),
        history_cursor: None,
        history_total: 1,
        history_fresh: true,
    }
}

fn attach_screen(pane: &mut TerminalPane, server: ServerId) {
    pane.grid = pane.grid.take().map(|screen| {
        Screen::Attached(
            server,
            AttachedTerminal::new(ChannelId(1), screen.into_grid()),
        )
    });
}

fn prepare_mouse(pane: &mut TerminalPane) {
    pane.grid = Some(Screen::Detached(grid()));
    attach_screen(pane, ServerId::local());
    pane.state = PaneState::Live;
    pane.viewport = Some(Size { cols: 20, rows: 3 });
    pane.session_size = None;
    pane.geometry = Some((
        Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(60.0))),
        size(px(10.0), px(20.0)),
    ));
    pane.cell_height = 20.0;
}

fn live_pane(cx: &mut Context<TerminalPane>) -> TerminalPane {
    let mut pane = TerminalPane::new(
        Palette::new(true),
        muxy_app_core::settings::TerminalSettings::default(),
        cx,
    );
    prepare_mouse(&mut pane);
    pane
}

fn scrollback_pane(rows: u16, cx: &mut Context<TerminalPane>) -> TerminalPane {
    let mut pane = live_pane(cx);
    let grid = pane.grid.as_mut().unwrap();
    grid.history = (0..rows)
        .map(|index| row(index, &index.to_string()))
        .collect();
    grid.history_total = u64::from(rows);
    pane
}

fn record<T: 'static>(
    pane: &Entity<TerminalPane>,
    cx: &mut TestAppContext,
    pick: impl Fn(&PaneEvent) -> Option<T> + 'static,
) -> Rc<RefCell<Vec<T>>> {
    let events = Rc::new(RefCell::new(Vec::new()));
    cx.update(|cx| {
        let events = events.clone();
        cx.subscribe(pane, move |_, event, _| {
            if let Some(value) = pick(event) {
                events.borrow_mut().push(value);
            }
        })
        .detach();
    });
    events
}

fn input_bytes(event: &PaneEvent) -> Option<Vec<u8>> {
    match event {
        PaneEvent::Input(_, bytes) => Some(bytes.clone()),
        _ => None,
    }
}

fn mouse_event(event: &PaneEvent) -> Option<MouseEvent> {
    match event {
        PaneEvent::Mouse(_, event) => Some(*event),
        _ => None,
    }
}

fn history_request(event: &PaneEvent) -> Option<HistoryRequest> {
    match event {
        PaneEvent::History(request) => Some(*request),
        _ => None,
    }
}

#[muxy_ui::test]
fn keyboard_dispatch_respects_option_settings_and_text_input(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let pane = live_pane(cx);
        pane.focus.focus(window, cx);
        pane
    });
    let input = record(&pane, cx, input_bytes);
    cx.simulate_keystrokes("a shift-b space ctrl-c ctrl-left alt-left alt-f5");
    assert_eq!(
        input.borrow().concat(),
        if cfg!(target_os = "macos") {
            b"aB \x03\x1b[1;5D\x1bb\x1b[15;3~".as_slice()
        } else {
            b"aB \x03\x1b[1;5D\x1b[1;3D\x1b[15;3~".as_slice()
        }
    );
    for (setting, expected) in [
        (muxy_app_core::settings::OptionAsAlt::True, "\x1bb"),
        (
            muxy_app_core::settings::OptionAsAlt::False,
            if cfg!(target_os = "macos") {
                "∫"
            } else {
                "\x1bb"
            },
        ),
    ] {
        input.borrow_mut().clear();
        cx.update(|window, cx| {
            pane.update(cx, |pane, _| pane.terminal.macos_option_as_alt = setting);
            window.dispatch_keystroke(
                runtime::Keystroke {
                    key: "b".into(),
                    key_char: Some("∫".into()),
                    modifiers: runtime::Modifiers {
                        alt: true,
                        ..runtime::Modifiers::default()
                    },
                },
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(input.borrow().concat(), expected.as_bytes());
    }
    input.borrow_mut().clear();
    for (chord, text) in [("e", "e"), ("alt-b", "∫")] {
        let mut keystroke = runtime::Keystroke::parse_with_os(chord, crate::OS).unwrap();
        keystroke.key_char = Some(text.into());
        cx.simulate_event(runtime::KeyDownEvent {
            prefer_character_input: false,
            keystroke,
            is_held: true,
        });
    }
    cx.run_until_parked();
    assert_eq!(
        input.borrow().concat(),
        if cfg!(target_os = "macos") {
            "e∫"
        } else {
            "e\x1bb"
        }
        .as_bytes()
    );
    input.borrow_mut().clear();
    pane.update(cx, |pane, cx| pane.set_state(PaneState::Disconnected, cx));
    cx.simulate_keystrokes("a ctrl-c alt-left enter");
    assert!(input.borrow().is_empty());
}

#[muxy_ui::test]
fn clipboard_images_reach_tuis_without_changing_the_clipboard(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = live_pane(cx);
        pane.grid.as_mut().unwrap().modes.bracketed_paste = true;
        pane.focus.focus(window, cx);
        pane
    });
    cx.update(|_, cx| {
        cx.bind_keys([runtime::KeyBinding::new(
            "cmd-v",
            muxy_ui::text_input::Paste,
            Some(crate::shortcuts::TERMINAL_PANE),
        )]);
    });
    let input = record(&pane, cx, input_bytes);
    let image = runtime::ClipboardItem::new_image(&runtime::Image::from_bytes(
        runtime::ImageFormat::Png,
        vec![1, 2, 3],
    ));
    cx.update(|_, cx| cx.write_to_clipboard(image.clone()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v cmd-shift-v ctrl-v ctrl-shift-v"
    } else {
        "cmd-v ctrl-shift-v ctrl-v ctrl-shift-v"
    });
    assert_eq!(input.borrow().concat(), b"\x16\x16\x16\x16");
    assert_eq!(cx.update(|_, cx| cx.read_from_clipboard()), Some(image));
    input.borrow_mut().clear();
    pane.update(cx, TerminalPane::paste_clipboard);
    assert_eq!(input.borrow().concat(), b"\x16");
    input.borrow_mut().clear();
    cx.update(|_, cx| {
        cx.write_to_clipboard(runtime::ClipboardItem::new_string("one\ntwo".into()));
    });
    cx.simulate_keystrokes("cmd-v ctrl-v");
    assert_eq!(input.borrow().concat(), b"\x1b[200~one\rtwo\x1b[201~\x16");
    input.borrow_mut().clear();
    pane.update(cx, |pane, _| {
        pane.terminal.keybindings.bindings.insert(
            "alt-p".parse().unwrap(),
            muxy_app_core::settings::TerminalAction::Paste,
        );
    });
    cx.simulate_keystrokes("alt-p");
    assert_eq!(input.borrow().concat(), b"\x1b[200~one\rtwo\x1b[201~");
    input.borrow_mut().clear();
    pane.update(cx, |pane, cx| pane.set_state(PaneState::Disconnected, cx));
    cx.simulate_keystrokes("cmd-v cmd-shift-v alt-p shift-enter");
    assert!(input.borrow().is_empty());
}

#[muxy_ui::test]
fn live_clipboard_metadata_writes_bounded_text_independent_of_copy_on_select(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    cx.update(|_, cx| {
        cx.write_to_clipboard(runtime::ClipboardItem::new_string("baseline".into()));
        pane.update(cx, |pane, cx| {
            pane.copy_on_select = false;
            pane.metadata(MetadataEvent::ClipboardWrite("first".into()), cx);
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("first".into())
        );
        pane.update(cx, |pane, cx| {
            pane.copy_on_select = true;
            pane.metadata(MetadataEvent::ClipboardWrite("second".into()), cx);
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("second".into())
        );
        pane.update(cx, |pane, cx| {
            pane.metadata(MetadataEvent::ClipboardWrite(String::new()), cx);
            pane.metadata(
                MetadataEvent::ClipboardWrite("x".repeat(muxy_protocol::MAX_CLIPBOARD_TEXT + 1)),
                cx,
            );
            pane.state = PaneState::Disconnected;
            pane.metadata(MetadataEvent::ClipboardWrite("disconnected".into()), cx);
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("second".into())
        );
    });
}

#[muxy_ui::test]
fn composition_preedit_stays_local_and_commit_sends_utf8_once(cx: &mut TestAppContext) {
    use muxy_ui::terminal::TerminalInput as _;
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let pane = live_pane(cx);
        pane.focus.focus(window, cx);
        pane
    });
    let input = record(&pane, cx, input_bytes);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.replace_and_mark_text_in_range(None, "😀に", Some(2..3), window, cx);
            assert_eq!(pane.marked_text_range(window, cx), Some(0..3));
            assert_eq!(
                pane.selected_text_range(false, window, cx).unwrap().range,
                2..3
            );
            let mut actual = None;
            assert_eq!(
                pane.text_for_range(0..2, &mut actual, window, cx)
                    .as_deref(),
                Some("😀")
            );
            assert_eq!(actual, Some(0..2));
            pane.replace_and_mark_text_in_range(Some(2..3), "日本", Some(1..1), window, cx);
            assert_eq!(pane.composition.text, "😀日本");
            assert_eq!(
                pane.selected_text_range(false, window, cx).unwrap().range,
                3..3
            );
            let bounds = pane
                .bounds_for_range(0..4, Bounds::default(), window, cx)
                .unwrap();
            assert_eq!(bounds.origin, point(px(60.0), px(40.0)));
            pane.terminal_key_down(
                &runtime::KeyDownEvent {
                    prefer_character_input: false,
                    keystroke: runtime::Keystroke::parse("enter").unwrap(),
                    is_held: false,
                },
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert!(input.borrow().is_empty());
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.replace_text_in_range(None, "😀日本", window, cx);
            assert_eq!(pane.marked_text_range(window, cx), None);
        });
    });
    cx.run_until_parked();
    assert_eq!(&*input.borrow(), &["😀日本".as_bytes().to_vec()]);
    input.borrow_mut().clear();
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.replace_and_mark_text_in_range(None, "é", Some(1..1), window, cx);
            pane.unmark_text(window, cx);
            pane.unmark_text(window, cx);
            assert_eq!(pane.composition.text, "");
        });
    });
    cx.run_until_parked();
    assert_eq!(&*input.borrow(), &["é".as_bytes().to_vec()]);
    input.borrow_mut().clear();
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.replace_and_mark_text_in_range(None, "cancelled", None, window, cx);
            pane.replace_and_mark_text_in_range(None, "", None, window, cx);
            pane.unmark_text(window, cx);
            assert_eq!(pane.composition.text, "");
            pane.set_state(PaneState::Disconnected, cx);
            pane.replace_text_in_range(None, "lost", window, cx);
            pane.replace_and_mark_text_in_range(None, "lost", None, window, cx);
            assert_eq!(pane.composition.text, "");
        });
    });
    cx.run_until_parked();
    assert!(input.borrow().is_empty());
}

fn searchable_pane(window: &mut Window, cx: &mut Context<TerminalPane>) -> TerminalPane {
    let mut pane = TerminalPane::new(
        Palette::new(true),
        muxy_app_core::settings::TerminalSettings::default(),
        cx,
    );
    let mut grid = grid();
    grid.history = (0..200).map(|index| row(index, "alpha")).collect();
    grid.history_total = grid.history.len() as u64;
    pane.grid = Some(Screen::Detached(grid));
    pane.state = PaneState::Live;
    let theme = muxy_ui::theme::Theme::from_scheme(&muxy_ui::theme::ColorScheme::default());
    pane.open_find(
        &Rc::new(theme),
        muxy_ui::theme::Metrics::new(1.0),
        window,
        cx,
    );
    pane
}

#[muxy_ui::test]
fn same_count_history_metadata_refreshes_cached_rows_without_a_frame(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    let requests = record(&pane, cx, history_request);
    pane.update(cx, |pane, cx| {
        pane.metadata(MetadataEvent::History { total_rows: 1 }, cx);
        assert!(!pane.grid.as_ref().unwrap().history_fresh);
        pane.scroll_rows(1.0, cx);
        assert!(pane.scroll.view.as_ref().unwrap().history.is_empty());
    });
    cx.run_until_parked();
    assert_eq!(requests.borrow().len(), 1);
    let request = requests.borrow()[0];
    assert_eq!(request.before, muxy_protocol::HistoryCursor(0));
    pane.update(cx, |pane, cx| {
        pane.receive_history(
            request,
            Ok(HistoryPage {
                links: None,
                prompts: Vec::new(),
                rows: vec![row(0, "new history")],
                next: None,
                total_rows: 1,
                screen: None,
                graphics: None,
            }),
            cx,
        );
        let view = pane.scroll.view.as_ref().unwrap();
        assert!(view.history_fresh);
        assert_eq!(view.history.front(), Some(&row(0, "new history")));
    });
}

#[muxy_ui::test]
fn search_accepts_delayed_replies_during_continuous_frames(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(searchable_pane);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    let request = pane.update(cx, |pane, cx| {
        let find = pane.find.as_mut().unwrap();
        find.results.query = "alpha".into();
        let request = find.results.restart().unwrap();
        attach_screen(pane, ServerId::local());
        pane.apply(
            &ScreenFrame {
                size: pane.grid.as_ref().unwrap().size,
                graphics: None,
                seq: 1,
                reset: false,
                rows: vec![row(0, "alpha")],
                cursor: pane.grid.as_ref().unwrap().cursor,
                modes: Modes::default(),
            },
            cx,
        );
        request
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    pane.update(cx, |pane, cx| {
        let grid = pane.grid.as_ref().unwrap();
        let history = grid.history_total;
        let visible = u64::from(grid.size.rows);
        let reply = muxy_protocol::SearchPage {
            matches: vec![muxy_protocol::SearchMatch {
                row: history,
                start: 0,
                end: 5,
            }],
            next: None,
            total_rows: history,
            scanned_rows: history + visible,
        };
        pane.receive_search(&request, Ok(reply), cx);
        let results = &pane.find.as_ref().unwrap().results;
        assert_eq!(results.counter(), "1 of 1");
        assert_eq!(
            results
                .highlights(
                    pane.grid.as_ref().unwrap(),
                    usize::try_from(history).unwrap()
                )
                .len(),
            1
        );
    });
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.find.as_ref().unwrap().results.counter(), "0 of 0…");
    });
}

#[muxy_ui::test]
fn reporting_tracks_buttons_clamps_positions_and_deduplicates_motion(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let reported = record(&pane, cx, |event| match event {
        PaneEvent::Mouse(channel, event) => {
            assert_eq!(*channel, ChannelId(1));
            Some(*event)
        }
        _ => None,
    });
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.input_modes.mouse_tracking = true;
            pane.mouse_move(
                &runtime::MouseMoveEvent {
                    position: point(px(250.0), px(5.0)),
                    ..runtime::MouseMoveEvent::default()
                },
                cx,
            );
            for button in MouseButton::all() {
                pane.mouse_down(
                    &runtime::MouseDownEvent {
                        button,
                        position: point(px(13.0), px(25.0)),
                        ..runtime::MouseDownEvent::default()
                    },
                    window,
                    cx,
                );
                let motion = runtime::MouseMoveEvent {
                    position: point(px(45.0), px(25.0)),
                    pressed_button: Some(button),
                    ..runtime::MouseMoveEvent::default()
                };
                pane.mouse_move(&motion, cx);
                pane.mouse_move(&motion, cx);
                pane.mouse_up(
                    &runtime::MouseUpEvent {
                        button,
                        position: point(px(500.0), px(500.0)),
                        modifiers: runtime::Modifiers {
                            shift: true,
                            ..runtime::Modifiers::default()
                        },
                        ..runtime::MouseUpEvent::default()
                    },
                    window,
                    cx,
                );
            }
            assert!(pane.selection.is_none());
            assert_eq!(pane.held_buttons, []);
        });
    });
    cx.run_until_parked();
    let events = reported.borrow();
    assert_eq!(events.len(), 9, "side buttons stay with the app");
    let reported_buttons = MouseButton::all()
        .into_iter()
        .filter(|button| !matches!(button, MouseButton::Navigate(_)));
    for (events, button) in events.as_chunks::<3>().0.iter().zip(reported_buttons) {
        assert_eq!(
            events.iter().map(|event| event.action).collect::<Vec<_>>(),
            [
                MouseAction::Press,
                MouseAction::Motion,
                MouseAction::Release
            ]
        );
        assert!(
            events
                .iter()
                .all(|event| event.button == Some(mouse_button(button)))
        );
        assert_eq!((events[0].column, events[0].row), (1, 1));
        assert_eq!((events[1].column, events[1].row), (4, 1));
        assert_eq!((events[2].column, events[2].row), (19, 2));
        assert!(events[2].modifiers.shift);
    }
}

#[muxy_ui::test]
fn pixel_reporting_sends_device_pixels_and_motion_within_a_cell(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let reported = record(&pane, cx, mouse_event);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.sent_cell_size = Some((
                ChannelId(1),
                muxy_protocol::CellSize {
                    width: 20,
                    height: 40,
                },
            ));
            pane.input_modes.mouse_tracking = true;
            pane.input_modes.mouse_pixels = true;
            let move_to = |pane: &mut TerminalPane, x: f32, cx: &mut Context<TerminalPane>| {
                pane.mouse_move(
                    &runtime::MouseMoveEvent {
                        position: point(px(x), px(25.0)),
                        ..runtime::MouseMoveEvent::default()
                    },
                    cx,
                );
            };
            move_to(pane, 13.0, cx);
            move_to(pane, 14.6, cx);
            move_to(pane, 14.6, cx);
            pane.mouse_down(
                &runtime::MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(500.0), px(500.0)),
                    ..runtime::MouseDownEvent::default()
                },
                window,
                cx,
            );
            pane.input_modes.mouse_pixels = false;
            move_to(pane, 16.0, cx);
            move_to(pane, 17.0, cx);
        });
    });
    cx.run_until_parked();
    let events = reported.borrow();
    assert_eq!(
        events
            .iter()
            .map(|event| (event.action, event.column, event.row, event.pixel))
            .collect::<Vec<_>>(),
        [
            (MouseAction::Motion, 1, 1, Some([26, 50])),
            (MouseAction::Motion, 1, 1, Some([29, 50])),
            (MouseAction::Press, 19, 2, Some([399, 119])),
            (MouseAction::Motion, 1, 1, None),
        ]
    );
}

#[muxy_ui::test]
fn shift_selection_stays_local_until_release_and_can_be_copied(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let reported = record(&pane, cx, mouse_event);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.input_modes.mouse_tracking = true;
            pane.mouse_down(
                &runtime::MouseDownEvent {
                    position: point(px(0.0), px(5.0)),
                    click_count: 1,
                    modifiers: runtime::Modifiers {
                        shift: true,
                        ..runtime::Modifiers::default()
                    },
                    ..runtime::MouseDownEvent::default()
                },
                window,
                cx,
            );
            pane.mouse_move(
                &runtime::MouseMoveEvent {
                    position: point(px(50.0), px(5.0)),
                    pressed_button: Some(MouseButton::Left),
                    ..runtime::MouseMoveEvent::default()
                },
                cx,
            );
            pane.mouse_up(
                &runtime::MouseUpEvent {
                    position: point(px(50.0), px(5.0)),
                    ..runtime::MouseUpEvent::default()
                },
                window,
                cx,
            );
            pane.copy(&muxy_ui::text_input::Copy, window, cx);
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("alpha")
            );
            assert_eq!(pane.held_buttons, []);
        });
    });
    cx.run_until_parked();
    assert!(reported.borrow().is_empty());
}

#[muxy_ui::test]
fn wheel_routes_by_modes_preserves_fractions_and_shift_uses_history(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    let reported = record(&pane, cx, mouse_event);
    pane.update(cx, |pane, cx| {
        let mut wheel = runtime::ScrollEvent {
            position: point(px(15.0), px(5.0)),
            delta: runtime::ScrollDelta::Lines(point(0.0, 1.0)),
            ..runtime::ScrollEvent::default()
        };
        pane.mouse_wheel(&wheel, cx);
        assert!(pane.scroll.view.is_some());
        for modes in [
            InputModes {
                mouse_tracking: true,
                ..InputModes::default()
            },
            InputModes {
                alternate_scroll: true,
                ..InputModes::default()
            },
        ] {
            pane.metadata(MetadataEvent::InputModes(modes), cx);
            pane.scroll_to_bottom(cx);
            wheel.delta = runtime::ScrollDelta::Pixels(point(px(0.0), px(8.0)));
            for _ in 0..3 {
                pane.mouse_wheel(&wheel, cx);
            }
            assert!(pane.scroll.view.is_none());
            wheel.delta = runtime::ScrollDelta::Lines(point(0.0, -2.0));
            pane.mouse_wheel(&wheel, cx);
            wheel.modifiers.shift = true;
            wheel.delta = runtime::ScrollDelta::Lines(point(0.0, 1.0));
            pane.mouse_wheel(&wheel, cx);
            assert!(pane.scroll.view.is_some());
            wheel.modifiers.shift = false;
            pane.mouse_wheel(&wheel, cx);
            assert!(pane.scroll.view.is_none());
        }
    });
    cx.run_until_parked();
    let events = reported.borrow();
    assert_eq!(events.len(), 8);
    for chunk in events.as_chunks::<4>().0 {
        assert_eq!(
            chunk.iter().map(|event| event.scroll).collect::<Vec<_>>(),
            [
                Some(ScrollDirection::Up),
                Some(ScrollDirection::Down),
                Some(ScrollDirection::Down),
                Some(ScrollDirection::Up),
            ]
        );
        assert!(chunk.iter().all(|event| event.action == MouseAction::Scroll
            && event.button.is_none()
            && event.column == 1
            && event.row == 0));
    }
}

#[muxy_ui::test]
fn horizontal_swipe_navigates_only_when_enabled_and_leaves_vertical_scrolling(
    cx: &mut TestAppContext,
) {
    let mut results = Vec::new();
    for (enabled, switched) in [(false, &[][..]), (true, &[true][..])] {
        let pane = cx.new(|cx| {
            let mut terminal = muxy_app_core::settings::TerminalSettings::default();
            terminal.options.swipe_switches_tabs = enabled;
            TerminalPane::new(Palette::new(true), terminal, cx)
        });
        let events = record(&pane, cx, |event| match event {
            PaneEvent::Navigate(forward) => Some(*forward),
            _ => None,
        });
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            let swipe = |dx: f32, dy: f32, phase| runtime::ScrollEvent {
                position: point(px(15.0), px(5.0)),
                delta: runtime::ScrollDelta::Pixels(point(px(dx), px(dy))),
                touch_phase: phase,
                ..runtime::ScrollEvent::default()
            };
            pane.mouse_wheel(&swipe(0.0, 0.0, runtime::TouchPhase::Started), cx);
            for _ in 0..12 {
                pane.mouse_wheel(&swipe(-12.0, 0.0, runtime::TouchPhase::Moved), cx);
            }
            results.push(pane.scroll.view.is_some());
            pane.mouse_wheel(&swipe(0.0, 0.0, runtime::TouchPhase::Started), cx);
            for _ in 0..12 {
                pane.mouse_wheel(&swipe(0.0, 30.0, runtime::TouchPhase::Moved), cx);
            }
            results.push(pane.scroll.view.is_some());
        });
        cx.run_until_parked();
        assert_eq!(*events.borrow(), switched, "swipe enabled: {enabled}");
    }
    assert_eq!(results, [false, true, false, true]);
}

#[muxy_ui::test]
fn swipe_momentum_in_the_next_pane_does_not_navigate_again_and_diagonal_still_scrolls(
    cx: &mut TestAppContext,
) {
    let new_pane = |cx: &mut TestAppContext| {
        let pane = cx.new(|cx| {
            let mut terminal = muxy_app_core::settings::TerminalSettings::default();
            terminal.options.swipe_switches_tabs = true;
            TerminalPane::new(Palette::new(true), terminal, cx)
        });
        let switched = record(&pane, cx, |event| {
            matches!(event, PaneEvent::Navigate(_)).then_some(())
        });
        pane.update(cx, |pane, _| prepare_mouse(pane));
        (pane, switched)
    };
    let swipe = |dx: f32, dy: f32, phase| runtime::ScrollEvent {
        position: point(px(15.0), px(5.0)),
        delta: runtime::ScrollDelta::Pixels(point(px(dx), px(dy))),
        touch_phase: phase,
        ..runtime::ScrollEvent::default()
    };
    let (first, first_switches) = new_pane(cx);
    let (second, second_switches) = new_pane(cx);
    first.update(cx, |pane, cx| {
        pane.mouse_wheel(&swipe(0.0, 0.0, runtime::TouchPhase::Started), cx);
        for _ in 0..12 {
            pane.mouse_wheel(&swipe(-12.0, 0.0, runtime::TouchPhase::Moved), cx);
        }
    });
    second.update(cx, |pane, cx| {
        for _ in 0..30 {
            pane.mouse_wheel(&swipe(-12.0, 0.0, runtime::TouchPhase::Moved), cx);
        }
    });
    assert_eq!(
        (
            first_switches.borrow().len(),
            second_switches.borrow().len()
        ),
        (1, 0)
    );

    second.update(cx, |pane, cx| {
        pane.mouse_wheel(&swipe(0.0, 0.0, runtime::TouchPhase::Started), cx);
        for _ in 0..30 {
            pane.mouse_wheel(&swipe(10.0, 8.0, runtime::TouchPhase::Moved), cx);
        }
        assert!(pane.scroll.view.is_some());
    });
    assert_eq!(
        (
            first_switches.borrow().len(),
            second_switches.borrow().len()
        ),
        (1, 0)
    );
}

#[muxy_ui::test]
fn scaled_wheel_scrolling_stops_at_history_edges_and_moves_the_scroll_bar(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| scrollback_pane(8, cx));
    pane.update(cx, |pane, cx| {
        pane.terminal.options.scroll_discrete = 4.0;
        let mut wheel = runtime::ScrollEvent {
            position: point(px(15.0), px(5.0)),
            delta: runtime::ScrollDelta::Lines(point(0.0, 1.0)),
            ..runtime::ScrollEvent::default()
        };
        let revision = pane.scroll.revision;
        pane.mouse_wheel(&wheel, cx);
        assert_eq!(pane.scroll.offset.to_bits(), 4.0_f64.to_bits());
        assert_eq!(
            pane.scroll.pixel_remainder(20.0).to_bits(),
            0.0_f32.to_bits()
        );
        assert_ne!(pane.scroll.revision, revision);
        assert_eq!(
            pane.scroll.requested_pixels(20.0).to_bits(),
            80.0_f64.to_bits()
        );
        for _ in 0..2 {
            pane.mouse_wheel(&wheel, cx);
            assert_eq!(pane.scroll.offset.to_bits(), 8.0_f64.to_bits());
        }
        wheel.delta = runtime::ScrollDelta::Lines(point(0.0, -1.0));
        pane.mouse_wheel(&wheel, cx);
        assert_eq!(pane.scroll.offset.to_bits(), 4.0_f64.to_bits());
        for _ in 0..2 {
            pane.mouse_wheel(&wheel, cx);
            assert!(pane.scroll.view.is_none());
            assert_eq!(
                pane.scroll.pixel_remainder(20.0).to_bits(),
                0.0_f32.to_bits()
            );
        }
    });
}

#[muxy_ui::test]
fn attaching_again_keeps_a_scrolled_view_unless_the_terminal_moved_under_it(
    cx: &mut TestAppContext,
) {
    let pane = cx.new(live_pane);
    let quiet: fn(&mut RunGrid) = |_| {};
    let printed: fn(&mut RunGrid) = |grid| grid.rows[0] = row(0, "new output").runs;
    let repeated: fn(&mut RunGrid) = |grid| grid.history_total += 1;
    for (resized, scroll_on_output, output, kept) in [
        (false, false, printed, true),
        (false, true, quiet, true),
        (false, true, printed, false),
        (false, true, repeated, false),
        (true, false, quiet, false),
    ] {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.terminal.options.scroll_on_output = scroll_on_output;
            pane.scroll_rows(1.0, cx);
            let mut live = grid();
            output(&mut live);
            if resized {
                live.size.cols += 1;
                pane.viewport = Some(live.size);
            }
            pane.attach(
                ServerId::local(),
                Attachment {
                    terminal: AttachedTerminal::new(ChannelId(2), live),
                    server_input: false,
                    title: String::new(),
                    directory: ServerPath(Vec::new()),
                    process: None,
                },
                cx,
            );
            let reporting = InputModes {
                alternate_scroll: true,
                ..InputModes::default()
            };
            pane.metadata(MetadataEvent::InputModes(reporting), cx);
            assert_eq!(pane.scroll.view.is_some(), kept);
            pane.metadata(MetadataEvent::InputModes(InputModes::default()), cx);
            pane.metadata(MetadataEvent::InputModes(reporting), cx);
            assert!(pane.scroll.view.is_none());
        });
    }
}

#[muxy_ui::test]
fn focus_reports_require_the_mode_and_non_live_panes_drop_all_terminal_mouse_input(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let reported = record(&pane, cx, mouse_event);
    let input = record(&pane, cx, input_bytes);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.focus_changed(true, cx);
            pane.focus_changed(false, cx);
            pane.input_modes.focus_events = true;
            pane.focus_changed(true, cx);
            pane.focus_changed(false, cx);
            for state in [
                PaneState::Connecting,
                PaneState::Disconnected,
                PaneState::Exited {
                    reason: None,
                    unavailable: false,
                },
            ] {
                pane.set_state(state, cx);
                pane.input_modes = InputModes {
                    mouse_tracking: true,
                    alternate_scroll: true,
                    focus_events: true,
                    mouse_pixels: true,
                };
                pane.focus_changed(true, cx);
                pane.focus_changed(false, cx);
                pane.mouse_down(&runtime::MouseDownEvent::default(), window, cx);
                pane.mouse_move(&runtime::MouseMoveEvent::default(), cx);
                pane.mouse_up(&runtime::MouseUpEvent::default(), window, cx);
                pane.mouse_wheel(
                    &runtime::ScrollEvent {
                        delta: runtime::ScrollDelta::Lines(point(0.0, 1.0)),
                        ..runtime::ScrollEvent::default()
                    },
                    cx,
                );
            }
        });
    });
    cx.run_until_parked();
    assert!(reported.borrow().is_empty());
    assert_eq!(&*input.borrow(), &[b"\x1b[I".to_vec(), b"\x1b[O".to_vec()]);
}

#[muxy_ui::test]
fn composer_redraws_preserve_mouse_drag_and_completed_selection(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            let mut terminal =
                muxy_terminal::Terminal::new(pane.viewport.unwrap(), 0).expect("terminal");
            pane.mouse_down(
                &runtime::MouseDownEvent {
                    position: point(px(0.0), px(5.0)),
                    click_count: 1,
                    ..Default::default()
                },
                window,
                cx,
            );
            pane.mouse_move(
                &runtime::MouseMoveEvent {
                    position: point(px(50.0), px(5.0)),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                },
                cx,
            );
            let selection = pane.selection.expect("drag selection");
            for (index, redraw) in [
                "\x1b[?2026h\x1b[H\x1b[2K\x1b[1;31malpha\x1b[0m updated\x1b[?2026l",
                "\x1b[?2026h\x1b[H\x1b[2K\x1b[34mal\x1b[2mpha\x1b[0m another footer\x1b[?2026l",
                "\x1b[Homega",
            ]
            .into_iter()
            .enumerate()
            {
                terminal.feed(redraw.as_bytes());
                pane.apply(
                    &ScreenFrame {
                        size: pane.grid.as_ref().unwrap().size,
                        graphics: None,
                        seq: index as u64 + 1,
                        reset: false,
                        rows: terminal.screen().expect("redrawn rows"),
                        cursor: pane.grid.as_ref().unwrap().cursor,
                        modes: Modes::default(),
                    },
                    cx,
                );
                if index == 2 {
                    assert!(
                        pane.selection.is_none(),
                        "changed selected text clears selection"
                    );
                    continue;
                }
                assert_eq!(pane.selection, Some(selection));
                if index == 0 {
                    assert!(pane.selecting.is_some(), "redraw keeps the drag active");
                    pane.mouse_up(
                        &runtime::MouseUpEvent {
                            position: point(px(50.0), px(5.0)),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                }
                pane.copy_selection(cx);
                assert_eq!(
                    cx.read_from_clipboard().unwrap().text().as_deref(),
                    Some("alpha")
                );
            }
        });
    });
}
#[muxy_ui::test]
fn another_computers_terminal_gets_files_and_images_sent_and_asks_its_server_about_links(
    cx: &mut TestAppContext,
) {
    use crate::model::remote_files::Upload;
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let events = record(&pane, cx, |event| match event {
        PaneEvent::Input(_, bytes) => Some(format!("input {}", String::from_utf8_lossy(bytes))),
        PaneEvent::Upload(Upload::Files(paths)) => Some(format!("files {paths:?}")),
        PaneEvent::Upload(Upload::Image(bytes, extension)) => {
            Some(format!("image {} {extension}", bytes.len()))
        }
        PaneEvent::ResolveLink(candidate) => Some(format!("resolve {}", candidate.text)),
        _ => None,
    });
    let remote = ServerId::new();
    pane.update(cx, |pane, cx| {
        prepare_mouse(pane);
        attach_screen(pane, remote);
        pane.open_context = Some(muxy_app_core::opener::OpenContext {
            project: muxy_protocol::ProjectId::new(),
            pane: muxy_app_core::PaneId::new(),
            server: remote,
            directory: "/home/dev".into(),
            project_directory: "/home/dev".into(),
        });
        pane.drop_paths(&["/tmp/shot.png".into()], cx);
        let image = runtime::Image::from_bytes(runtime::ImageFormat::Png, b"\x89PNG".to_vec());
        cx.write_to_clipboard(runtime::ClipboardItem::new_image(&image));
        pane.paste_clipboard(cx);
        cx.write_to_clipboard(runtime::ClipboardItem::new_string("text".into()));
        pane.paste_clipboard(cx);
        pane.hover_link(point(px(10.0), px(5.0)), true, cx);
        assert!(pane.link_hover.target.is_none(), "its server answers later");
        pane.metadata(
            MetadataEvent::Links {
                seq: 0,
                rows: vec![muxy_protocol::LinkRow {
                    row: 1,
                    spans: vec![muxy_protocol::LinkSpan {
                        start: 0,
                        end: 6,
                        uri: "https://example.com".into(),
                    }],
                }],
            },
            cx,
        );
        pane.hover_link(point(px(10.0), px(25.0)), true, cx);
        assert_eq!(
            pane.link_hover.target,
            Some(muxy_app_core::opener::Target::Url(
                "https://example.com".into()
            )),
            "web links open here, without asking"
        );
        pane.set_state(PaneState::Disconnected, cx);
        attach_screen(pane, remote);
        pane.drop_paths(&["/tmp/ignored".into()], cx);
    });
    cx.run_until_parked();
    assert_eq!(
        *events.borrow(),
        [
            "files [\"/tmp/shot.png\"]",
            "image 4 png",
            "input text",
            "resolve alpha",
        ]
    );
}

#[muxy_ui::test]
fn command_click_on_rejected_candidates_preserves_selection_and_mouse_reporting(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let opened = record(&pane, cx, |event| match event {
        PaneEvent::OpenLink(target) => Some(target.clone()),
        _ => None,
    });
    cx.update(|window, cx| {
        for uri in [
            None,
            Some("javascript:alert(1)"),
            Some("file://remote/etc/hosts"),
            Some("https://example.com/"),
        ] {
            for reporting in [false, true] {
                pane.update(cx, |pane, cx| {
                    prepare_mouse(pane);
                    let rows = uri.map_or_default(|uri| {
                        vec![muxy_protocol::LinkRow {
                            row: 0,
                            spans: vec![muxy_protocol::LinkSpan {
                                start: 0,
                                end: 5,
                                uri: uri.into(),
                            }],
                        }]
                    });
                    pane.metadata(MetadataEvent::Links { seq: 0, rows }, cx);
                    pane.link_hover = super::super::links::Hover::default();
                    pane.input_modes.mouse_tracking = reporting;
                    pane.mouse_down(
                        &runtime::MouseDownEvent {
                            position: point(px(10.0), px(5.0)),
                            click_count: 2,
                            modifiers: runtime::Modifiers::secondary_key(cx),
                            ..runtime::MouseDownEvent::default()
                        },
                        window,
                        cx,
                    );
                    let link = uri == Some("https://example.com/");
                    assert_eq!(pane.link_hover.target.is_some(), link);
                    assert_eq!(pane.selection.is_some(), !link && !reporting);
                    assert_eq!(!pane.held_buttons.is_empty(), !link && reporting);
                    pane.mouse_up(
                        &runtime::MouseUpEvent {
                            position: point(px(10.0), px(5.0)),
                            modifiers: runtime::Modifiers::secondary_key(cx),
                            ..runtime::MouseUpEvent::default()
                        },
                        window,
                        cx,
                    );
                });
            }
        }
    });
    cx.run_until_parked();
    assert_eq!(
        *opened.borrow(),
        vec![muxy_app_core::opener::Target::Url("https://example.com/".into()); 2],
        "only the valid link opens, with or without mouse reporting"
    );
}

#[cfg(target_os = "macos")]
impl TerminalPane {
    pub(crate) fn check_picture(&self) {
        assert!(self.renderer.has_frame(9, 2));
        assert_eq!(
            self.displayed_grid()
                .expect("grid")
                .graphics
                .placements
                .len(),
            1
        );
    }

    pub(crate) fn check_thumb(&self, cx: &runtime::App) {
        assert!(
            self.scrollbar_thumb(cx.background_executor().now())
                .is_some()
        );
    }
}

#[test]
fn refreshing_find_discards_a_history_selection_before_the_page_arrives() {
    let mut app = TestAppContext::single();
    let (pane, cx) = app.add_window_view(searchable_pane);
    cx.run_until_parked();
    let requests = record(&pane, cx, history_request);
    pane.update(cx, |pane, cx| {
        attach_screen(pane, ServerId::local());
        pane.terminal.options.scroll_on_output = false;
        pane.scroll_to(2.0, cx);
        pane.select(
            Selection {
                anchor: Point { row: -1, column: 0 },
                head: Point { row: 0, column: 2 },
            },
            cx,
        );
        assert!(pane.selection.is_some());
        cx.write_to_clipboard(runtime::ClipboardItem::new_string("keep".into()));
    });
    cx.simulate_input("alpha");
    cx.run_until_parked();
    let request = *requests.borrow().last().expect("replacement page");
    pane.update(cx, |pane, cx| {
        assert!(pane.scroll.expects(request));
        assert!(pane.displayed_grid().unwrap().history.is_empty());
        assert!(pane.selection.is_none());
        let grid = pane.grid.as_ref().unwrap();
        pane.apply(
            &ScreenFrame {
                size: grid.size,
                cursor: grid.cursor,
                seq: 1,
                reset: false,
                graphics: None,
                rows: vec![row(0, "new output")],
                modes: Modes::default(),
            },
            cx,
        );
        assert!(pane.scroll.expects(request));
        pane.copy_selection(cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("keep")
        );
        assert!(pane.selection.is_none());
    });
}

#[test]
fn the_motion_that_ends_a_shift_selection_is_not_reported() {
    let mut app = TestAppContext::single();
    let (pane, cx) = app.add_window_view(|_, cx| live_pane(cx));
    cx.run_until_parked();
    let reported = record(&pane, cx, mouse_event);
    let (bounds, cell) = pane.update(cx, |pane, _| {
        pane.input_modes.mouse_tracking = true;
        pane.geometry.unwrap()
    });
    let at = |x| bounds.origin + point(cell.width * x, cell.height * 0.5);
    cx.simulate_mouse_down(
        at(1.),
        MouseButton::Left,
        runtime::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert!(pane.read_with(cx, |pane, _| pane.selecting.is_some()));
    cx.simulate_mouse_move(at(3.), None, runtime::Modifiers::default());
    assert!(pane.read_with(cx, |pane, _| pane.selecting.is_none()));
    assert_eq!(*reported.borrow(), []);
    cx.simulate_mouse_move(at(4.), None, runtime::Modifiers::default());
    assert_eq!(reported.borrow().len(), 1);
    assert_eq!(reported.borrow()[0].action, MouseAction::Motion);
}

#[test]
fn jumping_to_a_match_drops_selection_if_the_frozen_view_omits_stale_history() {
    let mut app = TestAppContext::single();
    let (pane, cx) = app.add_window_view(searchable_pane);
    cx.run_until_parked();
    pane.update(cx, |pane, cx| {
        pane.select(
            Selection {
                anchor: Point { row: -1, column: 0 },
                head: Point { row: 0, column: 2 },
            },
            cx,
        );
        assert!(pane.selection.is_some());
        let grid = pane.grid.as_mut().unwrap();
        grid.history_fresh = false;
        let results = &mut pane.find.as_mut().unwrap().results;
        results.total_rows = grid.history_total;
        results.matches = vec![muxy_protocol::SearchMatch {
            row: 0,
            start: 0,
            end: 1,
        }];
        results.current = Some(0);
        pane.reveal_match(cx);
        assert!(pane.scroll.view.as_ref().unwrap().history.is_empty());
        assert!(pane.selection.is_none());
    });
}

#[test]
fn editing_find_does_not_rescan_a_live_selection() {
    use crate::views::terminal::selection::ROW_SCANS;

    let mut app = TestAppContext::single();
    let (pane, cx) = app.add_window_view(searchable_pane);
    cx.run_until_parked();
    pane.update(cx, |pane, cx| {
        assert!(pane.scroll.view.is_none());
        pane.select(
            Selection {
                anchor: Point { row: 0, column: 0 },
                head: Point { row: 2, column: 4 },
            },
            cx,
        );
    });
    cx.run_until_parked();
    let scans = ROW_SCANS.get();
    assert!(scans > 0);
    cx.simulate_input("alpha");
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.find.as_ref().unwrap().results.query, "alpha");
        assert!(pane.selection.is_some());
        assert_eq!(ROW_SCANS.get(), scans);
    });
}
