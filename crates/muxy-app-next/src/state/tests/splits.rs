use muxy_app_core::{Direction::Down, Layout};

use super::*;

pub(super) fn window(h: Harness) -> Headless {
    let mut h = h.into_headless((960.0, 620.0), Env::new(true, 2.0));
    h.rt.window_focus(true);
    h.frames(3);
    h
}

pub(super) fn key(h: &mut Headless, id: Id, key: Key) {
    h.press(KeyEvent {
        key,
        mods: input::shortcut(id),
    });
}

#[test]
fn nested_drag_tracks_the_press_without_drift_and_persists_only_the_target() {
    let (mut state, left, right) = split();
    state.split_pane(right, Down).expect("nested");
    let h = Harness::new(stub_boot(state));
    let path = h.desktop.runner.state_path.clone();
    let mut h = window(h);
    let id = h.visible_tab().id;
    let sibling = h.model().frame(left);
    let handle = format!("divider-tab-{id}-[Second]");
    let (x, y) = h.point(&handle);
    h.rt.pointer_down(x, y + 2.0);
    for delta in [17.5, 41.0, -89.0] {
        h.rt.pointer_move(x + 24.0, y + delta + 2.0);
        h.frame(Duration::ZERO);
        let point = h.point(&handle);
        assert!((point.1 - y - delta).abs() <= 0.5);
        assert_eq!(h.model().frame(left), sibling);
    }
    h.rt.pointer_move(x, y + 900.0);
    h.rt.pointer_up(x, y + 900.0);
    h.frame(Duration::ZERO);
    let mut clamped = h.visible_tab().layout.clone();
    clamped
        .set_ratio(&[muxy_app_core::Branch::Second], 1.0)
        .expect("limit");
    assert_eq!(h.visible_tab().layout, clamped);
    let saved = muxy_app_core::store::load(path).expect("saved on release");
    assert_eq!(
        saved.current_project().expect("project").tabs[0].layout,
        clamped
    );
    h.click(&handle);
    h.click_now(&handle);
    assert_eq!(h.visible_tab().layout, clamped);
    key(&mut h, Id::ResizePaneLeft, Key::Left);
    let Layout::Split { ratio, .. } = h.visible_tab().layout else {
        unreachable!()
    };
    assert!(ratio < 0.5);
    key(&mut h, Id::EqualizeSplits, Key::Command('='));
    assert_eq!(
        h.visible_tab().layout,
        clamped.equalized().expect("balanced")
    );
}

#[test]
fn focus_routes_input_and_cycles_the_zoomed_layout() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    key(&mut h, Id::FocusPaneLeft, Key::Left);
    h.press(KeyEvent::from(Key::Text("p".into())));
    let input = h.requests.borrow()[&LOCAL]
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::Input(channel, bytes) => Some((channel, bytes)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(input, [(ChannelId(1), b"p".to_vec())]);
    key(&mut h, Id::ToggleZoomPane, Key::Enter);
    for (id, target) in [(Id::FocusNextPane, right), (Id::FocusPreviousPane, left)] {
        assert!(h.rt.dispatch_action(id.name()));
        h.frame(Duration::ZERO);
        assert_eq!(h.visible_tab().zoomed, Some(target));
        assert_eq!(h.model().visible_panes(), [target]);
    }
    key(&mut h, Id::ToggleZoomPane, Key::Enter);
    assert_eq!(h.model().visible_panes(), [left, right]);
}

#[test]
fn zoom_releases_only_hidden_channels_and_reattaches_the_same_sessions() {
    let (mut h, left, right) = attached_split();
    let tab = h.current().tabs[0].id;
    h.tab(TabCmd::Zoom(right));
    let detached = h.sent(LOCAL).filter_map(|w| {
        if let Work::Detach(c) = w {
            Some(c)
        } else {
            None
        }
    });
    assert!(detached.eq([ChannelId(1)]));
    assert!(h.runtime(right).live().is_some());
    h.tab(TabCmd::Zoom(right));
    h.session(viewport(left));
    assert!(
        sent!(h, Work::Attach {pane, session: Some(s), ..} if pane == left && s == session(42))
    );
    h.local(attached(left, session(42), 3, false));
    h.tab(TabCmd::New);
    for id in [left, right] {
        assert!(h.runtime(id).live().is_none());
    }
    h.tab(TabCmd::Select(tab));
    assert_eq!(h.active(), right);
    assert_eq!(h.desktop.model.visible_panes(), [left, right]);
}

