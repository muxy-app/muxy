use super::*;
use crate::state::moves::{Destination, Moving};
use muxy_app_core::TabPlace;
use muxy_protocol::Feature;

fn projects(state: &mut AppState) -> (ProjectId, ProjectId) {
    let home = state.current_project_id().expect("home");
    let other = state.add_project(LOCAL, directory()).expect("other");
    acknowledge(state);
    state.select_project(home).expect("select");
    (home, other)
}

fn enable(h: &mut Harness) {
    h.desktop
        .model
        .servers
        .get_mut(&LOCAL)
        .expect("server")
        .features
        .push(Feature::SESSION_MOVE);
}

#[test]
fn only_move_a_shared_session_together_and_once_until_confirmed() {
    let (mut s, first, second) = split();
    bind(&mut s, second, 42);
    let (home, other) = projects(&mut s);
    let tab = Moving::Tab(s.pane_tab(first).expect("tab"));
    let mut h = ready(s, &[42]);
    let place = TabPlace::end(other);
    let before = h.state().clone();
    h.tab(tab.to(place));
    assert_eq!(*h.state(), before);
    enable(&mut h);
    h.tab(Moving::Pane(second).to(place));
    assert_eq!(*h.state(), before);
    h.fail_next_save();
    h.tab(tab.to(place));
    assert_eq!(*h.state(), before);
    assert!(!sent!(h, Work::MoveSession(..)));
    h.tab(tab.to(place));
    assert_eq!(
        h.sent(LOCAL)
            .filter(|w| matches!(w, Work::MoveSession(id,p) if *id==session(42) && *p==other))
            .count(),
        1
    );
    assert_eq!(h.saved().current_project_id(), Some(other));
    h.tab(tab.to(TabPlace::end(home)));
    assert_eq!(h.current().id, other);
    h.local(Update::SessionMoved {
        session: session(42),
        result: Ok(()),
    });
    h.tab(tab.to(TabPlace::end(home)));
    assert_eq!(h.current().id, home);
    assert!(sent!(h,Work::MoveSession(_,p) if p==home));
}

#[test]
fn uncertain_moves_retry_once_then_replay_and_roll_back_on_refusal() {
    let (mut s, p) = terminal();
    let (home, other) = projects(&mut s);
    let mut h = ready(s, &[42]);
    enable(&mut h);
    h.tab(Moving::Pane(p).to(TabPlace::end(other)));
    for sent in [true, true, false] {
        assert_eq!(
            sent!(h,Work::MoveSession(_,project) if project==other),
            sent
        );
        assert!(h.saved().pending_session_move(LOCAL, session(42)).is_some());
        if sent {
            h.local(Update::SessionMoved {
                session: session(42),
                result: Err(ClientError::Timeout),
            });
        }
    }
    h.reconnect();
    enable(&mut h);
    h.identify(vec![info(home, 42)]);
    assert!(sent!(h,Work::MoveSession(_,project) if project==other));
    h.local(Update::SessionMoved {
        session: session(42),
        result: Err(rejected(ErrorCode::UnknownProject)),
    });
    let saved = h.saved();
    assert_eq!(saved.pane_project(p).expect("owner").id, home);
    assert_eq!(saved.pane_session(p), Some((LOCAL, session(42))));
    assert!(saved.pending_session_move(LOCAL, session(42)).is_none());
    assert_eq!(saved.project(other).expect("other").tabs, []);
}

#[test]
fn pending_creation_can_detach_but_cannot_change_projects() {
    let (mut s, p) = terminal();
    let (home, other) = projects(&mut s);
    let mut h = ready(s, &[42]);
    enable(&mut h);
    h.tab(TabCmd::New);
    let pane = h.active();
    h.session(SessionCmd::Attach(pane, SIZE));
    let tab = Moving::Tab(h.state().pane_tab(pane).expect("tab"));
    h.tab(tab.to(TabPlace::end(other)));
    assert_eq!(h.state().pane_project(pane).expect("original").id, home);
    h.tab(TabCmd::Drop(tab, Destination::Window(None)));
    assert!(h.saved().pane_window(pane).is_some());
    assert_eq!(h.active(), p);
}

use super::tabs::{choose, fixture, window};
use muxy_core::shortcuts::ShortcutId as Id;

