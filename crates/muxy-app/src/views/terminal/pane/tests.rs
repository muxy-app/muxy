mod autoscroll;
mod bindings;
mod header;
mod images;
mod links;
mod scrollbar;
mod selection;
mod server_input;
mod session_size;
mod settle;

use super::*;
use gpui::{AppContext, TestAppContext, point, size};
use muxy_protocol::{Cursor, Modes, Row, Run, Style};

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
    pane.geometry = Some((
        Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(60.0))),
        size(px(10.0), px(20.0)),
    ));
    pane.cell_height = 20.0;
}

#[gpui::test]
fn keyboard_dispatch_respects_option_settings_and_text_input(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        );
        prepare_mouse(&mut pane);
        pane.focus.focus(window, cx);
        pane
    });
    let input = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let input = input.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Input(_, bytes) = event {
                input.borrow_mut().extend_from_slice(bytes);
            }
        })
        .detach();
    });
    cx.simulate_keystrokes("a shift-b space ctrl-c ctrl-left alt-left alt-f5");
    assert_eq!(
        &*input.borrow(),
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
                gpui::Keystroke {
                    key: "b".into(),
                    key_char: Some("∫".into()),
                    modifiers: gpui::Modifiers {
                        alt: true,
                        ..gpui::Modifiers::default()
                    },
                },
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(&*input.borrow(), expected.as_bytes());
    }
    input.borrow_mut().clear();
    for (chord, text) in [("e", "e"), ("alt-b", "∫")] {
        let mut keystroke = gpui::Keystroke::parse_with_os(chord, crate::OS).unwrap();
        keystroke.key_char = Some(text.into());
        cx.simulate_event(gpui::KeyDownEvent {
            prefer_character_input: false,
            keystroke,
            is_held: true,
        });
    }
    cx.run_until_parked();
    assert_eq!(
        &*input.borrow(),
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

#[gpui::test]
fn clipboard_images_reach_tuis_without_changing_the_clipboard(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        );
        prepare_mouse(&mut pane);
        pane.grid.as_mut().unwrap().modes.bracketed_paste = true;
        pane.focus.focus(window, cx);
        pane
    });
    let input = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        cx.bind_keys([gpui::KeyBinding::new(
            "cmd-v",
            muxy_ui::text_input::Paste,
            Some("TerminalPane"),
        )]);
        let input = input.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Input(_, bytes) = event {
                input.borrow_mut().extend_from_slice(bytes);
            }
        })
        .detach();
    });
    let image = gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        vec![1, 2, 3],
    ));
    cx.update(|_, cx| cx.write_to_clipboard(image.clone()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v cmd-shift-v ctrl-v ctrl-shift-v"
    } else {
        "cmd-v ctrl-shift-v ctrl-v ctrl-shift-v"
    });
    assert_eq!(&*input.borrow(), b"\x16\x16\x16\x16");
    assert_eq!(cx.update(|_, cx| cx.read_from_clipboard()), Some(image));
    input.borrow_mut().clear();
    pane.update(cx, TerminalPane::paste_clipboard);
    assert_eq!(&*input.borrow(), b"\x16");
    input.borrow_mut().clear();
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("one\ntwo".into()));
    });
    cx.simulate_keystrokes("cmd-v ctrl-v");
    assert_eq!(&*input.borrow(), b"\x1b[200~one\rtwo\x1b[201~\x16");
    input.borrow_mut().clear();
    pane.update(cx, |pane, _| {
        pane.terminal.keybindings.bindings.insert(
            "alt-p".parse().unwrap(),
            muxy_app_core::settings::TerminalAction::Paste,
        );
    });
    cx.simulate_keystrokes("alt-p");
    assert_eq!(&*input.borrow(), b"\x1b[200~one\rtwo\x1b[201~");
    input.borrow_mut().clear();
    pane.update(cx, |pane, cx| pane.set_state(PaneState::Disconnected, cx));
    cx.simulate_keystrokes("cmd-v cmd-shift-v alt-p shift-enter");
    assert!(input.borrow().is_empty());
}

