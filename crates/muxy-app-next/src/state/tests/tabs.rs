use super::*;
use crate::state::activity::Badge;
use muxy_protocol::{
    ActivityEvent, ActivityKind, ActivitySnapshot, AgentActivity, AgentProvider, AgentState,
    ProgressState, SessionProgress, TerminalProgress,
};

#[test]
fn waiting_overrides_progress_and_only_focused_events_are_acknowledged() {
    let (mut h, _, right) = attached_split();
    let project = h.current().id;
    let badge = |h: &Harness| h.desktop.model.badge(&h.current().tabs[0].panes);
    h.desktop.model.terminal.options.output_scroll_animation = false;
    h.local(Update::Activity(Ok(ActivitySnapshot::default())));
    h.event(LOCAL, ClientEvent::ActivityChanged { revision: 2 });
    assert!(sent!(h, Work::ReadActivity));
    h.event(
        LOCAL,
        ClientEvent::Progress {
            session: session(42),
            progress: SessionProgress {
                completed: 0,
                progress: Some(TerminalProgress {
                    state: ProgressState::Error,
                    percent: Some(31),
                }),
            },
        },
    );
    assert_eq!(badge(&h), Badge::Error(31));
    let agent = |id, state| AgentActivity {
        session: session(id),
        project,
        provider: AgentProvider::Codex,
        state,
        title: None,
    };
    let mut snapshot = ActivitySnapshot {
        revision: 2,
        agents: vec![
            agent(42, AgentState::Working),
            agent(43, AgentState::Blocked),
        ],
        ..ActivitySnapshot::default()
    };
    h.local(Update::Activity(Ok(snapshot.clone())));
    assert_eq!(badge(&h), Badge::Waiting);
    h.event(
        LOCAL,
        ClientEvent::Progress {
            session: session(42),
            progress: SessionProgress::default(),
        },
    );
    snapshot.agents.pop();
    h.local(Update::Activity(Ok(snapshot.clone())));
    assert_eq!(badge(&h), Badge::Running(None));
    h.send(Msg::Window(Win::Main, WindowCmd::Activate(true)));
    snapshot.agents[0].state = AgentState::Idle;
    snapshot.events.push(ActivityEvent {
        id: 8,
        session: session(42),
        project,
        provider: AgentProvider::Codex,
        kind: ActivityKind::Completed,
        timestamp: 0,
        read: false,
    });
    h.local(Update::Activity(Ok(snapshot)));
    assert_eq!(badge(&h), Badge::Done);
    assert_eq!(h.desktop.model.agent_rows()[0].badge, Badge::Done);
    assert_eq!(h.active(), right);
    assert!(!sent!(h, Work::AcknowledgeActivity(_)));
    h.tab(TabCmd::Focus(h.current().tabs[0].panes[0].id));
    assert!(sent!(h, Work::AcknowledgeActivity(ids) if ids == [8]));
    h.local(Update::ActivityAcknowledged {
        ids: vec![8],
        result: Ok(()),
    });
    assert_eq!(badge(&h), Badge::None);
    assert_eq!(h.desktop.model.agent_rows()[0].finished, Some(0));
}