#[test]
fn detached_panes_keep_their_channels_and_return_from_their_own_window() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    let (x, y) = h.rt.find(&format!("header-handle-{left}")).expect("handle");
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    h.frame(Duration::from_millis(350));
    h.click(Id::MovePaneToNewTab.name());
    h.frame(Duration::from_millis(350));
    let tab = h.rt.state.model.main_tab().expect("new tab").id;
    assert_ne!(h.rt.state.model.state.pane_tab(right), Some(tab));
    choose(&mut h, tab, "detach");
    let id = h.rt.state.model.state.pane_window(left).expect("detached");
    assert_eq!(h.rt.state.model.active(Win::Main), Some(right));
    assert_eq!(h.rt.state.model.active(Win::Tab(id)), Some(left));
    assert!(h.rt.state.paint.contains_key(&(Win::Tab(id), left)));
    h.rt.with_window(&id.to_string(), |w| {
        w.frame(0.0);
        assert!(w.find(&format!("grid-{left}")).is_some());
        w.click(&format!("header-return-{left}"));
    })
    .expect("shared window");
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    assert_eq!(h.rt.state.model.active(Win::Main), Some(left));
    assert!(h.rt.state.model.state.pane_window(left).is_none());
    assert_eq!(h.rt.shared_window_keys(), [] as [&str; 0]);
}

#[test]
fn restored_window_close_removes_only_its_tab() {
    let (mut h, [a, b]) = fixture();
    h.tab(TabCmd::Drop(Moving::Tab(b), Destination::Window(None)));
    let id = h.saved().tab_windows().next().expect("detached").2.id;
    let mut h = window(Harness::new(stub_boot(h.saved())));
    h.rt.request_close_window(&id.to_string());
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    let model = &h.rt.state.model;
    assert!(model.state.tab_window(id).is_none());
    assert_eq!(model.main_tab().expect("remaining").id, a);
    assert_eq!(h.rt.shared_window_keys(), [] as [&str; 0]);
}

use crate::test_support::Headless;
use rune::{Key, Mods, PhysicalInput};

fn press(h: &mut Headless, key: &str, to: (f32, f32)) {
    let (x, y) = h.rt.find(key).expect("source");
    h.rt.pointer_down(x, y);
    h.frame(Duration::ZERO);
    h.rt.pointer_move(to.0, to.1);
    h.frame(Duration::from_millis(16));
}

fn release(h: &mut Headless, (x, y): (f32, f32)) {
    h.rt.pointer_up(x, y);
    for _ in 0..3 {
        h.frame(Duration::from_millis(350));
    }
    assert!(h.rt.state.model.gesture.is_none());
}

#[test]
fn tab_edges_split_beside_the_previous_tab_and_rejoining_removes_the_group() {
    let (h, [first, _, last]) = fixture();
    let mut h = window(h);
    h.click(&format!("tab-cell-{first}"));
    h.frame(Duration::ZERO);
    let start = format!("tab-cell-{last}");
    let edge = (890.0, 300.0);
    press(&mut h, &start, edge);
    release(&mut h, edge);
    let s = &h.rt.state.model.state;
    let project = s.current_project_id().expect("home");
    assert_eq!(s.visible_tabs(project), [first, last]);
    let target =
        h.rt.find(&format!("tab-cell-{first}"))
            .expect("first group");
    press(&mut h, &start, target);
    release(&mut h, target);
    let s = &h.rt.state.model.state;
    assert!(s.current_project().expect("home").groups().is_none());
    assert_eq!(s.visible_tabs(project), [last]);
}

