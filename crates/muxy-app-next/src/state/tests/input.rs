use muxy_protocol::{InputModes, KeyAction, KeyEvent as SentKey, MetadataEvent, TerminalInput};
use muxy_terminal::Terminal;
use rune::{Clause, Env, Ime, Key, KeyEvent, Mods, PhysicalKeyCode as Code};

use super::*;
use crate::test_support::Headless;
use KeyAction::{Press, Release, Repeat};

fn focused() -> Headless {
    with_bindings("")
}

fn with_bindings(config: &str) -> Headless {
    let (state, pane) = terminal();
    let mut h = ready(state, &[42]);
    if !config.is_empty() {
        let path = h.profile.path().join("terminal.toml");
        std::fs::write(&path, config).expect("bindings");
        h.desktop.model.terminal =
            muxy_app_core::settings::TerminalSettings::load_native(&path).expect("terminal");
    }
    h.session(viewport(pane));
    let mut reply = attached(pane, session(42), 1, false);
    if let Update::Attached { attachment, .. } = &mut reply {
        attachment.server_input = true;
    }
    h.local(reply);
    let mut h = h.into_headless((900.0, 600.0), Env::default());
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
    writes(&h);
    h
}

fn writes(h: &Headless) -> Vec<Work> {
    h.requests.borrow()[&LOCAL]
        .try_iter()
        .map(|(_, work)| work)
        .filter(|w| {
            matches!(
                w,
                Work::Input(..) | Work::TerminalInput(..) | Work::Mouse(..)
            )
        })
        .collect()
}

fn keys(h: &Headless) -> Vec<SentKey> {
    writes(h)
        .into_iter()
        .map(|w| match w {
            Work::TerminalInput(ChannelId(1), TerminalInput::Key(k)) => Some(k),
            _ => None,
        })
        .collect::<Option<_>>()
        .expect("only structured keys for channel 1")
}

fn event(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn tap(h: &mut Headless, key: Key, mods: Mods) {
    h.key(event(key.clone(), mods));
    h.frame(Duration::ZERO);
    h.rt.key_up(event(key, mods));
    h.frame(Duration::ZERO);
}

#[test]
fn composition_suppresses_bindings_and_keys_until_cancelled() {
    let mut h = with_bindings("keybindings = ['ctrl+y=text:override']");
    let chord = muxy_core::shortcuts::ShortcutId::NewTab.definition().keys[0];
    let mods = crate::commands::keymap::menu_shortcut(chord)
        .expect("shortcut")
        .modifiers();
    let pane = active(&h.rt.state.model.state);
    h.rt.ime(Ime::Preedit("に".into(), None, vec![]));
    tap(&mut h, Key::Command('y'), Mods::CTRL);
    tap(&mut h, Key::Command('t'), mods);
    tap(&mut h, Key::Left, Mods::CMD);
    tap(&mut h, Key::Up, Mods::NONE);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(active(&h.rt.state.model.state), pane);
    h.rt.ime(Ime::Preedit(String::new(), None, vec![]));
    h.rt.finish_composition();
    h.frame(Duration::ZERO);
    assert!(writes(&h).is_empty());
    tap(&mut h, Key::Command('y'), Mods::CTRL);
    assert!(matches!(&writes(&h)[..], [Work::Input(_, bytes)] if bytes == b"override"));
}

#[test]
fn composition_commits_once_without_a_key_or_paste() {
    let mut h = focused();
    for clear in [true, false] {
        h.rt.ime(Ime::Preedit("😀に".into(), None, vec![]));
        if clear {
            h.rt.ime(Ime::Preedit(String::new(), None, vec![]));
        }
        h.rt.ime(Ime::Commit("😀日本".into()));
        h.rt.finish_composition();
        h.rt.key_up(Key::Enter.into());
        h.frame(Duration::ZERO);
        assert!(
            matches!(&writes(&h)[..], [Work::Input(ChannelId(1), bytes)] if bytes == "😀日本".as_bytes())
        );
    }
}

#[test]
fn hidden_cursor_anchors_the_active_clause_only_in_the_focused_pane() {
    let (mut h, left, _) = attached_split();
    let mut frame = row_frame(7, 0, "input");
    frame.cursor.visible = false;
    frame.cursor.col = 5;
    h.event(
        LOCAL,
        ClientEvent::Frame {
            channel: ChannelId(2),
            frame,
        },
    );
    let mut h = h.into_headless((900.0, 600.0), Env::default());
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    let anchor = |h: &Headless| h.rt.ime_area().expect("IME anchor")[0];
    let start = anchor(&h);
    let text = "😀日本語";
    let end = Some((text.len(), text.len()));
    h.rt.ime(Ime::Preedit(text.into(), end, vec![]));
    h.frame(Duration::ZERO);
    let last = anchor(&h);
    h.rt.ime(Ime::Preedit(
        text.into(),
        end,
        vec![Clause::new(4..10).target()],
    ));
    h.frame(Duration::ZERO);
    assert!(start < anchor(&h) && anchor(&h) < last);
    let clause = anchor(&h);
    h.rt.ime(Ime::Preedit(text.into(), Some((4, 10)), vec![]));
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.ime_area().map(|r| r[0]), Some(clause));
    h.post(Msg::Tab(Win::Main, TabCmd::Focus(left)));
    h.frame(Duration::ZERO);
    h.frame(Duration::ZERO);
    assert!(anchor(&h) < start);
    h.rt.ime(Ime::Preedit(String::new(), None, vec![]));
    h.rt.ime(Ime::Commit(text.into()));
    h.frame(Duration::ZERO);
    assert!(writes(&h).is_empty());
    h.rt.window_focus(false);
    h.frame(Duration::ZERO);
    assert!(h.rt.ime_area().is_none());
}