#[gpui::test]
fn live_clipboard_metadata_writes_bounded_text_independent_of_copy_on_select(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("baseline".into()));
        pane.update(cx, |pane, cx| {
            pane.state = PaneState::Live;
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
                MetadataEvent::ClipboardWrite(
                    "x".repeat(muxy_protocol::MAX_CLIPBOARD_TEXT + 1),
                ),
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

#[gpui::test]
fn composition_preedit_stays_local_and_commit_sends_utf8_once(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        );
        prepare_mouse(&mut pane);
        pane.focus.focus(window, cx);
        pane
    });
    let input = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let input = input.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Input(_, bytes) = event {
                input.borrow_mut().push(bytes.clone());
            }
        })
        .detach();
    });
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
                &gpui::KeyDownEvent {
                    prefer_character_input: false,
                    keystroke: gpui::Keystroke::parse("enter").unwrap(),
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
    grid.history_total = 200;
    pane.grid = Some(Screen::Detached(grid));
    pane.state = PaneState::Live;
    pane.open_find(
        &muxy_ui::theme::Theme::from_scheme(&muxy_ui::theme::ColorScheme::default()),
        muxy_ui::theme::Metrics::new(1.0),
        window,
        cx,
    );
    pane
}

fn search_page(total_rows: u64) -> muxy_protocol::SearchPage {
    muxy_protocol::SearchPage {
        matches: vec![muxy_protocol::SearchMatch {
            row: total_rows,
            start: 0,
            end: 5,
        }],
        next: None,
        total_rows,
        scanned_rows: 203,
    }
}

#[gpui::test]
fn same_count_history_metadata_refreshes_cached_rows_without_a_frame(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        let requests = requests.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::History(request) = event {
                requests.borrow_mut().push(*request);
            }
        })
        .detach();
    });
    pane.update(cx, |pane, cx| {
        prepare_mouse(pane);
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

#[gpui::test]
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
        pane.receive_search(&request, Ok(search_page(200)), cx);
        let results = &pane.find.as_ref().unwrap().results;
        assert_eq!(results.counter(), "1 of 1");
        assert_eq!(
            results.highlights(pane.grid.as_ref().unwrap(), 200).len(),
            1
        );
    });
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.find.as_ref().unwrap().results.counter(), "0 of 0…");
    });
}