#[test]
fn dragging_from_the_handle_or_with_command_previews_then_docks_at_the_outer_edge() {
    let (mut s, first, second) = split();
    let third = s
        .split_pane(second, muxy_app_core::Direction::Down)
        .expect("third");
    let mut h = window(Harness::new(stub_boot(s)));
    let handle = format!("header-handle-{third}");
    let before = h.rt.state.model.main_tab().expect("tab").layout.clone();
    press(&mut h, &handle, (748.0, 482.0));
    for x in (50..900).step_by(50) {
        h.rt.pointer_move(f32::from(u16::try_from(x).expect("x")), 420.0);
        h.frame(Duration::from_millis(16));
        assert!(h.rt.find("drop-mark").is_some() && h.rt.find("move-chip").is_some());
    }
    h.key(Key::Escape.into());
    h.frame(Duration::from_millis(350));
    assert!(h.rt.state.model.gesture.is_none());
    assert_eq!(h.rt.state.model.main_tab().expect("tab").layout, before);
    h.rt.physical_input(PhysicalInput::Modifiers(Mods {
        logo: true,
        ..Mods::NONE
    }));
    let edge = (894.0, 300.0);
    press(&mut h, &format!("pane-{third}"), edge);
    release(&mut h, edge);
    let layout = &h.rt.state.model.main_tab().expect("tab").layout;
    assert_eq!(layout.leaves(), [first, second, third]);
    assert!(
        layout
            .rects()
            .iter()
            .all(|(_, r)| (r[2] - 1.0 / 3.0).abs() < 0.01)
    );
}

#[test]
fn stale_preview_cannot_swap_after_a_resize_or_a_split_edit() {
    for resize in [false, true] {
        let (h, left, right) = attached_split();
        let mut h = window(h);
        let target = h.rt.find(&format!("grid-{left}")).expect("target");
        press(&mut h, &format!("header-handle-{right}"), target);
        assert!(h.rt.find("drop-mark").is_some());
        if resize {
            h.rt.set_viewport((1100., 700.), 1.0);
        } else {
            h.post(Msg::Tab(Win::Main, TabCmd::Resize(Right)));
        }
        h.frame(Duration::ZERO);
        let before = h.rt.state.model.state.clone();
        release(&mut h, target);
        assert_eq!(before, h.rt.state.model.state);
    }
}

#[test]
fn pane_drop_inserts_a_tab_and_only_a_handle_can_tear_it_off() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    let start = format!("header-handle-{right}");
    let tab = h.rt.state.model.main_tab().expect("tab").id;
    let (x, y) = h.rt.find(&format!("tab-cell-{tab}")).expect("cell");
    let target = (x - 12., y);
    press(&mut h, &start, target);
    release(&mut h, target);
    let model = &h.rt.state.model;
    let added = model.state.pane_tab(right).expect("inserted");
    assert_eq!(
        model.state.current_project().expect("home").group_tabs(tab),
        [added, tab]
    );
    let outside = (930.0, 360.0);
    let (_, y) = h.rt.find(&start).expect("handle");
    h.rt.pointer_down(590.0, y);
    h.rt.pointer_move(outside.0, outside.1);
    release(&mut h, outside);
    assert_eq!(h.rt.state.model.state.pane_window(right), None);
    press(&mut h, &start, outside);
    release(&mut h, outside);
    assert!(h.rt.state.model.state.pane_window(right).is_some());
    assert_eq!(h.rt.state.model.active(Win::Main), Some(left));
}

#[test]
fn dragging_a_tab_to_a_project_reassigns_its_live_session() {
    let (mut s, pane) = terminal();
    let tab = s.pane_tab(pane).expect("tab");
    let (_, other) = projects(&mut s);
    let mut h = ready(s, &[42]);
    enable(&mut h);
    h.session(viewport(pane));
    h.attached(LOCAL, pane, session(42), false);
    let mut h = window(h);
    let place =
        h.rt.find(&format!("project-{other}-false"))
            .expect("project");
    press(&mut h, &format!("tab-cell-{tab}"), place);
    release(&mut h, place);
    let s = &h.rt.state.model.state;
    assert_eq!(s.pane_tab(pane), Some(tab));
    assert_eq!(s.pane_session(pane), Some((LOCAL, session(42))));
    assert_eq!(
        s.pending_session_move(LOCAL, session(42))
            .expect("transfer")
            .project,
        other
    );
}