#[test]
fn closing_a_zoomed_tab_checks_hidden_processes_before_removing_any_session() {
    let (mut h, left, right) = attached_split();
    h.tab(TabCmd::Zoom(left));
    h.tab(TabCmd::Close(h.current().tabs[0].id));
    let (check, id) = h.close_check();
    assert_eq!(id, session(42));
    h.local(Update::CloseChecked {
        check,
        session: id,
        result: Ok(None),
    });
    h.check_running();
    h.answer(Answer::Cancel);
    assert_eq!(h.saved().pane_session(right), Some((LOCAL, session(43))));
    assert_eq!(h.saved().pane_session(left), Some((LOCAL, session(42))));
    assert!(!sent!(h, Work::Discard(..)));
}

#[test]
fn close_discards_only_its_session_then_removes_the_empty_tab() {
    let (mut h, left, right) = attached_split();
    h.desktop.model.settings.window.confirm_running_process = false;
    h.session(Close(right));
    assert_eq!(h.active(), left);
    assert!(discarded(&mut h, session(43)));
    assert_eq!(h.saved().pending_discards(LOCAL), [session(43)]);
    assert!(!h.desktop.model.pane_runtime.contains_key(&right));
    h.session(Close(left));
    assert_eq!(h.current().tabs.len(), 0);
    assert!(discarded(&mut h, session(42)));
}

#[test]
fn hiding_a_split_keeps_scrollback_except_at_the_bottom_or_on_new_output() {
    for (offset, follow, output, kept) in [
        (4.0, false, true, true),
        (0.25, false, false, false),
        (4.0, true, false, true),
        (4.0, true, true, false),
    ] {
        let (mut h, left, right) = attached_split();
        let model = &mut h.desktop.model;
        model.terminal.options.scroll_on_output = follow;
        let pane = model.pane_runtime.get_mut(&left).expect("left");
        let Some(Screen::Live(_, t)) = &mut pane.screen else {
            unreachable!()
        };
        t.grid.replace_history(history::page(700, 200, 42));
        let mut grid = t.grid.clone();
        if output {
            grid.rows[0] = vec![run("new output")];
        }
        let reply = |channel| {
            let mut reply = attached(left, session(42), channel, false);
            if let Update::Attached { attachment, .. } = &mut reply {
                attachment.terminal.grid = grid.clone();
            }
            reply
        };
        model.scroll_to(left, offset, &mut Vec::new());
        assert!(h.runtime(left).scroll.view.is_some());
        h.tab(TabCmd::Zoom(right));
        h.tab(TabCmd::Zoom(right));
        h.session(viewport(left));
        h.tab(TabCmd::Zoom(right));
        h.local(reply(3));
        assert_eq!(h.runtime(left).scroll.view.is_some(), kept);
        h.tab(TabCmd::Zoom(right));
        h.session(viewport(left));
        h.local(reply(4));
        assert!(h.runtime(left).live().is_some());
        assert_eq!(h.runtime(left).scroll.view.is_some(), kept);
        if kept {
            assert!((h.runtime(left).scroll.offset - offset).abs() < f64::EPSILON);
        }
    }
}

#[test]
fn split_uses_only_an_allowed_absolute_directory_and_reaps_late_creation() {
    use muxy_app_core::settings::NewPaneDirectory::{Current, Project};
    let cwd = std::env::temp_dir().join("child");
    for (setting, reported, inherit) in [
        (Project, ServerPath::from(&cwd), false),
        (Current, ServerPath::from(&cwd), true),
        (Current, ServerPath::from("relative"), false),
        (Current, ServerPath::from(""), false),
    ] {
        let (mut h, _, right) = attached_split();
        h.desktop.model.settings.panes.new_pane_directory = setting;
        let event = muxy_protocol::MetadataEvent::Directory(reported);
        h.event(
            LOCAL,
            ClientEvent::Metadata {
                channel: ChannelId(2),
                event,
            },
        );
        let folder = if inherit {
            &cwd
        } else {
            &h.current().directory
        }
        .clone();
        h.tab(TabCmd::Split(right, Down));
        let id = h.active();
        assert!(
            sent!(h, Work::Attach {pane, session:None, directory, ..} if pane == id && directory == folder)
        );
        h.session(Close(id));
        h.local(attached(id, session(44), 3, true));
        assert!(h.saved().pending_discards(LOCAL).contains(&session(44)));
        assert!(h.state().pane(id).is_none());
    }
}