#[test]
fn shortcuts_never_reach_the_shell_but_control_c_does() {
    let mut h = focused();
    tap(&mut h, Key::Command('c'), Mods::CTRL);
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    let bytes: Vec<_> = keys(&h)
        .into_iter()
        .flat_map(|k| term.encode_key(k).expect("cancel"))
        .collect();
    assert_eq!(bytes, b"\x03");
    let chord = muxy_core::shortcuts::ShortcutId::NewTab.definition().keys[0];
    let mods = crate::commands::keymap::menu_shortcut(chord)
        .expect("New Tab")
        .modifiers();
    tap(&mut h, Key::Command('t'), mods);
    let state = &h.rt.state.model.state;
    assert_eq!(state.current_project().expect("project").tabs.len(), 2);
    assert!(matches!(
        writes(&h)[..],
        [Work::TerminalInput(
            ChannelId(1),
            TerminalInput::Focus(false)
        )]
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn terminal_bindings_replace_press_and_release() {
    let mut h = focused();
    for key in [Key::Backspace, Key::Left, Key::Right, Key::Command('k')] {
        tap(&mut h, key, Mods::CMD);
    }
    for key in [Key::Left, Key::Right] {
        tap(&mut h, key, Mods::ALT);
    }
    let bytes = writes(&h)
        .into_iter()
        .map(|w| match w {
            Work::Input(_, bytes) => Some(bytes),
            Work::TerminalInput(_, TerminalInput::ClearScreen) => None,
            _ => Some(Vec::new()),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        bytes,
        [
            Some(vec![21]),
            Some(vec![1]),
            Some(vec![5]),
            None,
            Some(b"\x1bb".to_vec()),
            Some(b"\x1bf".to_vec())
        ]
    );
}

#[test]
fn kitty_reports_repeats_and_releases_only_for_delivered_keys_without_rebuilding() {
    let mut h = focused();
    let before = h.rt.stats.rebuilds;
    let a = KeyEvent::from(Key::Text("a".into()));
    h.rt.key_up(a.clone());
    h.key(a.clone());
    h.rt.repeat_key(a.clone());
    h.frame(Duration::ZERO);
    h.rt.key_up(a);
    h.frame(Duration::ZERO);
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    term.feed(b"\x1b[>31u");
    let encoded = keys(&h)
        .into_iter()
        .map(|k| term.encode_key(k).expect("kitty"))
        .collect::<Vec<_>>();
    assert_eq!(
        encoded,
        [
            b"\x1b[97;;97u".as_slice(),
            b"\x1b[97;1:2;97u",
            b"\x1b[97;1:3u"
        ]
    );
    assert_eq!(h.rt.stats.rebuilds, before);
    for key in [Key::Up, Key::Backspace] {
        h.key(key.clone().into());
        h.key(key.into());
    }
    h.frame(Duration::ZERO);
    h.rt.window_focus(false);
    h.frame(Duration::ZERO);
    let mut sent = writes(&h);
    assert!(matches!(
        sent.pop(),
        Some(Work::TerminalInput(_, TerminalInput::Focus(false)))
    ));
    assert!(
        sent.iter()
            .zip([Press, Repeat, Press, Repeat, Release, Release])
            .all(
                |(w, a)| matches!(w, Work::TerminalInput(_, TerminalInput::Key(k)) if k.action == a)
            )
    );
    assert_eq!(sent.len(), 6);
}

#[test]
fn focus_uses_live_server_modes_and_advertised_legacy_modes() {
    let mut h = focused();
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    let cycle = |h: &mut Headless, term: &Terminal| {
        for active in [false, true] {
            h.rt.window_focus(active);
            h.frame(Duration::ZERO);
        }
        let mut bytes = vec![];
        for work in writes(h) {
            match work {
                Work::TerminalInput(ChannelId(1), TerminalInput::Focus(active)) => {
                    bytes.extend(term.encode_focus(active).expect("focus"));
                }
                Work::Input(ChannelId(1), data) => bytes.extend(data),
                _ => unreachable!(),
            }
        }
        bytes
    };
    assert_eq!(cycle(&mut h, &term), b"");
    term.feed(b"\x1b[?1004h");
    assert_eq!(cycle(&mut h, &term), b"\x1b[O\x1b[I");
    runtime(&mut h).server_input = false;
    assert_eq!(cycle(&mut h, &term), b"");
    modes(&mut h, term.input_modes().expect("modes"));
    assert_eq!(cycle(&mut h, &term), b"\x1b[O\x1b[I");
}

fn runtime(h: &mut Headless) -> &mut super::super::PaneRuntime {
    let model = &mut h.rt.state.model;
    model
        .pane_runtime
        .get_mut(&active(&model.state))
        .expect("pane")
}

fn modes(h: &mut Headless, modes: InputModes) {
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Metadata {
            channel: ChannelId(1),
            event: MetadataEvent::InputModes(modes),
        }),
    ));
    h.frame(Duration::ZERO);
}

#[test]
fn physical_keys_distinguish_the_application_keypad_and_preserve_layout_text() {
    let mut h = focused();
    h.rt.key_with(Key::Text("1".into()).into(), Code::Numpad1, Some('1'));
    h.rt.key_with(
        event(Key::Text("!".into()), Mods::SHIFT),
        Code::Digit1,
        Some('1'),
    );
    h.rt.key_with(Key::Text("a".into()).into(), Code::KeyQ, Some('a'));
    h.frame(Duration::ZERO);
    h.rt.physical_key_input(
        rune::PhysicalInput::Key {
            key: Code::Digit1,
            pressed: false,
            mods: Mods::NONE,
            repeat: false,
            text: None,
            consumed_mods: Mods::NONE,
        },
        Key::Text("1".into()).into(),
        Some('1'),
    );
    h.frame(Duration::ZERO);
    let sent = keys(&h);
    assert_eq!(sent.len(), 4);
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    term.feed(b"\x1b=\x1b[?1035l");
    assert_eq!(term.encode_key(sent[0].clone()).expect("keypad"), b"\x1bOq");
    assert_eq!(sent[2].key, "q");
    assert_eq!(sent[2].unshifted_codepoint, u32::from('a'));
    assert_eq!(term.encode_key(sent[2].clone()).expect("AZERTY"), b"a");
    assert_eq!(sent[3].action, Release);
    assert_eq!(sent[3].text, "!");
}

#[cfg(target_os = "macos")]
#[test]
fn option_sides_distinguish_meta_from_layout_text() {
    use muxy_app_core::settings::OptionAsAlt::{False, Left, Right, True};
    use rune::Modifier::{AltLeft, AltRight};
    let mut h = focused();
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    for (mode, sides) in [
        (Left, [true, false]),
        (Right, [false, true]),
        (True, [true, true]),
        (False, [false, false]),
    ] {
        h.rt.state.model.terminal.macos_option_as_alt = mode;
        for (modifier, alt) in [AltLeft, AltRight].into_iter().zip(sides) {
            let side = |pressed| Key::Modifier { modifier, pressed };
            h.key(event(side(true), Mods::ALT));
            h.rt.key_with(
                event(Key::Text("∫".into()), Mods::ALT),
                Code::KeyB,
                Some('b'),
            );
            h.key(event(side(false), Mods::NONE));
            h.frame(Duration::ZERO);
            let mut sent = keys(&h);
            assert_eq!(sent.len(), 1);
            let bytes = term.encode_key(sent.remove(0)).expect("Option-B");
            assert_eq!(bytes, if alt { "\x1bb" } else { "∫" }.as_bytes());
        }
    }
}

#[cfg(unix)]
#[test]
#[ignore = "Needs a private MUXY_DIR with server.sock and a test-shell marker"]
fn live_shell_echoes_rune_keys() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use crate::{desktop::Desktop, state::Clock};
    let profile = std::path::PathBuf::from(std::env::var("MUXY_DIR")?);
    assert!(profile.join("test-shell").is_file() && profile.join("server.sock").exists());
    let mut boot = muxy_desktop_core::boot::Boot::load()?;
    boot.state.open_home_tab(LOCAL)?;
    let pane = active(&boot.state);
    let app = crate::app(&boot.state, &boot.settings, &boot.terminal, &[]);
    let desktop = Desktop::new(boot, Clock::Manual(Duration::ZERO), Some(app.handle()));
    let mut rt = app
        .with_state(desktop)
        .headless_runtime((900.0, 600.0), Env::default());
    rt.window_focus(true);
    let mut typed = false;
    for _ in 0..500 {
        rt.frame(0.01);
        if let Some(grid) = rt.state.model.live_grid(pane) {
            if !typed {
                for key in "echo rune-$((6*7))"
                    .chars()
                    .map(|c| Key::Text(c.to_string()))
                    .chain([Key::Enter])
                {
                    rt.key(key.clone().into());
                    rt.frame(0.0);
                    rt.key_up(key.into());
                }
                typed = true;
            } else if (0..grid.rows.len()).any(|i| grid.row_text(i).trim() == "rune-42") {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(format!("shell did not echo the result, typed={typed}").into())
}

#[test]
fn clipboard_paste_preserves_boundaries_and_uses_live_bracketing() {
    let mut h = focused();
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    term.feed(b"\x1b[?2004h");
    let board = rune::clipboard::memory();
    h.rt.use_clipboard(&board);
    let chord = muxy_core::shortcuts::ShortcutId::Paste.definition().keys[0];
    let mods = crate::commands::keymap::menu_shortcut(chord)
        .expect("paste")
        .modifiers();
    for suffix in ["界\r\n", "\r\n界"] {
        let prefix = "a".repeat(muxy_protocol::MAX_INPUT - 1);
        let text = format!("{prefix}{suffix}\x1b[201~\u{9b}");
        board.set_text(&text);
        tap(&mut h, Key::Command('v'), mods);
        let chunks: Vec<_> = writes(&h)
            .into_iter()
            .map(|w| {
                let Work::TerminalInput(ChannelId(1), TerminalInput::Paste(data)) = w else {
                    unreachable!()
                };
                assert!(data.len() <= muxy_protocol::MAX_INPUT && !data.ends_with(b"\r"));
                assert!(std::str::from_utf8(&data).is_ok());
                let bytes = term.encode_paste(data.clone()).expect("paste");
                assert!(bytes.starts_with(b"\x1b[200~") && bytes.ends_with(b"\x1b[201~"));
                let payload = &bytes[6..bytes.len() - 6];
                assert!(!payload.contains(&27) && !payload.windows(2).any(|p| p == b"\xc2\x9b"));
                data
            })
            .collect();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks.concat(), text.as_bytes());
    }
    let image = rune::ClipboardImage::from_rgba(1, 1, &[0; 4]).expect("image");
    board.set_content(rune::ClipboardContent::new("").with_image(image));
    tap(&mut h, Key::Command('v'), mods);
    assert!(matches!(&writes(&h)[..], [Work::Input(_, data)] if data == &[0x16]));
    runtime(&mut h).server_input = false;
    let Some(Screen::Live(_, t)) = &mut runtime(&mut h).screen else {
        unreachable!()
    };
    t.grid.modes.bracketed_paste = true;
    h.rt.paste("one\r\ntwo\x1b[201~\u{9b}");
    h.frame(Duration::ZERO);
    assert!(
        matches!(&writes(&h)[..], [Work::Input(_, data)] if data == b"\x1b[200~one\rtwo[201~\x1b[201~")
    );
}

#[test]
fn drops_quote_for_the_foreground_shell_or_refuse_unsafe_paths() {
    let mut h = focused();
    let pane = active(&h.rt.state.model.state);
    let at = h.rt.find(&format!("pane-{pane}"));
    let path = if cfg!(windows) {
        r"C:\Temp\a b"
    } else {
        "/tmp/a b"
    };
    for name in ["tcsh", "pwsh"] {
        runtime(&mut h).process = Some(ForegroundProcess {
            name: name.into(),
            is_shell: true,
        });
        h.rt.drop_files(vec![path.into()], at);
        h.frame(Duration::ZERO);
    }
    assert!(
        matches!(&writes(&h)[..], [Work::TerminalInput(_, TerminalInput::Paste(data))] if data == format!("'{path}'").as_bytes())
    );
}