#[test]
fn dragging_a_tab_out_keeps_the_same_pane_in_a_second_window() {
    let (h, [first, last]) = fixture();
    let pane = h.active();
    let mut h = window(h);
    let outside = (940.0, 100.0);
    press(&mut h, &format!("tab-cell-{last}"), outside);
    release(&mut h, outside);
    let model = &h.rt.state.model;
    let id = model.state.pane_window(pane).expect("detached");
    assert_eq!(h.rt.shared_window_keys(), [id.to_string()]);
    assert_eq!(model.main_tab().expect("remaining").id, first);
    assert_eq!(model.active(Win::Tab(id)), Some(pane));
    h.rt.with_window(&id.to_string(), |w| {
        w.frame(0.0);
        let (x, y) = w.find(&format!("header-handle-{pane}")).expect("handle");
        w.secondary_down(x, y);
        w.secondary_up(x, y);
        w.frame(0.35);
        w.click(Id::MoveTabToMainWindow.name());
    })
    .expect("shared window");
    h.frame(Duration::from_millis(350));
    assert_eq!(h.rt.state.model.active(Win::Main), Some(pane));
    assert_eq!(h.rt.state.model.main_tab().expect("returned").id, last);
}

#[test]
fn detached_titlebar_drags_the_window_without_starting_a_pane_move() {
    for headers in [false, true] {
        let (mut h, [tab]) = fixture();
        let pane = h.active();
        h.desktop.model.settings.appearance.pane_headers = headers;
        h.tab(TabCmd::Drop(Moving::Tab(tab), Destination::Window(None)));
        let id = h.saved().pane_window(pane).expect("detached");
        let mut h = window(h);
        h.rt.with_window(&id.to_string(), |w| {
            w.frame(0.0);
            let area = if headers {
                format!("header-space-{pane}")
            } else {
                format!("tab-window-titlebar-{pane}")
            };
            let (x, y) = w.find(&area).expect("drag area");
            w.pointer_down(x, y);
            w.pointer_move(x + 40.0, y);
            assert_eq!(w.take_titlebar_action(), Some(rune::TitlebarAction::Drag));
            w.pointer_up(x + 40.0, y);
        })
        .expect("shared window");
        assert!(h.rt.state.model.gesture.is_none());
        assert_eq!(h.rt.state.model.state.pane_window(pane), Some(id));
    }
}

use super::chrome::command;
use crate::state::floating::Action;
use muxy_app_core::{FloatScope, TabWindowId};

fn float_id(h: &Headless, pane: PaneId) -> TabWindowId {
    h.rt.state
        .model
        .state
        .pane_window(pane)
        .expect("floating pane")
}

fn settle(h: &mut Headless) {
    for _ in 0..3 {
        h.frame(Duration::from_millis(350));
    }
}

#[test]
fn float_header_and_fallback_move_resize_minimize_restore_and_dock() {
    for headers in [false, true] {
        let (mut h, [background, returned]) = fixture();
        let pane = h.active();
        h.desktop.model.settings.appearance.pane_headers = headers;
        let mut h = window(h);
        let check_focus = |h: &mut Headless| {
            let key = format!("pane-{pane}");
            h.rt.update(|_, tx| assert_eq!(tx.focused(), Some(key.as_str())));
        };
        if headers {
            h.click(&format!("header-float-{pane}"));
        } else {
            command(&mut h, Id::FloatPane);
        }
        settle(&mut h);
        check_focus(&mut h);
        let id = float_id(&h, pane);
        let frame = |h: &Headless| {
            h.rt.state
                .model
                .state
                .tab_window(id)
                .expect("tab")
                .2
                .floating()
                .expect("float")
                .frame
                .expect("placed")
        };
        let before = frame(&h);
        let area = if headers {
            format!("header-space-{pane}")
        } else {
            format!("tab-window-titlebar-{pane}")
        };
        let drag = |h: &mut Headless, key: &str, dx, dy| {
            let (x, y) = h.rt.find(key).expect("drag target");
            let to = (x + dx, y + dy);
            press(h, key, to);
            release(h, to);
        };
        drag(&mut h, &area, 48., 32.);
        let [x, y, width, height] = frame(&h);
        assert_eq!([x, y], [before[0] + 48., before[1] + 32.]);
        drag(&mut h, &format!("float-{id}-1-1"), -50., -50.);
        let resized = frame(&h);
        assert_eq!(resized, [x, y, width - 50., height - 50.]);
        h.click(&format!("header-scope-{pane}"));
        h.click(&format!("header-minimize-{pane}"));
        settle(&mut h);
        let model = &h.rt.state.model;
        assert_eq!(model.main_tab().expect("background").id, background);
        assert_eq!(model.active(Win::Main), model.state.window().active_pane);
        let floating = model
            .state
            .tab_window(id)
            .expect("tab")
            .2
            .floating()
            .expect("float");
        assert!(floating.minimized && floating.scope == FloatScope::AllProjects);
        h.click(&format!("restore-{id}"));
        settle(&mut h);
        check_focus(&mut h);
        assert_eq!(frame(&h), resized);
        assert_eq!(h.rt.state.model.active(Win::Main), Some(pane));
        h.click(&format!("header-dock-{pane}"));
        settle(&mut h);
        check_focus(&mut h);
        assert_eq!(h.rt.state.model.main_tab().expect("returned").id, returned);
        assert_eq!(h.rt.state.model.floats.stack, [] as [TabWindowId; 0]);
    }
}