#[test]
fn a_new_tab_inherits_only_from_its_own_project_and_source_window() {
    use muxy_app_core::settings::NewPaneDirectory::{Current, Project};
    for (setting, other, detached, inherit) in [
        (Project, false, false, false),
        (Current, false, false, true),
        (Current, true, false, false),
        (Current, false, true, true),
    ] {
        let (mut state, first, second, _, mut source) = two_projects();
        let mut win = Win::Main;
        if detached {
            let tab = state.open_terminal_tab(second).expect("tab");
            source = active(&state);
            win = Win::Tab(state.move_tab_to_window(tab, None).expect("window"));
        }
        bind(&mut state, source, 42);
        acknowledge(&mut state);
        let mut h = ready(state, &[42]);
        h.desktop.model.settings.panes.new_pane_directory = setting;
        h.session(viewport(source));
        let cwd = std::env::temp_dir().join("source");
        let mut reply = attached(source, session(42), 1, false);
        if let Update::Attached { attachment, .. } = &mut reply {
            attachment.directory = ServerPath::from(&cwd);
        }
        h.local(reply);
        h.send(Msg::Tab(
            win,
            if other {
                TabCmd::In(first)
            } else {
                TabCmd::New
            },
        ));
        let opened = h.active();
        assert_ne!(source, opened);
        let project = h.current();
        assert_eq!(project.id, if other { first } else { second });
        let expected = if inherit { &cwd } else { &project.directory };
        let mut state = h.state().clone();
        assert_eq!(
            state.prepare_creation(opened, &project.directory),
            ServerPath::from(expected)
        );
    }
}

fn press(h: &mut Headless, pane: PaneId, action: &str) {
    let name = format!("header-{action}-{pane}");
    let (x, y) = h.point(&name);
    h.rt.pointer_move(x, y);
    h.frame(Duration::from_millis(150));
    h.click_now(&name);
}

#[test]
fn header_actions_target_their_pane_and_expose_focus_and_zoom() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    let describe = |h: &Headless, id| {
        let tree = h.rt.accessibility_tree();
        let key = format!("frame-{id}");
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(&key))
            .expect("accessible pane");
        assert!(node.label().is_some_and(|s| s.contains(&program().name)));
        node.description().map(str::to_owned)
    };
    let focused = describe(&h, right).expect("focused");
    assert_eq!(describe(&h, left), None);
    press(&mut h, left, "maximize");
    assert_eq!(h.visible_tab().zoomed, Some(left));
    let state = describe(&h, left).expect("zoomed");
    assert!(state.contains(&focused) && state != focused);
    press(&mut h, left, "restore");
    assert_eq!(describe(&h, left), Some(focused));
    assert_eq!(describe(&h, right), None);
    press(&mut h, right, "split-down");
    let new = h.model().active(Win::Main).expect("new pane");
    assert_ne!(new, right);
    assert_eq!(h.visible_tab().layout.leaves(), [left, right, new]);
    assert_eq!(
        h.layout().neighbor(new, muxy_app_core::Direction::Up),
        Some(right)
    );
}