#[gpui::test]
fn reporting_tracks_buttons_clamps_positions_and_deduplicates_motion(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let reported = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|window, cx| {
        let events = reported.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Mouse(channel, event) = event {
                assert_eq!(*channel, ChannelId(1));
                events.borrow_mut().push(*event);
            }
        })
        .detach();
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.input_modes.mouse_tracking = true;
            pane.mouse_move(
                &gpui::MouseMoveEvent {
                    position: point(px(250.0), px(5.0)),
                    ..gpui::MouseMoveEvent::default()
                },
                cx,
            );
            for button in MouseButton::all() {
                pane.mouse_down(
                    &gpui::MouseDownEvent {
                        button,
                        position: point(px(13.0), px(25.0)),
                        ..gpui::MouseDownEvent::default()
                    },
                    window,
                    cx,
                );
                let motion = gpui::MouseMoveEvent {
                    position: point(px(45.0), px(25.0)),
                    pressed_button: Some(button),
                    ..gpui::MouseMoveEvent::default()
                };
                pane.mouse_move(&motion, cx);
                pane.mouse_move(&motion, cx);
                pane.mouse_up(
                    &gpui::MouseUpEvent {
                        button,
                        position: point(px(500.0), px(500.0)),
                        modifiers: gpui::Modifiers {
                            shift: true,
                            ..gpui::Modifiers::default()
                        },
                        ..gpui::MouseUpEvent::default()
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

#[gpui::test]
fn pixel_reporting_sends_device_pixels_and_motion_within_a_cell(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let reported = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|window, cx| {
        let events = reported.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Mouse(_, event) = event {
                events.borrow_mut().push(*event);
            }
        })
        .detach();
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
                    &gpui::MouseMoveEvent {
                        position: point(px(x), px(25.0)),
                        ..gpui::MouseMoveEvent::default()
                    },
                    cx,
                );
            };
            move_to(pane, 13.0, cx);
            move_to(pane, 14.6, cx);
            move_to(pane, 14.6, cx);
            pane.mouse_down(
                &gpui::MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(500.0), px(500.0)),
                    ..gpui::MouseDownEvent::default()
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

#[gpui::test]
fn shift_selection_stays_local_until_release_and_can_be_copied(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let reported = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|window, cx| {
        let events = reported.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Mouse(_, event) = event {
                events.borrow_mut().push(*event);
            }
        })
        .detach();
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            pane.input_modes.mouse_tracking = true;
            pane.mouse_down(
                &gpui::MouseDownEvent {
                    position: point(px(0.0), px(5.0)),
                    click_count: 1,
                    modifiers: gpui::Modifiers {
                        shift: true,
                        ..gpui::Modifiers::default()
                    },
                    ..gpui::MouseDownEvent::default()
                },
                window,
                cx,
            );
            pane.mouse_move(
                &gpui::MouseMoveEvent {
                    position: point(px(50.0), px(5.0)),
                    pressed_button: Some(MouseButton::Left),
                    ..gpui::MouseMoveEvent::default()
                },
                cx,
            );
            pane.mouse_up(
                &gpui::MouseUpEvent {
                    position: point(px(50.0), px(5.0)),
                    ..gpui::MouseUpEvent::default()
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

#[gpui::test]
fn wheel_routes_by_modes_preserves_fractions_and_shift_uses_history(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let reported = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let events = reported.clone();
    cx.update(|cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Mouse(_, event) = event {
                events.borrow_mut().push(*event);
            }
        })
        .detach();
    });
    pane.update(cx, |pane, cx| {
        prepare_mouse(pane);
        let mut wheel = gpui::ScrollEvent {
            position: point(px(15.0), px(5.0)),
            delta: gpui::ScrollDelta::Lines(point(0.0, 1.0)),
            ..gpui::ScrollEvent::default()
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
            wheel.delta = gpui::ScrollDelta::Pixels(point(px(0.0), px(8.0)));
            for _ in 0..3 {
                pane.mouse_wheel(&wheel, cx);
            }
            assert!(pane.scroll.view.is_none());
            wheel.delta = gpui::ScrollDelta::Lines(point(0.0, -2.0));
            pane.mouse_wheel(&wheel, cx);
            wheel.modifiers.shift = true;
            wheel.delta = gpui::ScrollDelta::Lines(point(0.0, 1.0));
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

#[gpui::test]
fn horizontal_swipe_navigates_only_when_enabled_and_leaves_vertical_scrolling(
    cx: &mut TestAppContext,
) {
    let switched = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut results = Vec::new();
    for enabled in [false, true] {
        let pane = cx.new(|cx| {
            let mut terminal = muxy_app_core::settings::TerminalSettings::default();
            terminal.options.swipe_switches_tabs = enabled;
            TerminalPane::new(Palette::new(true), terminal, cx)
        });
        let events = switched.clone();
        cx.update(|cx| {
            cx.subscribe(&pane, move |_, event, _| {
                if let PaneEvent::Navigate(forward) = event {
                    events.borrow_mut().push(*forward);
                }
            })
            .detach();
        });
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            let swipe = |dx: f32, dy: f32, phase| gpui::ScrollEvent {
                position: point(px(15.0), px(5.0)),
                delta: gpui::ScrollDelta::Pixels(point(px(dx), px(dy))),
                touch_phase: phase,
                ..gpui::ScrollEvent::default()
            };
            pane.mouse_wheel(&swipe(0.0, 0.0, gpui::TouchPhase::Started), cx);
            for _ in 0..12 {
                pane.mouse_wheel(&swipe(-12.0, 0.0, gpui::TouchPhase::Moved), cx);
            }
            results.push(pane.scroll.view.is_some());
            pane.mouse_wheel(&swipe(0.0, 0.0, gpui::TouchPhase::Started), cx);
            for _ in 0..12 {
                pane.mouse_wheel(&swipe(0.0, 30.0, gpui::TouchPhase::Moved), cx);
            }
            results.push(pane.scroll.view.is_some());
        });
        cx.run_until_parked();
    }
    assert_eq!(*switched.borrow(), [true]);
    assert_eq!(results, [false, true, false, true]);
}

#[gpui::test]
fn swipe_momentum_in_the_next_pane_does_not_navigate_again_and_diagonal_still_scrolls(
    cx: &mut TestAppContext,
) {
    let switched = std::rc::Rc::new(std::cell::RefCell::new(0));
    let new_pane = |cx: &mut TestAppContext| {
        let pane = cx.new(|cx| {
            let mut terminal = muxy_app_core::settings::TerminalSettings::default();
            terminal.options.swipe_switches_tabs = true;
            TerminalPane::new(Palette::new(true), terminal, cx)
        });
        let count = switched.clone();
        cx.update(|cx| {
            cx.subscribe(&pane, move |_, event, _| {
                if matches!(event, PaneEvent::Navigate(_)) {
                    *count.borrow_mut() += 1;
                }
            })
            .detach();
        });
        pane.update(cx, |pane, _| prepare_mouse(pane));
        pane
    };
    let swipe = |dx: f32, dy: f32, phase| gpui::ScrollEvent {
        position: point(px(15.0), px(5.0)),
        delta: gpui::ScrollDelta::Pixels(point(px(dx), px(dy))),
        touch_phase: phase,
        ..gpui::ScrollEvent::default()
    };
    let (first, second) = (new_pane(cx), new_pane(cx));
    first.update(cx, |pane, cx| {
        pane.mouse_wheel(&swipe(0.0, 0.0, gpui::TouchPhase::Started), cx);
        for _ in 0..12 {
            pane.mouse_wheel(&swipe(-12.0, 0.0, gpui::TouchPhase::Moved), cx);
        }
    });
    second.update(cx, |pane, cx| {
        for _ in 0..30 {
            pane.mouse_wheel(&swipe(-12.0, 0.0, gpui::TouchPhase::Moved), cx);
        }
    });
    assert_eq!(*switched.borrow(), 1);

    second.update(cx, |pane, cx| {
        pane.mouse_wheel(&swipe(0.0, 0.0, gpui::TouchPhase::Started), cx);
        for _ in 0..30 {
            pane.mouse_wheel(&swipe(10.0, 8.0, gpui::TouchPhase::Moved), cx);
        }
        assert!(pane.scroll.view.is_some());
    });
    assert_eq!(*switched.borrow(), 1);
}

#[gpui::test]
fn scaled_wheel_scrolling_stops_at_history_edges_and_moves_the_scroll_bar(
    cx: &mut TestAppContext,
) {
    let pane = cx.new(|cx| {
        let mut terminal = muxy_app_core::settings::TerminalSettings::default();
        terminal.options.scroll_discrete = 4.0;
        TerminalPane::new(Palette::new(true), terminal, cx)
    });
    pane.update(cx, |pane, cx| {
        prepare_mouse(pane);
        let mut wheel = gpui::ScrollEvent {
            position: point(px(15.0), px(5.0)),
            delta: gpui::ScrollDelta::Lines(point(0.0, 1.0)),
            ..gpui::ScrollEvent::default()
        };
        let revision = pane.scroll.revision;
        pane.mouse_wheel(&wheel, cx);
        assert_eq!(pane.scroll.offset.to_bits(), 1.0_f64.to_bits());
        assert_eq!(
            pane.scroll.pixel_remainder(20.0).to_bits(),
            0.0_f32.to_bits()
        );
        assert_ne!(pane.scroll.revision, revision);
        assert_eq!(
            pane.scroll.requested_pixels(20.0).to_bits(),
            20.0_f64.to_bits()
        );
        wheel.delta = gpui::ScrollDelta::Lines(point(0.0, -1.0));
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

#[gpui::test]
fn attaching_again_keeps_a_scrolled_view_unless_the_terminal_moved_under_it(
    cx: &mut TestAppContext,
) {
    let pane = cx.new(|cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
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

#[gpui::test]
fn focus_reports_require_the_mode_and_non_live_panes_drop_all_terminal_mouse_input(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let reported = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let input = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|window, cx| {
        let events = reported.clone();
        let bytes = input.clone();
        cx.subscribe(&pane, move |_, event, _| match event {
            PaneEvent::Mouse(_, event) => events.borrow_mut().push(*event),
            PaneEvent::Input(_, input) => bytes.borrow_mut().push(input.clone()),
            _ => {}
        })
        .detach();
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
                pane.mouse_down(&gpui::MouseDownEvent::default(), window, cx);
                pane.mouse_move(&gpui::MouseMoveEvent::default(), cx);
                pane.mouse_up(&gpui::MouseUpEvent::default(), window, cx);
                pane.mouse_wheel(
                    &gpui::ScrollEvent {
                        delta: gpui::ScrollDelta::Lines(point(0.0, 1.0)),
                        ..gpui::ScrollEvent::default()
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

#[gpui::test]
fn composer_redraws_preserve_mouse_drag_and_completed_selection(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            prepare_mouse(pane);
            let mut terminal =
                muxy_terminal::Terminal::new(pane.viewport.unwrap(), 0).expect("terminal");
            pane.mouse_down(
                &gpui::MouseDownEvent {
                    position: point(px(0.0), px(5.0)),
                    click_count: 1,
                    ..Default::default()
                },
                window,
                cx,
            );
            pane.mouse_move(
                &gpui::MouseMoveEvent {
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
                        &gpui::MouseUpEvent {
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
#[gpui::test]
fn another_computers_terminal_gets_files_and_images_sent_and_asks_its_server_about_links(
    cx: &mut TestAppContext,
) {
    use crate::model::remote_files::Upload;
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&pane, move |_, event, _| {
            let seen = match event {
                PaneEvent::Input(_, bytes) => {
                    format!("input {}", String::from_utf8_lossy(bytes))
                }
                PaneEvent::Upload(Upload::Files(paths)) => format!("files {paths:?}"),
                PaneEvent::Upload(Upload::Image(bytes, extension)) => {
                    format!("image {} {extension}", bytes.len())
                }
                PaneEvent::ResolveLink(candidate) => format!("resolve {}", candidate.text),
                _ => return,
            };
            events.borrow_mut().push(seen);
        })
        .detach();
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
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, b"\x89PNG".to_vec());
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
        pane.paste_clipboard(cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("text".into()));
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

#[gpui::test]
fn command_click_on_rejected_candidates_preserves_selection_and_mouse_reporting(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| {
        TerminalPane::new(
            Palette::new(true),
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|window, cx| {
        let links = opened.clone();
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::OpenLink(target) = event {
                links.borrow_mut().push(target.clone());
            }
        })
        .detach();
        for uri in [
            None,
            Some("javascript:alert(1)"),
            Some("file://remote/etc/hosts"),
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
                        &gpui::MouseDownEvent {
                            position: point(px(10.0), px(5.0)),
                            click_count: 2,
                            modifiers: gpui::Modifiers {
                                platform: true,
                                ..gpui::Modifiers::default()
                            },
                            ..gpui::MouseDownEvent::default()
                        },
                        window,
                        cx,
                    );
                    assert!(pane.link_hover.target.is_none());
                    assert_eq!(pane.selection.is_some(), !reporting);
                    assert_eq!(!pane.held_buttons.is_empty(), reporting);
                    pane.mouse_up(
                        &gpui::MouseUpEvent {
                            position: point(px(10.0), px(5.0)),
                            modifiers: gpui::Modifiers {
                                platform: true,
                                ..gpui::Modifiers::default()
                            },
                            ..gpui::MouseUpEvent::default()
                        },
                        window,
                        cx,
                    );
                });
            }
        }
    });
    cx.run_until_parked();
    assert!(opened.borrow().is_empty());
}
