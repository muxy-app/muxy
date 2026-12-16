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
    assert_eq!(h.active(), right);
    assert!(!sent!(h, Work::AcknowledgeActivity(_)));
    h.tab(TabCmd::Focus(h.current().tabs[0].panes[0].id));
    assert!(sent!(h, Work::AcknowledgeActivity(ids) if ids == [8]));
    h.local(Update::ActivityAcknowledged {
        ids: vec![8],
        result: Ok(()),
    });
    assert_eq!(badge(&h), Badge::None);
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
    assert!(names(&mut h).is_empty());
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
    assert!(names(&mut h).is_empty());
    reconnect(&mut h);
    assert_eq!(names(&mut h), asked);
    h.event(LOCAL, ClientEvent::Disconnected);
    h.tab(TabCmd::Title(tab, None));
    assert!(names(&mut h).is_empty());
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
        assert!(names(&mut h).is_empty());
    }
    assert!(h.saved().given_session_names(LOCAL).is_empty());
}

use crate::test_support::Headless;
use muxy_app_core::TabId;
use muxy_core::shortcuts::ShortcutId;
use rune::{Key, KeyEvent, Mods, PointerButton};

fn window(h: Harness) -> Headless {
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    h
}

fn fixture<const N: usize>() -> (Harness, [TabId; N]) {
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
    assert!(order(&h).is_empty());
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
    for (channel, text) in [(1, "Worker"), (2, "Tests")] {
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
    for (index, cmd) in [
        (0, ShortcutId::TABS[0]),
        (8, ShortcutId::TABS[8]),
        (0, ShortcutId::TABS[0]),
    ] {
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
}
