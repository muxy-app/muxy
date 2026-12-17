use muxy_core::shortcuts::ShortcutId;
use muxy_protocol::{InputModes, KeyAction, KeyEvent as SentKey, MetadataEvent, TerminalInput};
use muxy_terminal::Terminal;
use rune::{Clause, Env, Ime, Key, KeyEvent, Mods, PhysicalKeyCode as Code};

use super::*;
use crate::test_support::Headless;
use KeyAction::{Press, Release, Repeat};

pub(super) fn focused() -> Headless {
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

fn keys(sent: Vec<Work>) -> Vec<SentKey> {
    sent.into_iter()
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

pub(super) fn shortcut(id: ShortcutId) -> Mods {
    crate::commands::keymap::menu_shortcut(id.definition().keys[0])
        .expect("shortcut")
        .modifiers()
}

pub(super) fn tap(h: &mut Headless, key: Key, mods: Mods) {
    h.key(event(key.clone(), mods));
    h.frame(Duration::ZERO);
    h.rt.key_up(event(key, mods));
    h.frame(Duration::ZERO);
}

#[test]
fn composition_suppresses_bindings_and_keys_until_cancelled() {
    let mut h = with_bindings("keybindings = ['ctrl+y=text:override']");
    let mods = shortcut(ShortcutId::NewTab);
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
    let bytes: Vec<_> = keys(writes(&h))
        .into_iter()
        .flat_map(|k| term.encode_key(k).expect("cancel"))
        .collect();
    assert_eq!(bytes, b"\x03");
    let mods = shortcut(ShortcutId::NewTab);
    tap(&mut h, Key::Command('t'), mods);
    let state = &h.rt.state.model.state;
    assert_eq!(state.current_project().expect("project").tabs.len(), 2);
    let sent = writes(&h);
    assert!(matches!(
        sent[..],
        [Work::TerminalInput(_, TerminalInput::Focus(false))]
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
    let encoded = keys(writes(&h))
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
    assert_eq!(
        keys(sent).iter().map(|k| k.action).collect::<Vec<_>>(),
        [Press, Repeat, Press, Repeat, Release, Release]
    );
}

#[test]
fn focus_uses_live_server_modes_and_advertised_legacy_modes() {
    let mut h = focused();
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    let cycle = |h: &mut Headless, term: &mut Terminal| {
        for active in [false, true] {
            h.rt.window_focus(active);
            h.frame(Duration::ZERO);
        }
        encoded(h, term)
    };
    assert_eq!(cycle(&mut h, &mut term), b"");
    term.feed(b"\x1b[?1004h");
    assert_eq!(cycle(&mut h, &mut term), b"\x1b[O\x1b[I");
    runtime(&mut h).server_input = false;
    assert_eq!(cycle(&mut h, &mut term), b"");
    modes(&mut h, term.input_modes().expect("modes"));
    assert_eq!(cycle(&mut h, &mut term), b"\x1b[O\x1b[I");
}

pub(super) fn runtime(h: &mut Headless) -> &mut super::super::PaneRuntime {
    let model = &mut h.rt.state.model;
    model
        .pane_runtime
        .get_mut(&active(&model.state))
        .expect("pane")
}

pub(super) fn modes(h: &mut Headless, modes: InputModes) {
    let channel = ChannelId(1);
    let event = MetadataEvent::InputModes(modes);
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Metadata { channel, event }),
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
    let sent = keys(writes(&h));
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
            let mut sent = keys(writes(&h));
            assert_eq!(sent.len(), 1);
            let bytes = term.encode_key(sent.remove(0)).expect("Option-B");
            assert_eq!(bytes, if alt { "\x1bb" } else { "∫" }.as_bytes());
        }
    }
}

#[cfg(unix)]
pub(super) fn live_shell() -> Result<
    (rune::Runtime<crate::desktop::Desktop>, PaneId),
    Box<dyn std::error::Error + Send + Sync>,
> {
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
    Ok((rt, pane))
}

#[cfg(unix)]
#[test]
#[ignore = "Needs a private MUXY_DIR with server.sock and a test-shell marker"]
fn live_shell_echoes_rune_keys() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (mut rt, pane) = live_shell()?;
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
    let mut h = with_bindings("keybindings = ['ctrl+y=paste_from_clipboard']");
    let mut term = Terminal::new(SIZE, 0).expect("terminal");
    term.feed(b"\x1b[?2004h");
    let board = rune::clipboard::memory();
    h.rt.use_clipboard(&board);
    let mods = shortcut(ShortcutId::Paste);
    for suffix in ["界\r\n", "\r\n界"] {
        let prefix = "a".repeat(muxy_protocol::MAX_INPUT - 1);
        let text = format!("{prefix}{suffix}\x1b[201~\u{9b}");
        board.set_text(&text);
        tap(&mut h, Key::Command('v'), mods);
        let mut raw = Vec::new();
        let sent = writes(&h);
        assert_eq!(sent.len(), 2);
        for w in sent {
            let Work::TerminalInput(ChannelId(1), TerminalInput::Paste(data)) = w else {
                unreachable!()
            };
            raw.extend_from_slice(&data);
            assert!(data.len() <= muxy_protocol::MAX_INPUT && !data.ends_with(b"\r"));
            assert!(std::str::from_utf8(&data).is_ok());
            let bytes = term.encode_paste(data).expect("paste");
            assert!(bytes.starts_with(b"\x1b[200~") && bytes.ends_with(b"\x1b[201~"));
            let payload = &bytes[6..bytes.len() - 6];
            assert!(!payload.contains(&27) && !payload.windows(2).any(|p| p == b"\xc2\x9b"));
        }
        assert_eq!(raw, text.as_bytes());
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
    board.set_text("one\r\ntwo\x1b[201~\u{9b}");
    tap(&mut h, Key::Command('y'), Mods::CTRL);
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
    h.rt.drop_text("one two", at);
    h.frame(Duration::ZERO);
    assert!(
        matches!(&writes(&h)[..],[Work::TerminalInput(_,TerminalInput::Paste(v))] if v==b"one two")
    );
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

pub(super) fn encoded(h: &Headless, term: &mut Terminal) -> Vec<u8> {
    writes(h)
        .into_iter()
        .flat_map(|work| match work {
            Work::Mouse(ChannelId(1), e) => term.encode_mouse(&e).expect("mouse"),
            Work::TerminalInput(ChannelId(1), TerminalInput::Focus(on)) => {
                term.encode_focus(on).expect("focus")
            }
            Work::Input(ChannelId(1), data) => data,
            _ => unreachable!(),
        })
        .collect()
}

pub(super) fn grid_origin(h: &Headless) -> (f32, f32) {
    let key = format!("grid-{}", active(&h.rt.state.model.state));
    let nodes = h.rt.elements();
    let grid = nodes
        .iter()
        .find(|e| e.key.as_ref() == Some(&key))
        .expect("grid");
    (grid.rect[0], grid.rect[1])
}

#[test]
fn mouse_tracking_filters_hover_drag_release_and_wheel_at_the_server() {
    let mut h = focused();
    let (left, top) = grid_origin(&h);
    let f = runtime(&mut h).viewport.expect("layout");
    let (cw, ch) = (f32::from(f.cell.width), f32::from(f.cell.height));
    let (x, y) = (left + cw * 2.5, top + ch * 3.5);
    h.rt.wheel_xy(x, y, 0.0, ch);
    h.frame(Duration::ZERO);
    assert!(writes(&h).is_empty());
    for (mode, want) in [
        (9, "\x1b[<0;3;4M"),
        (1000, "\x1b[<0;3;4M\x1b[<0;4;4m\x1b[<64;3;4M"),
        (1002, "\x1b[<0;3;4M\x1b[<32;4;4M\x1b[<0;4;4m\x1b[<64;3;4M"),
        (
            1003,
            "\x1b[<35;2;4M\x1b[<0;3;4M\x1b[<32;4;4M\x1b[<0;4;4m\x1b[<64;3;4M",
        ),
    ] {
        let mut term = Terminal::new(f.size, 0).expect("terminal");
        term.feed(format!("\x1b[?{mode}h\x1b[?1006h").as_bytes());
        modes(&mut h, term.input_modes().expect("modes"));
        h.rt.pointer_move(x - cw, y);
        h.frame(Duration::ZERO);
        h.rt.pointer_down(x, y);
        h.rt.pointer_move(x + cw, y);
        h.rt.pointer_move(x + cw + 0.1, y);
        h.rt.pointer_up(x + cw, y);
        h.rt.wheel_xy(x, y, 0.0, ch / 2.0);
        h.rt.wheel_xy(x, y, 0.0, ch / 2.0);
        h.frame(Duration::ZERO);
        assert_eq!(encoded(&h, &mut term), want.as_bytes(), "{mode}");
    }
    h.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::SHIFT));
    h.rt.pointer_down(x, y);
    h.frame(Duration::ZERO);
    h.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::NONE));
    h.rt.pointer_move(x + cw, y);
    h.rt.pointer_up(x + cw, y);
    h.rt.wheel_event(rune::WheelEvent::new(0.0, ch).mods(Mods::SHIFT).at(x, y));
    h.frame(Duration::ZERO);
    assert!(writes(&h).is_empty());
}