#[test]
fn closing_a_narrow_inactive_split_preserves_keyboard_routing_and_the_pinned_last_pane() {
    let (mut h, left, right) = attached_split();
    let id = h.current().tabs[0].id;
    h.tab(TabCmd::Pin(id));
    h.desktop.model.settings.window.confirm_running_process = false;
    h.desktop
        .model
        .state
        .set_ratio(id, &[], 0.15)
        .expect("narrow");
    let mut h = window(h);
    press(&mut h, left, "close");
    assert_eq!(h.visible_tab().layout.leaves(), [right]);
    h.frame(Duration::from_millis(300));
    h.press(KeyEvent::from(Key::Text("p".into())));
    assert!(
        h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(w,Work::Input(ChannelId(2),bytes) if bytes==b"p"))
    );
    assert!(h.rt.find(&format!("header-close-{right}")).is_none());
    assert!(h.rt.find(&format!("header-maximize-{right}")).is_none());
    press(&mut h, right, "split-right");
    assert_eq!(h.visible_tab().panes.len(), 2);
}

#[test]
fn header_preference_survives_reload_and_only_terminals_offer_header_actions() {
    let (mut h, left, _) = attached_split();
    let path = h.profile.path().join("settings.toml");
    h.desktop.model.settings.appearance.pane_headers = false;
    h.desktop
        .model
        .settings
        .appearance
        .save(&path)
        .expect("save");
    h.desktop.model.settings = muxy_app_core::settings::Settings::load(&path).expect("reload");
    let mut h = window(h);
    assert!(h.rt.find(&format!("header-{left}")).is_none());
    key(&mut h, Id::FocusPaneLeft, Key::Left);
    assert_eq!(h.model().active(Win::Main), Some(left));
    let (mut state, _) = terminal();
    state
        .show_settings_tab(None, "Preferences")
        .expect("settings");
    let settings = active(&state);
    let h = window(Harness::new(stub_boot(state)));
    assert!(h.rt.find(&format!("pane-{settings}")).is_some());
    assert!(h.rt.find(&format!("header-{settings}")).is_none());
}

#[test]
fn the_terminal_menu_equalizes_the_clicked_split() {
    let (mut h, left, _) = attached_split();
    let id = h.current().tabs[0].id;
    h.desktop
        .model
        .state
        .set_ratio(id, &[], 0.25)
        .expect("resize");
    let mut h = window(h);
    let expected = h.visible_tab().layout.equalized().expect("uneven");
    for target in ["grid", "header-handle"] {
        let (x, y) = h.point(&format!("{target}-{left}"));
        h.secondary_click(x, y);
        h.frame(Duration::from_millis(350));
        h.click_now(Id::EqualizeSplits.name());
        assert_eq!(h.visible_tab().layout, expected);
        assert_eq!(h.model().active(Win::Main), Some(left));
        key(&mut h, Id::ResizePaneLeft, Key::Left);
        assert_ne!(h.visible_tab().layout, expected);
    }
}

#[test]
fn shell_metadata_belongs_in_the_header_and_a_title_can_include_the_directory() {
    use muxy_protocol::MetadataEvent::{Directory, ForegroundProcess, Title};
    let (mut h, left, _) = attached_split();
    let folder = std::env::temp_dir().join("workspace");
    let channel = ChannelId(1);
    for event in [
        Directory(ServerPath::from(folder)),
        ForegroundProcess {
            name: "-zsh".into(),
            is_shell: true,
        },
    ] {
        h.event(LOCAL, ClientEvent::Metadata { channel, event });
    }
    let text = |h: &Harness| {
        h.desktop
            .model
            .header_text(h.state().pane(left).expect("pane"))
    };
    let (shell, path) = text(&h);
    assert_eq!(shell, "zsh");
    assert_ne!(h.state().pane(left).expect("pane").title, shell);
    let title = format!("editor {}", path.expect("directory"));
    h.event(
        LOCAL,
        ClientEvent::Metadata {
            channel,
            event: Title(title.clone()),
        },
    );
    assert_eq!(text(&h), (title, None));
}