#[test]
fn reset_after_reconnect_clears_only_names_the_server_accepted() {
    let (mut s, _, _) = split();
    let project = s.current_project_id().expect("home");
    let tab = s.current_project().expect("home").tabs[0].id;
    s.open_terminal_tab(project).expect("other");
    let other = active(&s);
    bind(&mut s, other, 44);
    let mut h = ready(s, &[42, 43, 44]);
    let names = |h: &mut Harness| {
        h.sent(LOCAL)
            .filter_map(|w| match w {
                Work::SessionName {
                    session,
                    name,
                    replacing,
                } => Some((session, name, replacing)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let reconnect = |h: &mut Harness| {
        h.reconnect();
        h.identify((42..=44).map(|id| info(project, id)).collect());
    };
    assert_eq!(names(&mut h), []);
    let name = Some("API server".to_owned());
    h.tab(TabCmd::Title(tab, name.clone()));
    let asked = names(&mut h);
    assert_eq!(asked, [42, 43].map(|id| (session(id), name.clone(), None)));
    assert!(h.saved().given_session_names(LOCAL).is_empty());
    h.local(Update::SessionNamed {
        session: session(42),
        name: name.clone(),
        result: Ok(()),
    });
    h.tab(TabCmd::Title(tab, name.clone()));
    assert_eq!(names(&mut h), []);
    reconnect(&mut h);
    assert_eq!(names(&mut h), asked);
    h.event(LOCAL, ClientEvent::Disconnected);
    h.tab(TabCmd::Title(tab, None));
    assert_eq!(names(&mut h), []);
    assert_eq!(
        h.saved().given_session_names(LOCAL).get(&session(42)),
        name.as_ref()
    );
    let clear = [(session(42), None, name)];
    for result in [Err(ClientError::Disconnected), Ok(())] {
        reconnect(&mut h);
        assert_eq!(names(&mut h), clear);
        h.local(Update::SessionNamed {
            session: session(42),
            name: None,
            result,
        });
        h.tab(TabCmd::Title(tab, None));
        assert_eq!(names(&mut h), []);
    }
    assert!(h.saved().given_session_names(LOCAL).is_empty());
}

use crate::test_support::Headless;
use muxy_app_core::TabId;
use muxy_core::shortcuts::ShortcutId;
use rune::{Key, KeyEvent, Mods, PointerButton};

pub(super) fn window(h: Harness) -> Headless {
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    h
}

pub(super) fn fixture<const N: usize>() -> (Harness, [TabId; N]) {
    let mut s = empty();
    s.open_home_tab(LOCAL).expect("home");
    acknowledge(&mut s);
    let p = s.current_project_id().expect("home");
    let tabs = std::array::from_fn(|i| {
        if i == 0 {
            s.pane_tab(active(&s)).expect("first")
        } else {
            s.open_terminal_tab(p).expect("tab")
        }
    });
    (Harness::new(stub_boot(s)), tabs)
}

fn order(h: &Headless) -> Vec<TabId> {
    h.rt.state
        .model
        .state
        .current_project()
        .expect("home")
        .listed_tabs()
        .map(|t| t.id)
        .collect()
}

fn middle(h: &mut Headless, id: TabId) {
    let (x, y) = h.rt.find(&format!("tab-cell-{id}")).expect("tab");
    h.rt.button_down(x, y, PointerButton::Middle);
    h.rt.button_up(x, y, PointerButton::Middle);
    h.frame(Duration::from_millis(350));
}

#[test]
fn closing_tabs_preserves_background_focus_then_selects_the_next_or_previous() {
    let (h, [a, b, c]) = fixture();
    let mut h = window(h);
    let selected = |h: &Headless| h.rt.state.model.main_tab().map(|t| t.id);
    h.click("tab-strip-new");
    h.frame(Duration::from_millis(350));
    let last = selected(&h).expect("new tab");
    assert_eq!(order(&h), [a, b, c, last]);
    h.click(&format!("tab-cell-{b}"));
    h.frame(Duration::ZERO);
    middle(&mut h, a);
    assert_eq!(selected(&h), Some(b));
    assert_eq!(order(&h), [b, c, last]);
    h.click(&format!("close-tab-{b}"));
    h.frame(Duration::from_millis(350));
    assert_eq!(selected(&h), Some(c));
    middle(&mut h, c);
    assert_eq!(selected(&h), Some(last));
    middle(&mut h, last);
    assert_eq!(order(&h), []);
}

#[test]
fn title_changes_follow_the_shown_pane_and_leave_both_grids_intact() {
    let (h, left, right) = attached_split();
    let mut h = window(h);
    let tab = h.rt.state.model.main_tab().expect("tab").id;
    let key = format!("tab-cell-{tab}");
    let title = |h: &Headless| {
        h.rt.accessibility_tree()
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(&key))
            .and_then(|(_, n)| n.label())
            .expect("title")
            .to_owned()
    };
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Metadata {
            channel: ChannelId(1),
            event: muxy_protocol::MetadataEvent::ForegroundProcess {
                name: "omp".into(),
                is_shell: false,
            },
        }),
    ));
    for (channel, text) in [(1, "π Worker"), (2, "Tests")] {
        let event = muxy_protocol::MetadataEvent::Title(text.into());
        h.post(Msg::ingress(
            LOCAL,
            1,
            Update::Event(ClientEvent::Metadata {
                channel: ChannelId(channel),
                event,
            }),
        ));
    }
    h.frame(Duration::ZERO);
    assert_eq!(title(&h), "Tests");
    h.post(Msg::Tab(Win::Main, TabCmd::Focus(left)));
    h.frame(Duration::ZERO);
    assert_eq!(title(&h), "Worker");
    let before = [left, right].map(|p| h.row_builds(Win::Main, p));
    let regions = h.rt.retained_stats().regions_rebuilt;
    h.post(Msg::Tab(
        Win::Main,
        TabCmd::Title(tab, Some("π special".into())),
    ));
    h.frame(Duration::ZERO);
    assert_eq!(title(&h), "π special");
    assert_eq!([left, right].map(|p| h.row_builds(Win::Main, p)), before);
    assert_eq!(h.rt.retained_stats().regions_rebuilt, regions);
}