#[test]
fn float_receives_splits_and_returns_focus_to_the_selected_tab() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    let tab = h.rt.state.model.main_tab().expect("split").id;
    let (x, y) =
        h.rt.find(&format!("header-handle-{right}"))
            .expect("handle");
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    settle(&mut h);
    h.click(Id::FloatPane.name());
    settle(&mut h);
    let id = float_id(&h, right);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(right));
    command(&mut h, Id::SplitDown);
    settle(&mut h);
    let added = h.rt.state.model.active(Win::Main).expect("new pane");
    assert_ne!(added, right);
    assert_eq!(float_id(&h, added), id);
    h.click(&format!("tab-cell-{tab}"));
    settle(&mut h);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(left));
    let target = h.rt.find(&format!("grid-{right}")).expect("right");
    press(&mut h, &format!("header-handle-{left}"), target);
    release(&mut h, target);
    assert_eq!(float_id(&h, left), id);
    assert_eq!(h.rt.state.model.main_tab().expect("swap").id, tab);
    assert_eq!(h.rt.state.model.state.pane_tab(right), Some(tab));
    assert_eq!(h.rt.state.model.active(Win::Main), Some(left));
    command(&mut h, Id::MovePaneToNewTab);
    settle(&mut h);
    assert!(h.rt.state.model.state.pane_window(left).is_none());
    assert_eq!(float_id(&h, added), id);
}

#[test]
fn hidden_minimized_split_survives_reload_and_session_activation() {
    let (mut s, first, second) = split();
    let (home, other) = projects(&mut s);
    let mut h = ready(s, &[42, 43]);
    h.fail_next_save();
    h.tab(TabCmd::Float(Action::Float(second)));
    assert!(h.state().pane_window(second).is_none());
    h.tab(TabCmd::Float(Action::Float(second)));
    let id = h.state().pane_window(second).expect("float");
    h.tab(TabCmd::Split(second, Right));
    let extra = h.desktop.model.active(Win::Main).expect("split");
    h.tab(TabCmd::Float(Action::Minimize(id)));
    h.tab(TabCmd::Float(Action::Toggle));
    h.send(Msg::Project(Win::Main, ProjectCmd::Select(other)));
    let mut h = Harness::new(stub_boot(h.saved()));
    h.identify(vec![info(home, 42), info(home, 43)]);
    assert!(h.state().floats_hidden());
    h.tab(TabCmd::Float(Action::Toggle));
    assert!(!h.desktop.model.shown_float(id, true));
    h.send(Msg::Project(Win::Main, ProjectCmd::Select(home)));
    assert!(h.desktop.model.shown_float(id, true));
    assert_eq!(h.desktop.model.active(Win::Main), Some(first));
    h.send(Msg::Project(Win::Main, ProjectCmd::Select(other)));
    h.tab(TabCmd::Float(Action::Toggle));
    h.send(Msg::Open(
        Some(muxy_app_core::session_link::SessionLink {
            session: session(43),
            server: None,
            split: None,
        }),
        vec![],
    ));
    assert_eq!(h.desktop.model.active(Win::Main), Some(second));
    assert_eq!(h.saved().current_project_id(), Some(home));
    assert!(h.desktop.model.visible_panes().contains(&extra));
    assert!(h.desktop.model.shown_float(id, false));
}