#[test]
fn mouse_encodings_use_live_coordinates_and_alternate_scroll() {
    let mut h = focused();
    h.rt.set_viewport((2000.0, 800.0), 1.0);
    h.frame(Duration::ZERO);
    h.frame(Duration::ZERO);
    let f = runtime(&mut h).viewport.expect("frame");
    let (left, top) = grid_origin(&h);
    let (x, y) = (left + 95.5 * f32::from(f.cell.width), top + 1.0);
    for (mode, expected) in [
        (1005, "\x1b[M \u{80}!\x1b[M#\u{80}!"),
        (1015, "\x1b[32;96;1M\x1b[35;96;1M"),
    ] {
        let mut term = Terminal::new(f.size, 0).expect("term");
        term.feed(format!("\x1b[?1000h\x1b[?{mode}h").as_bytes());
        modes(&mut h, term.input_modes().expect("modes"));
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.frame(Duration::ZERO);
        assert_eq!(encoded(&h, &mut term), expected.as_bytes(), "{mode}");
    }
    let mut term = Terminal::new(f.size, 0).expect("term");
    term.feed(b"\x1b[?1049h\x1b[?1h");
    modes(&mut h, term.input_modes().expect("modes"));
    h.rt.wheel_event(rune::WheelEvent::new(0.0, -10.0).ticks(Some(-1.0)).at(x, y));
    h.frame(Duration::ZERO);
    assert_eq!(encoded(&h, &mut term), b"\x1bOB\x1bOB\x1bOB");
    term.set_cell_size(f.cell).expect("cell");
    term.feed(b"\x1b[?1000h\x1b[?1016h");
    modes(&mut h, term.input_modes().expect("modes"));
    h.rt.secondary_down(left + 3.25, top + 4.25);
    h.rt.secondary_up(left + 3.25, top + 4.25);
    h.frame(Duration::ZERO);
    assert_eq!(encoded(&h, &mut term), b"\x1b[<2;3;4M\x1b[<2;3;4m");
}