#[test]
fn numbered_and_reverse_navigation_reach_scrolled_tabs() {
    let (h, ids) = fixture::<22>();
    let mut h = window(h);
    for (index, cmd) in ShortcutId::TABS
        .into_iter()
        .enumerate()
        .chain([(0, ShortcutId::TABS[0])])
    {
        assert!(h.rt.dispatch_action(cmd.name()));
        h.frame(Duration::ZERO);
        assert_eq!(h.rt.state.model.main_tab().expect("number").id, ids[index]);
    }
    h.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::CTRL | Mods::SHIFT,
    });
    h.frame(Duration::from_millis(350));
    assert_eq!(h.rt.state.model.main_tab().expect("previous").id, ids[21]);
    let (x, _) =
        h.rt.find(&format!("tab-cell-{}", ids[21]))
            .expect("visible");
    assert!(x < 900.0);
    h.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::CTRL,
    });
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.state.model.main_tab().expect("next").id, ids[0]);
    #[cfg(target_os = "macos")]
    for (key, index) in [(']', 1), ('[', 0)] {
        h.key(KeyEvent {
            key: Key::Command(key),
            mods: Mods::CMD,
        });
        h.frame(Duration::ZERO);
        assert_eq!(h.rt.state.model.main_tab().expect("bracket").id, ids[index]);
    }
}

pub(super) fn choose(h: &mut Headless, tab: TabId, action: &str) {
    let (x, y) = h.rt.find(&format!("tab-cell-{tab}")).expect("tab");
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    h.frame(Duration::from_millis(350));
    h.click(action);
    h.frame(Duration::from_millis(350));
}

#[test]
fn menu_edits_its_background_tab_and_scoped_close_skips_pins() {
    let (h, [a, b, c]) = fixture();
    let mut h = window(h);
    choose(&mut h, b, "rename");
    h.rt.paste("build");
    h.key(Key::Enter.into());
    h.frame(Duration::from_millis(350));
    let state = &h.rt.state.model;
    assert_eq!(state.main_tab().expect("active").id, c);
    assert!(
        state.state.current_project().expect("home").tabs[1]
            .custom_title
            .as_ref()
            .is_some_and(|t| t.contains("build"))
    );
    choose(&mut h, b, "reset");
    assert!(
        h.rt.state.model.state.current_project().expect("home").tabs[1]
            .custom_title
            .is_none()
    );
    choose(&mut h, b, "pin");
    middle(&mut h, b);
    assert_eq!(order(&h), [b, a, c]);
    choose(&mut h, a, "new-right");
    let added = h.rt.state.model.main_tab().expect("new right").id;
    assert_eq!(order(&h), [b, a, added, c]);
    choose(&mut h, added, "new-left");
    let left = h.rt.state.model.main_tab().expect("new left").id;
    assert_eq!(order(&h), [b, a, left, added, c]);
    choose(&mut h, left, "right");
    assert_eq!(order(&h), [b, a, left]);
    choose(&mut h, left, "left");
    assert_eq!(order(&h), [b, left]);
    choose(&mut h, left, "new-left");
    let a = h.rt.state.model.main_tab().expect("new anchor").id;
    choose(&mut h, a, "others");
    assert_eq!(order(&h), [b, a]);
}