#[test]
fn a_program_can_change_and_restore_its_header_background_without_losing_contrast() {
    let (mut h, left, _) = attached_split();
    let colors = |h: &Harness| h.desktop.paint[&(Win::Main, left)].header_colors();
    let initial = colors(&h);
    let mut frame = row_frame(1, 0, "");
    let mut fill = run(&" ".repeat(usize::from(SIZE.cols)));
    fill.style.bg = muxy_protocol::Color::Rgb(255, 255, 255);
    frame.rows = (0..SIZE.rows)
        .map(|index| Row {
            index,
            runs: vec![fill.clone()],
        })
        .collect();
    h.event(
        LOCAL,
        ClientEvent::Frame {
            channel: ChannelId(1),
            frame: frame.clone(),
        },
    );
    let [bg, ink] = colors(&h);
    assert_ne!(bg, initial[0]);
    assert!(bg.luminance() - ink.luminance() > (bg.luminance() - initial[1].luminance()).abs());
    for row in &mut frame.rows {
        row.runs.clear();
    }
    frame.seq += 1;
    h.event(
        LOCAL,
        ClientEvent::Frame {
            channel: ChannelId(1),
            frame,
        },
    );
    assert_eq!(colors(&h), initial);
}

#[test]
fn unchanged_split_frames_are_acknowledged_without_repainting_either_grid() {
    let (h, left, _) = attached_split();
    let mut h = window(h);
    let channel = ChannelId(1);
    let mut frame = row_frame(8, 0, "");
    frame.rows.clear();
    let grid = h.model().live_grid(left).expect("left");
    frame.size = grid.size;
    frame.cursor = grid.cursor;
    let before = h.rt.retained_stats().regions_rebuilt;
    h.send_local(Update::Event(ClientEvent::Frame { channel, frame }));
    assert!(
        h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(w,Work::Ack(c,8) if c==channel))
    );
    assert_eq!(h.rt.retained_stats().regions_rebuilt, before);
}

#[test]
fn terminal_menu_routes_clipboard_to_the_clicked_split_and_respects_mouse_reporting() {
    let (mut h, left, right) = attached_split();
    h.event(
        LOCAL,
        ClientEvent::Frame {
            channel: ChannelId(1),
            frame: row_frame(1, 0, "split output"),
        },
    );
    let mut h = window(h);
    let board = rune::clipboard::memory();
    h.rt.use_clipboard(&board);
    let point = h.point(&format!("grid-{left}"));
    let open = |h: &mut Headless| {
        h.rt.secondary_down(point.0, point.1);
        h.rt.secondary_up(point.0, point.1);
        h.frame(Duration::from_millis(350));
        h.main_ui().pane_menu.is_open()
    };
    assert!(open(&mut h));
    h.click_and_settle(Id::SelectAll.name());
    let s = h.model();
    assert_eq!(s.active(Win::Main), Some(left));
    assert!(s.pane_runtime[&right].selection.is_none());
    key(&mut h, Id::Copy, Key::Command('c'));
    assert!(board.text().is_some_and(|t| t.contains("split output")));
    board.set_text("paste target");
    assert!(open(&mut h));
    h.click_and_settle(Id::Paste.name());
    assert!(
        h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(w,Work::Input(ChannelId(1),b) if b==b"paste target"))
    );
    input::modes(
        &mut h,
        muxy_protocol::InputModes {
            mouse_tracking: true,
            ..Default::default()
        },
    );
    assert!(!open(&mut h));
    h.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::SHIFT));
    assert!(open(&mut h));
    h.key(Key::Escape.into());
    h.frame(Duration::from_millis(350));
    h.rt.update(move |_, tx| assert_eq!(tx.focused(), Some(format!("pane-{left}").as_str())));
}

#[test]
fn new_tab_works_without_a_click_in_an_empty_project() {
    let (mut h, _) = home();
    h.identify(vec![]);
    let mut empty = h.focused_window();
    empty.rt.update(|_, tx| assert!(tx.focused().is_some()));
    key(&mut empty, Id::NewTab, Key::Command('t'));
    assert_eq!(empty.current().tabs.len(), 1);
}

#[test]
fn shortcuts_reach_the_surviving_pane_after_close_confirmation() {
    let (mut h, left, right) = attached_split();
    h.session(Close(right));
    h.check_running();
    let mut h = h.focused_window();
    h.press(Key::Enter.into());
    h.frame(Duration::from_millis(400));
    h.frames(2);
    assert_eq!(h.model().visible_panes(), [left]);
    assert!(h.context("TerminalPane"));
    key(&mut h, Id::NewTab, Key::Command('t'));
    assert_eq!(h.current().tabs.len(), 2);
}