#[test]
fn overlapping_floats_restore_the_front_window_and_dock_independently() {
    let (h, [a, _, _]) = fixture();
    let p = h.active();
    let mut h = window(h);
    command(&mut h, Id::FloatPane);
    settle(&mut h);
    let id = float_id(&h, p);
    h.click(&format!("tab-cell-{a}"));
    command(&mut h, Id::FloatPane);
    settle(&mut h);
    let q = h.rt.state.model.active(Win::Main).expect("second");
    let other = float_id(&h, q);
    assert_ne!(id, other);
    h.click(&format!("header-space-{p}"));
    command(&mut h, Id::ToggleFloatingTerminals);
    assert!(h.rt.state.model.state.floats_hidden());
    command(&mut h, Id::ToggleFloatingTerminals);
    settle(&mut h);
    assert_eq!(h.rt.state.model.floats.stack, [other, id]);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(p));
    command(&mut h, Id::MoveTabToNewWindow);
    settle(&mut h);
    assert_eq!(h.rt.shared_window_keys(), [id.to_string()]);
    h.rt.with_window(&id.to_string(), |w| {
        w.frame(0.);
        w.click(&format!("header-float-{p}"));
    })
    .expect("shared");
    settle(&mut h);
    assert_eq!(h.rt.shared_window_keys(), [] as [&str; 0]);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(p));
    command(&mut h, Id::DockFloatingTerminal);
    assert_eq!(h.rt.state.model.floats.stack, [other]);
}

#[test]
fn detached_history_visits_both_windows_and_saves_placement_separately() {
    let (mut h, [a, b]) = fixture();
    let pane = h.active();
    h.tab(TabCmd::Select(a));
    h.tab(TabCmd::Drop(Moving::Tab(b), Destination::Window(None)));
    let id = h.state().pane_window(pane).expect("detached");
    let bounds = muxy_app_core::WindowBounds {
        x: -1024.,
        y: 100.,
        width: 865.,
        height: 525.,
    };
    h.send(Msg::Window(Win::Tab(id), WindowCmd::Bounds(bounds)));
    h.advance(Duration::from_millis(300));
    assert_eq!(
        h.saved().tab_window(id).expect("saved").2.bounds,
        Some(bounds)
    );
    assert_ne!(h.saved().window().bounds, Some(bounds));
    for (action, tab) in [(Id::NavigateBack, a), (Id::NavigateForward, b)] {
        let win = h.desktop.model.foreground;
        let command = crate::commands::all()
            .find(|c| c.shortcut == Some(action))
            .expect("navigation");
        h.send(command.message(win));
        assert_eq!(
            h.desktop.model.location().expect("destination").tab,
            Some(tab)
        );
    }
    assert_eq!(h.desktop.model.foreground, Win::Tab(id));
}

#[test]
fn overflowing_minimized_terminals_restore_independently_from_the_keyboard() {
    let (mut h, _) = fixture::<9>();
    let mut ids = Vec::new();
    for _ in 0..7 {
        let pane = h.active();
        h.tab(TabCmd::Float(Action::Float(pane)));
        let id = h.state().pane_window(pane).expect("float");
        h.tab(TabCmd::Float(Action::Minimize(id)));
        ids.push((id, pane));
    }
    let mut h = window(h);
    let (x, y) = h.rt.find("minimized").expect("pills");
    h.rt.wheel_event(rune::WheelEvent::new(0., -500.).at(x, y).notch(true));
    settle(&mut h);
    assert!(
        h.rt.scroll_offset_f64("minimized")
            .is_some_and(|(x, _)| x > 0.)
    );
    for key in [Key::Enter, Key::Text(" ".into())] {
        let (id, pane) = ids.pop().expect("next minimized");
        h.rt.update(|_, tx| tx.focus(format!("restore-{id}"), true));
        settle(&mut h);
        h.key(key.into());
        settle(&mut h);
        let s = &h.rt.state.model;
        assert_eq!(s.active(Win::Main), Some(pane));
        assert!(ids.iter().all(|&(other, _)| s.shown_float(other, true)));
        for action in [
            Id::CloseOtherTabs,
            Id::CloseTabsToTheLeft,
            Id::CloseTabsToTheRight,
        ] {
            command(&mut h, action);
        }
        let s = &h.rt.state.model;
        assert!(s.close_request.is_none());
        assert_eq!(s.state.current_project().expect("home").tabs.len(), 9);
    }
}