fn browse(h: &mut Headless) {
    tap(h, Key::Command('i'), shortcut(ShortcutId::InsertPath));
}

fn listed(h: &mut Headless, items: &[(&str, bool)]) {
    let entries = items
        .iter()
        .map(|&(name, is_directory)| super::super::paths::Entry {
            name: name.into(),
            is_directory,
        })
        .collect();
    h.post(Msg::Listed(h.rt.state.model.paths.request, Ok(entries)));
    h.frame(Duration::ZERO);
}

#[test]
fn insert_path_navigates_rebases_and_remembers_only_successful_choices() {
    let mut h = focused();
    runtime(&mut h).process = Some(ForegroundProcess {
        name: "zsh".into(),
        is_shell: true,
    });
    browse(&mut h);
    let load = h.rt.state.model.paths.request;
    listed(&mut h, &[("docs", true), ("notes", false)]);
    tap(&mut h, Key::Tab, Mods::NONE);
    assert_ne!(h.rt.state.model.paths.request, load);
    listed(&mut h, &[("guide", false)]);
    tap(&mut h, Key::Backspace, Mods::NONE);
    h.post(Msg::Listed(load, Err("stale".into())));
    listed(&mut h, &[("docs", true), ("notes", false)]);
    tap(&mut h, Key::Down, Mods::NONE);
    tap(&mut h, Key::Text("o".into()), Mods::NONE);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(
        matches!(&writes(&h)[..],[Work::TerminalInput(_,TerminalInput::Paste(v))] if v==b"docs/")
    );
    h.rt.state.model.settings.panes.insert_path_recents = false;
    browse(&mut h);
    listed(&mut h, &[("my file.txt", false)]);
    runtime(&mut h).directory = Some("/other".into());
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(
        matches!(&writes(&h)[..],[Work::TerminalInput(_,TerminalInput::Paste(v))] if v==b"'/tmp/my file.txt'")
    );
    assert_eq!(h.rt.state.model.state.recent_paths(LOCAL), ["/tmp/docs"]);
}

#[test]
fn insert_path_refuses_unsafe_input_cancels_and_rejects_late_answers() {
    let mut h = focused();
    let id = active(&h.rt.state.model.state);
    runtime(&mut h).process = Some(ForegroundProcess {
        name: "ssh".into(),
        is_shell: false,
    });
    browse(&mut h);
    listed(&mut h, &[("my file", false)]);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.state.model.paths.picker.status.is_some());
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(!h.rt.state.model.browsing(id));
    browse(&mut h);
    assert!(h.rt.state.model.browsing(id));
    browse(&mut h);
    assert!(!h.rt.state.model.browsing(id));
    browse(&mut h);
    let request = h.rt.state.model.paths.request;
    h.post(Msg::Listed(request, Err("denied".into())));
    h.frame(Duration::ZERO);
    assert!(h.rt.state.model.paths.picker.active().is_none());
    listed(&mut h, &[("README", false)]);
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Disconnected),
    ));
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.browsing(id));
    assert!(writes(&h).is_empty() && h.rt.state.model.state.recent_paths(LOCAL).is_empty());
}

#[test]
#[cfg(unix)]
fn clipboard_files_override_unquoted_fallback_text() {
    let mut h = focused();
    let board = rune::clipboard::memory();
    h.rt.use_clipboard(&board);
    board.set_content(
        rune::ClipboardContent::new("unsafe; echo text")
            .with_files(["/tmp/a b".into(), "/tmp/c;d".into()]),
    );
    tap(&mut h, Key::Command('v'), shortcut(ShortcutId::Paste));
    assert!(
        matches!(&writes(&h)[..], [Work::TerminalInput(_, TerminalInput::Paste(v))] if v == b"'/tmp/a b' '/tmp/c;d'")
    );
}