#[test]
fn bulk_close_asks_once_and_cancel_preserves_all_running_sessions() {
    for confirm in [false, true] {
        let (mut s, _) = terminal();
        let project = s.current_project_id().expect("home");
        for id in 43..=44 {
            s.open_terminal_tab(project).expect("tab");
            let pane = active(&s);
            bind(&mut s, pane, id);
        }
        let keep = s.open_terminal_tab(project).expect("tab");
        let mut h = ready(s, &[42, 43, 44]);
        h.tab(TabCmd::CloseAround(
            keep,
            muxy_app_core::TabCloseScope::Other,
        ));
        h.check_running();
        let mut h = window(h);
        h.click(if confirm {
            "tab-dialog-action-0"
        } else {
            "tab-dialog-action-1"
        });
        h.frame(Duration::from_millis(350));
        assert!(h.rt.state.model.close_request.is_none());
        assert_eq!(order(&h).len(), if confirm { 1 } else { 4 });
        assert_eq!(h.rt.state.model.main_tab().expect("active").id, keep);
    }
}

#[test]
fn tab_edits_and_bulk_close_roll_back_when_saving_fails() {
    let (mut h, [a, b, _]) = fixture();
    let previous = h.desktop.model.state.clone();
    for cmd in [
        TabCmd::Pin(a),
        TabCmd::CloseAround(b, muxy_app_core::TabCloseScope::Other),
    ] {
        h.fail_next_save();
        h.tab(cmd);
        assert_eq!(h.desktop.model.state, previous);
    }
}

#[test]
fn dragging_past_the_midpoint_exchanges_neighbors_without_jitter() {
    let (h, [first_tab, second]) = fixture();
    let mut h = window(h);
    let (x, y) = h.rt.find(&format!("tab-cell-{first_tab}")).expect("first");
    let (next, _) = h.rt.find(&format!("tab-cell-{second}")).expect("second");
    let edge = x.midpoint(next);
    h.rt.pointer_down(x, y);
    h.frame(Duration::ZERO);
    let mut step = |at, expected| {
        h.rt.pointer_move(at, y);
        h.frame(Duration::from_millis(16));
        assert_eq!(order(&h), expected);
        assert_eq!(
            h.rt.state.model.windows[&Win::Main]
                .tab_drag
                .map(|(t, _)| t),
            Some(first_tab)
        );
    };
    step(edge + 4.0, [first_tab, second]);
    step(next + 4.0, [second, first_tab]);
    for dx in [-4.0, 4.0, -8.0] {
        step(edge + dx, [second, first_tab]);
    }
    step(x - 4.0, [first_tab, second]);
    step(next + 4.0, [second, first_tab]);
    h.rt.pointer_up(next + 4.0, y);
    h.frame(Duration::from_millis(350));
    assert!(h.rt.state.model.windows[&Win::Main].tab_drag.is_none());
    assert_eq!(h.rt.state.model.main_tab().expect("selected").id, first_tab);
    assert_eq!(
        muxy_app_core::store::load(&h.rt.state.runner.state_path).expect("saved"),
        h.rt.state.model.state
    );
    assert!(h.rt.dispatch_action(ShortcutId::MoveTabLeft.name()));
    h.frame(Duration::from_millis(350));
    assert_eq!(order(&h), [first_tab, second]);
}

#[test]
fn dropping_over_its_own_terminal_or_cancelling_preserves_tab_order() {
    let (h, [first_tab, second]) = fixture();
    let mut h = window(h);
    let (x, y) = h.rt.find(&format!("tab-cell-{second}")).expect("second");
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(x, y + 12.0);
    h.frame(Duration::from_millis(16));
    h.rt.pointer_move(420.0, 300.0);
    h.rt.pointer_up(420.0, 300.0);
    h.frame(Duration::from_millis(350));
    assert_eq!(order(&h), [first_tab, second]);
    assert!(
        h.rt.state
            .model
            .state
            .current_project()
            .expect("home")
            .groups()
            .is_none()
    );
    let (first, _) = h.rt.find(&format!("tab-cell-{first_tab}")).expect("first");
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(first - 4.0, y);
    h.frame(Duration::from_millis(16));
    assert_eq!(order(&h), [second, first_tab]);
    h.key(Key::Escape.into());
    h.frame(Duration::from_millis(350));
    assert_eq!(order(&h), [first_tab, second]);
    assert!(h.rt.state.model.windows[&Win::Main].tab_drag.is_none());
}
